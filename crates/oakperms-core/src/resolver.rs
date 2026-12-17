use std::collections::{BTreeMap, BTreeSet};

use crate::{
    ipc::UserSummary,
    model::{Group, GroupAssignment, GroupsFile, PermNode, PermsConfig, TracksFile, UsersFile},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResolutionOutcome {
    Allow,
    Deny,
    Unset,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CheckDecision {
    pub outcome: ResolutionOutcome,
    pub source: String,
    pub matched_node: Option<String>,
}

/// Computes match specificity between a rule `pattern` and a requested `target` permission node.
/// Higher score = more specific match. Returns `None` if the pattern does not match.
///
/// Supports:
/// - Exact match: `friendlyoaks-core:command.coins` (score 1000 + len)
/// - Segment wildcard: `friendlyoaks-core:command.*` (score 500 + prefix len)
/// - Namespace wildcard: `friendlyoaks-core:*` (score 200 + prefix len)
/// - Global wildcard: `*` (score 1)
pub fn node_specificity(pattern: &str, target: &str) -> Option<u16> {
    let p = pattern.trim().to_ascii_lowercase();
    let t = target.trim().to_ascii_lowercase();
    if p.is_empty() || t.is_empty() {
        return None;
    }
    if p == t {
        return Some(1000u16.saturating_add(p.len().min(500) as u16));
    }
    if p == "*" {
        return Some(1);
    }
    if let Some(prefix) = p.strip_suffix(".*") {
        if t == prefix || t.starts_with(&format!("{prefix}.")) {
            return Some(500u16.saturating_add(prefix.len().min(400) as u16));
        }
    }
    if let Some(prefix) = p.strip_suffix(":*") {
        if t.starts_with(&format!("{prefix}:")) {
            return Some(200u16.saturating_add(prefix.len().min(200) as u16));
        }
    }
    None
}

#[derive(Debug, Clone)]
pub struct PermissionEngine {
    pub config: PermsConfig,
    pub groups: GroupsFile,
    pub tracks: TracksFile,
    pub users: UsersFile,
    /// Per-(uuid, world) fast lookup cache for `PlayerPermissionCheckEvent`.
    cache: BTreeMap<(String, String), BTreeMap<String, ResolutionOutcome>>,
}

impl Default for PermissionEngine {
    fn default() -> Self {
        Self::new(
            PermsConfig::default(),
            GroupsFile::default(),
            TracksFile::default(),
            UsersFile::default(),
        )
    }
}

impl PermissionEngine {
    pub fn new(
        config: PermsConfig,
        groups: GroupsFile,
        tracks: TracksFile,
        users: UsersFile,
    ) -> Self {
        Self {
            config,
            groups,
            tracks,
            users,
            cache: BTreeMap::new(),
        }
    }

    pub fn invalidate_all_caches(&mut self) {
        self.cache.clear();
    }

    pub fn invalidate_user_cache(&mut self, uuid: &str) {
        self.cache.retain(|(u, _), _| u != uuid);
    }

    /// Fast cached permission check for the blocking `PlayerPermissionCheckEvent` hot path.
    pub fn check_cached(
        &mut self,
        uuid: &str,
        node: &str,
        world: Option<&str>,
        now_secs: u64,
    ) -> ResolutionOutcome {
        let world_key = world.unwrap_or("").to_string();
        let cache_key = (uuid.to_string(), world_key);
        if let Some(entries) = self.cache.get(&cache_key)
            && let Some(&outcome) = entries.get(node)
        {
            return outcome;
        }
        let decision = self.check_detailed(uuid, node, world, now_secs);
        self.cache
            .entry(cache_key)
            .or_default()
            .insert(node.to_string(), decision.outcome);
        decision.outcome
    }

    /// Full diagnostic check used by `/perms check` and cache misses.
    pub fn check_detailed(
        &self,
        uuid: &str,
        node: &str,
        world: Option<&str>,
        now_secs: u64,
    ) -> CheckDecision {
        // 1) Explicit user permissions (highest specificity wins; explicit deny beats allow on tie).
        if let Some(user) = self.users.users.get(uuid)
            && let Some((val, matched)) = best_match(&user.permissions, node, world, now_secs)
        {
            return CheckDecision {
                outcome: if val {
                    ResolutionOutcome::Allow
                } else {
                    ResolutionOutcome::Deny
                },
                source: "user".into(),
                matched_node: Some(matched),
            };
        }

        // 2) Effective groups ordered by descending weight (with cycle-safe inheritance).
        for (group_name, group) in self.effective_groups(uuid, world, now_secs) {
            if let Some((val, matched)) = best_match(&group.permissions, node, world, now_secs) {
                return CheckDecision {
                    outcome: if val {
                        ResolutionOutcome::Allow
                    } else {
                        ResolutionOutcome::Deny
                    },
                    source: format!("group:{group_name}"),
                    matched_node: Some(matched),
                };
            }
        }

        CheckDecision {
            outcome: ResolutionOutcome::Unset,
            source: "pumpkin-default".into(),
            matched_node: None,
        }
    }

    /// Returns all active groups for `uuid` (including inherited parents and implicit `default_group`),
    /// sorted by `weight` descending (then name ascending for determinism).
    pub fn effective_groups(
        &self,
        uuid: &str,
        world: Option<&str>,
        now_secs: u64,
    ) -> Vec<(String, &Group)> {
        let mut queue: Vec<String> = Vec::new();
        if let Some(user) = self.users.users.get(uuid) {
            for ga in &user.groups {
                if ga.is_active(world, now_secs) {
                    queue.push(ga.group.clone());
                }
            }
        }
        queue.push(self.config.default_group.clone());

        let mut visited = BTreeSet::new();
        let mut resolved: Vec<(String, &Group)> = Vec::new();

        while let Some(name) = queue.pop() {
            if !visited.insert(name.clone()) {
                continue;
            }
            if let Some(group) = self.groups.groups.get(&name) {
                for parent in &group.parents {
                    if !visited.contains(parent) {
                        queue.push(parent.clone());
                    }
                }
                resolved.push((name, group));
            }
        }

        resolved.sort_by(|a, b| b.1.weight.cmp(&a.1.weight).then_with(|| a.0.cmp(&b.0)));
        resolved
    }

    /// Builds a merged metadata & rank summary for a player (used by `/perms user info` and IPC v1).
    pub fn user_summary(&self, uuid: &str, world: Option<&str>, now_secs: u64) -> UserSummary {
        let groups = self.effective_groups(uuid, world, now_secs);
        let primary = groups.first();
        let primary_group = primary
            .map(|(n, _)| n.clone())
            .unwrap_or_else(|| self.config.default_group.clone());
        let primary_weight = primary.map(|(_, g)| g.weight).unwrap_or(0);

        // Merge metadata from lowest weight -> highest weight -> user overrides.
        let mut meta = BTreeMap::new();
        for (_, group) in groups.iter().rev() {
            for (k, v) in &group.meta {
                meta.insert(k.clone(), v.clone());
            }
        }
        if let Some(user) = self.users.users.get(uuid) {
            for (k, v) in &user.meta {
                meta.insert(k.clone(), v.clone());
            }
        }

        let group_names = groups.into_iter().map(|(n, _)| n).collect();
        UserSummary {
            player_uuid: uuid.to_string(),
            primary_group,
            groups: group_names,
            weight: primary_weight,
            prefix: meta.get("prefix").cloned(),
            suffix: meta.get("suffix").cloned(),
            color: meta.get("color").cloned(),
            badge: meta.get("badge").cloned(),
            badge_font: meta.get("badge_font").cloned(),
            meta,
        }
    }

    // ---- Mutation helpers -------------------------------------------------------------------

    pub fn set_user_permission(
        &mut self,
        uuid: &str,
        node: String,
        value: bool,
        world: Option<String>,
        expires_at_secs: Option<u64>,
    ) {
        let user = self.users.users.entry(uuid.to_string()).or_default();
        user.permissions
            .retain(|p| !(p.node.eq_ignore_ascii_case(&node) && p.world == world));
        user.permissions.push(PermNode {
            node,
            value,
            world,
            expires_at_secs,
        });
        self.invalidate_user_cache(uuid);
    }

    pub fn unset_user_permission(&mut self, uuid: &str, node: &str) -> bool {
        let Some(user) = self.users.users.get_mut(uuid) else {
            return false;
        };
        let before = user.permissions.len();
        user.permissions
            .retain(|p| !p.node.eq_ignore_ascii_case(node));
        let changed = user.permissions.len() != before;
        if changed {
            self.invalidate_user_cache(uuid);
        }
        changed
    }

    pub fn add_user_group(
        &mut self,
        uuid: &str,
        group: &str,
        world: Option<String>,
        expires_at_secs: Option<u64>,
    ) -> Result<(), String> {
        if !self.groups.groups.contains_key(group) {
            return Err(format!("Group '{group}' does not exist."));
        }
        let user = self.users.users.entry(uuid.to_string()).or_default();
        user.groups
            .retain(|g| !(g.group == group && g.world == world));
        user.groups.push(GroupAssignment {
            group: group.to_string(),
            world,
            expires_at_secs,
        });
        self.invalidate_user_cache(uuid);
        Ok(())
    }

    pub fn remove_user_group(&mut self, uuid: &str, group: &str) -> bool {
        let Some(user) = self.users.users.get_mut(uuid) else {
            return false;
        };
        let before = user.groups.len();
        user.groups.retain(|g| g.group != group);
        let changed = user.groups.len() != before;
        if changed {
            self.invalidate_user_cache(uuid);
        }
        changed
    }

    pub fn promote(&mut self, uuid: &str, track_name: &str) -> Result<String, String> {
        let track = self
            .tracks
            .tracks
            .get(track_name)
            .ok_or_else(|| format!("Track '{track_name}' does not exist."))?
            .groups
            .clone();
        if track.is_empty() {
            return Err(format!("Track '{track_name}' has no groups."));
        }

        let user = self.users.users.entry(uuid.to_string()).or_default();
        let current_idx = track
            .iter()
            .rposition(|g| user.groups.iter().any(|ug| ug.group == *g));
        let next_idx = match current_idx {
            None => 0,
            Some(i) if i + 1 < track.len() => i + 1,
            Some(_) => return Err(format!("Player is already at the top of track '{track_name}'.")),
        };
        let next_group = track[next_idx].clone();
        if !self.groups.groups.contains_key(&next_group) {
            return Err(format!("Group '{next_group}' in track '{track_name}' does not exist."));
        }
        if let Some(prev_idx) = current_idx {
            let prev_group = &track[prev_idx];
            user.groups.retain(|ug| ug.group != *prev_group);
        }
        user.groups.push(GroupAssignment {
            group: next_group.clone(),
            world: None,
            expires_at_secs: None,
        });
        self.invalidate_user_cache(uuid);
        Ok(next_group)
    }

    pub fn demote(&mut self, uuid: &str, track_name: &str) -> Result<String, String> {
        let track = self
            .tracks
            .tracks
            .get(track_name)
            .ok_or_else(|| format!("Track '{track_name}' does not exist."))?
            .groups
            .clone();
        let user = self
            .users
            .users
            .get_mut(uuid)
            .ok_or_else(|| "Player has no assigned groups on that track.".to_string())?;
        let Some(current_idx) = track
            .iter()
            .rposition(|g| user.groups.iter().any(|ug| ug.group == *g))
        else {
            return Err(format!("Player is not on track '{track_name}'."));
        };
        if current_idx == 0 {
            return Err(format!("Player is already at the bottom of track '{track_name}'."));
        }
        let prev_group = track[current_idx - 1].clone();
        let cur_group = &track[current_idx];
        user.groups.retain(|ug| ug.group != *cur_group);
        if !user.groups.iter().any(|ug| ug.group == prev_group) {
            user.groups.push(GroupAssignment {
                group: prev_group.clone(),
                world: None,
                expires_at_secs: None,
            });
        }
        self.invalidate_user_cache(uuid);
        Ok(prev_group)
    }
}

fn best_match(
    nodes: &[PermNode],
    target: &str,
    world: Option<&str>,
    now_secs: u64,
) -> Option<(bool, String)> {
    let mut best: Option<(u16, bool, String)> = None;
    for perm in nodes {
        if !perm.is_active(world, now_secs) {
            continue;
        }
        if let Some(score) = node_specificity(&perm.node, target) {
            match &best {
                None => best = Some((score, perm.value, perm.node.clone())),
                Some((best_score, best_val, _)) => {
                    // Higher specificity wins; on exact tie, explicit deny (false) wins.
                    if score > *best_score || (score == *best_score && *best_val && !perm.value) {
                        best = Some((score, perm.value, perm.node.clone()));
                    }
                }
            }
        }
    }
    best.map(|(_, val, node)| (val, node))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Track;

    #[test]
    fn wildcard_specificity_and_negation() {
        let mut engine = PermissionEngine::default();
        engine.set_user_permission("u1", "friendlyoaks-core:*".into(), true, None, None);
        engine.set_user_permission("u1", "friendlyoaks-core:command.admin".into(), false, None, None);

        let allow = engine.check_detailed("u1", "friendlyoaks-core:command.coins", None, 100);
        assert_eq!(allow.outcome, ResolutionOutcome::Allow);
        let deny = engine.check_detailed("u1", "friendlyoaks-core:command.admin", None, 100);
        assert_eq!(deny.outcome, ResolutionOutcome::Deny);
    }

    #[test]
    fn inheritance_cycles_do_not_loop_and_weight_orders_groups() {
        let mut engine = PermissionEngine::default();
        engine.groups.groups.insert(
            "a".into(),
            Group {
                weight: 10,
                parents: vec!["b".into()],
                permissions: vec![PermNode {
                    node: "test:fly".into(),
                    value: false,
                    world: None,
                    expires_at_secs: None,
                }],
                meta: BTreeMap::new(),
            },
        );
        engine.groups.groups.insert(
            "b".into(),
            Group {
                weight: 50,
                parents: vec!["a".into()],
                permissions: vec![PermNode {
                    node: "test:fly".into(),
                    value: true,
                    world: None,
                    expires_at_secs: None,
                }],
                meta: BTreeMap::new(),
            },
        );
        engine.add_user_group("u1", "a", None, None).unwrap();
        let d = engine.check_detailed("u1", "test:fly", None, 100);
        assert_eq!(d.outcome, ResolutionOutcome::Allow);
        assert_eq!(d.source, "group:b");
    }

    #[test]
    fn expired_permissions_and_world_contexts_are_enforced() {
        let mut engine = PermissionEngine::default();
        engine.set_user_permission(
            "u1",
            "test:nether_only".into(),
            true,
            Some("minecraft:the_nether".into()),
            Some(200),
        );
        assert_eq!(
            engine
                .check_detailed("u1", "test:nether_only", Some("minecraft:overworld"), 100)
                .outcome,
            ResolutionOutcome::Unset
        );
        assert_eq!(
            engine
                .check_detailed("u1", "test:nether_only", Some("minecraft:the_nether"), 100)
                .outcome,
            ResolutionOutcome::Allow
        );
        assert_eq!(
            engine
                .check_detailed("u1", "test:nether_only", Some("minecraft:the_nether"), 250)
                .outcome,
            ResolutionOutcome::Unset
        );
    }

    #[test]
    fn track_promote_and_demote_update_summary() {
        let mut engine = PermissionEngine::default();
        engine.tracks.tracks.insert(
            "ranks".into(),
            Track {
                groups: vec!["default".into(), "staff".into()],
            },
        );
        assert_eq!(engine.promote("u1", "ranks").unwrap(), "default");
        assert_eq!(engine.promote("u1", "ranks").unwrap(), "staff");
        let sum = engine.user_summary("u1", None, 100);
        assert_eq!(sum.primary_group, "staff");
        assert_eq!(sum.badge.as_deref(), Some("Staff"));
        assert_eq!(engine.demote("u1", "ranks").unwrap(), "default");
    }
}
