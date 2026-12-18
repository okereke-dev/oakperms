use std::collections::{BTreeMap, BTreeSet};

use crate::{
    ipc::UserSummary,
    model::{
        Group, GroupAssignment, GroupLayer, GroupsFile, PermContext, PermNode, PermsConfig,
        TracksFile, UsersFile,
    },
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

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct GroupDiff {
    pub group_a: String,
    pub group_b: String,
    /// Permissions present in B but not A: `(node, value)`.
    pub added_perms: Vec<(String, bool)>,
    /// Permissions present in A but not B: `(node, value)`.
    pub removed_perms: Vec<(String, bool)>,
    /// Permissions present in both with different boolean value: `(node, a_val, b_val)`.
    pub changed_perms: Vec<(String, bool, bool)>,
    /// Metadata differences: `(key, a_val, b_val)`.
    pub meta_diffs: Vec<(String, Option<String>, Option<String>)>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AuditSeverity {
    Warning,
    Info,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuditFinding {
    pub severity: AuditSeverity,
    pub code: &'static str,
    pub message: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AuditReport {
    pub findings: Vec<AuditFinding>,
}

/// Computes match specificity between a rule `pattern` and a requested `target` permission node.
/// Higher score = more specific match. Returns `None` if the pattern does not match.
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
    if let Some(prefix) = p.strip_suffix(".*")
        && (t == prefix || t.starts_with(&format!("{prefix}.")))
    {
        return Some(500u16.saturating_add(prefix.len().min(400) as u16));
    }
    if let Some(prefix) = p.strip_suffix(":*")
        && t.starts_with(&format!("{prefix}:"))
    {
        return Some(200u16.saturating_add(prefix.len().min(200) as u16));
    }
    None
}

type FlattenedGroup = (BTreeMap<String, bool>, BTreeMap<String, String>);

#[derive(Debug, Clone)]
pub struct PermissionEngine {
    pub config: PermsConfig,
    pub groups: GroupsFile,
    pub tracks: TracksFile,
    pub users: UsersFile,
    /// Per-(uuid, world, gamemode) fast lookup cache for `PlayerPermissionCheckEvent`.
    cache: BTreeMap<(String, String, String), BTreeMap<String, ResolutionOutcome>>,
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
        self.cache.retain(|(u, _, _), _| u != uuid);
    }

    /// Fast cached permission check for the blocking `PlayerPermissionCheckEvent` hot path.
    pub fn check_cached(
        &mut self,
        uuid: &str,
        node: &str,
        ctx: &PermContext<'_>,
        now_secs: u64,
    ) -> ResolutionOutcome {
        let cache_key = (
            uuid.to_string(),
            ctx.world.unwrap_or("").to_string(),
            ctx.gamemode.unwrap_or("").to_string(),
        );
        if let Some(entries) = self.cache.get(&cache_key)
            && let Some(&outcome) = entries.get(node)
        {
            return outcome;
        }
        let decision = self.check_detailed(uuid, node, ctx, now_secs);
        self.cache
            .entry(cache_key)
            .or_default()
            .insert(node.to_string(), decision.outcome);
        decision.outcome
    }

    /// Full diagnostic check used by `/perms check`, `/perms verbose`, and cache misses.
    pub fn check_detailed(
        &self,
        uuid: &str,
        node: &str,
        ctx: &PermContext<'_>,
        now_secs: u64,
    ) -> CheckDecision {
        if let Some(user) = self.users.users.get(uuid)
            && let Some((val, matched)) = best_match(&user.permissions, node, ctx, now_secs)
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

        for (group_name, group) in self.effective_groups(uuid, ctx, now_secs) {
            if let Some((val, matched)) = best_match(&group.permissions, node, ctx, now_secs) {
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

    /// Resolves all active groups for `uuid` (including inherited parents and implicit `default_group`),
    /// sorted by `weight` descending (then name ascending).
    pub fn effective_groups(
        &self,
        uuid: &str,
        ctx: &PermContext<'_>,
        now_secs: u64,
    ) -> Vec<(String, &Group)> {
        let mut queue: Vec<String> = Vec::new();
        if let Some(user) = self.users.users.get(uuid) {
            for ga in &user.groups {
                if ga.is_active(ctx, now_secs) {
                    queue.push(ga.group.clone());
                }
            }
        }
        queue.push(self.config.default_group.clone());
        self.expand_group_graph(queue)
    }

    fn expand_group_graph(&self, mut queue: Vec<String>) -> Vec<(String, &Group)> {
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

    /// Flattens effective permissions and metadata for a single group (including its ancestors).
    fn flatten_group(&self, name: &str) -> Result<FlattenedGroup, String> {
        if !self.groups.groups.contains_key(name) {
            return Err(format!("Group '{name}' does not exist."));
        }
        let chain = self.expand_group_graph(vec![name.to_string()]);
        let mut perms = BTreeMap::new();
        let mut meta = BTreeMap::new();
        // Lowest weight -> highest weight so heavier groups override lighter ancestors.
        for (_, g) in chain.iter().rev() {
            for p in &g.permissions {
                perms.insert(p.node.to_ascii_lowercase(), p.value);
            }
            for (k, v) in &g.meta {
                meta.insert(k.clone(), v.clone());
            }
        }
        Ok((perms, meta))
    }

    /// Side-by-side diff of two groups (including inherited permissions and metadata).
    pub fn diff_groups(&self, group_a: &str, group_b: &str) -> Result<GroupDiff, String> {
        let (perms_a, meta_a) = self.flatten_group(group_a)?;
        let (perms_b, meta_b) = self.flatten_group(group_b)?;

        let mut added_perms = Vec::new();
        let mut removed_perms = Vec::new();
        let mut changed_perms = Vec::new();

        for (k, &vb) in &perms_b {
            match perms_a.get(k) {
                None => added_perms.push((k.clone(), vb)),
                Some(&va) if va != vb => changed_perms.push((k.clone(), va, vb)),
                _ => {}
            }
        }
        for (k, &va) in &perms_a {
            if !perms_b.contains_key(k) {
                removed_perms.push((k.clone(), va));
            }
        }

        let mut all_meta_keys: BTreeSet<&String> = meta_a.keys().collect();
        all_meta_keys.extend(meta_b.keys());
        let mut meta_diffs = Vec::new();
        for key in all_meta_keys {
            let va = meta_a.get(key).cloned();
            let vb = meta_b.get(key).cloned();
            if va != vb {
                meta_diffs.push((key.clone(), va, vb));
            }
        }

        Ok(GroupDiff {
            group_a: group_a.to_string(),
            group_b: group_b.to_string(),
            added_perms,
            removed_perms,
            changed_perms,
            meta_diffs,
        })
    }

    /// Governance audit: checks for missing parents, inheritance cycles, redundant permissions
    /// already inherited from parents, dangerous `*` wildcards outside `Staff`, and unobserved nodes.
    pub fn audit(&self, observed_nodes: &BTreeSet<String>) -> AuditReport {
        let mut findings = Vec::new();

        for (name, group) in &self.groups.groups {
            // 1) Missing parents & cycle detection
            for parent in &group.parents {
                if !self.groups.groups.contains_key(parent) {
                    findings.push(AuditFinding {
                        severity: AuditSeverity::Warning,
                        code: "missing_parent",
                        message: format!("Group '{name}' inherits from missing parent '{parent}'."),
                    });
                } else if self.has_cycle_to(parent, name) {
                    findings.push(AuditFinding {
                        severity: AuditSeverity::Warning,
                        code: "inheritance_cycle",
                        message: format!(
                            "Inheritance cycle detected between group '{name}' and '{parent}'."
                        ),
                    });
                }
            }

            // 2) Dangerous global wildcard outside Staff layer
            if group.layer != GroupLayer::Staff {
                for p in &group.permissions {
                    if p.node.trim() == "*" && p.value {
                        findings.push(AuditFinding {
                            severity: AuditSeverity::Warning,
                            code: "dangerous_wildcard",
                            message: format!(
                                "Non-staff group '{name}' (layer={}) grants global wildcard '*'.",
                                group.layer.as_str()
                            ),
                        });
                    }
                }
            }

            // 3) Redundant permissions already provided identically by an ancestor
            if !group.parents.is_empty() {
                let ancestors = self.expand_group_graph(group.parents.clone());
                let mut inherited = BTreeMap::new();
                for (_, ag) in ancestors.iter().rev() {
                    for p in &ag.permissions {
                        if p.world.is_none() && p.gamemode.is_none() && p.expires_at_secs.is_none()
                        {
                            inherited.insert(p.node.to_ascii_lowercase(), p.value);
                        }
                    }
                }
                for p in &group.permissions {
                    if p.world.is_none()
                        && p.gamemode.is_none()
                        && p.expires_at_secs.is_none()
                        && inherited.get(&p.node.to_ascii_lowercase()) == Some(&p.value)
                    {
                        findings.push(AuditFinding {
                            severity: AuditSeverity::Info,
                            code: "redundant_perm",
                            message: format!(
                                "Group '{name}' duplicates '{} = {}' already inherited from a parent.",
                                p.node, p.value
                            ),
                        });
                    }
                }
            }

            // 4) Unobserved exact nodes (only reported when the server has observed at least 1 check)
            if !observed_nodes.is_empty() {
                for p in &group.permissions {
                    if !p.node.contains('*')
                        && !observed_nodes
                            .iter()
                            .any(|obs| obs.eq_ignore_ascii_case(&p.node))
                    {
                        findings.push(AuditFinding {
                            severity: AuditSeverity::Info,
                            code: "unobserved_node",
                            message: format!(
                                "Group '{name}' defines '{}' which has not been checked since startup.",
                                p.node
                            ),
                        });
                    }
                }
            }
        }

        AuditReport { findings }
    }

    fn has_cycle_to(&self, start: &str, target: &str) -> bool {
        let mut stack = vec![start.to_string()];
        let mut seen = BTreeSet::new();
        while let Some(cur) = stack.pop() {
            if cur == target {
                return true;
            }
            if !seen.insert(cur.clone()) {
                continue;
            }
            if let Some(g) = self.groups.groups.get(&cur) {
                for p in &g.parents {
                    stack.push(p.clone());
                }
            }
        }
        false
    }

    /// Builds a merged metadata & rank summary for a player (used by `/perms user info` and IPC v1).
    pub fn user_summary(&self, uuid: &str, ctx: &PermContext<'_>, now_secs: u64) -> UserSummary {
        let groups = self.effective_groups(uuid, ctx, now_secs);
        let primary = groups.first();
        let primary_group = primary
            .map(|(n, _)| n.clone())
            .unwrap_or_else(|| self.config.default_group.clone());
        let primary_weight = primary.map(|(_, g)| g.weight).unwrap_or(0);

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
        gamemode: Option<String>,
        expires_at_secs: Option<u64>,
    ) {
        let user = self.users.users.entry(uuid.to_string()).or_default();
        user.permissions.retain(|p| {
            !(p.node.eq_ignore_ascii_case(&node) && p.world == world && p.gamemode == gamemode)
        });
        user.permissions.push(PermNode {
            node,
            value,
            world,
            gamemode,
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
        gamemode: Option<String>,
        expires_at_secs: Option<u64>,
    ) -> Result<(), String> {
        if !self.groups.groups.contains_key(group) {
            return Err(format!("Group '{group}' does not exist."));
        }
        let user = self.users.users.entry(uuid.to_string()).or_default();
        user.groups
            .retain(|g| !(g.group == group && g.world == world && g.gamemode == gamemode));
        user.groups.push(GroupAssignment {
            group: group.to_string(),
            world,
            gamemode,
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
            Some(_) => {
                return Err(format!(
                    "Player is already at the top of track '{track_name}'."
                ));
            }
        };
        let next_group = track[next_idx].clone();
        if !self.groups.groups.contains_key(&next_group) {
            return Err(format!(
                "Group '{next_group}' in track '{track_name}' does not exist."
            ));
        }
        if let Some(prev_idx) = current_idx {
            let prev_group = &track[prev_idx];
            user.groups.retain(|ug| ug.group != *prev_group);
        }
        user.groups.push(GroupAssignment {
            group: next_group.clone(),
            world: None,
            gamemode: None,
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
            return Err(format!(
                "Player is already at the bottom of track '{track_name}'."
            ));
        }
        let prev_group = track[current_idx - 1].clone();
        let cur_group = &track[current_idx];
        user.groups.retain(|ug| ug.group != *cur_group);
        if !user.groups.iter().any(|ug| ug.group == prev_group) {
            user.groups.push(GroupAssignment {
                group: prev_group.clone(),
                world: None,
                gamemode: None,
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
    ctx: &PermContext<'_>,
    now_secs: u64,
) -> Option<(bool, String)> {
    let mut best: Option<(u16, bool, String)> = None;
    for perm in nodes {
        if !perm.is_active(ctx, now_secs) {
            continue;
        }
        if let Some(score) = node_specificity(&perm.node, target) {
            match &best {
                None => best = Some((score, perm.value, perm.node.clone())),
                Some((best_score, best_val, _)) => {
                    if score > *best_score || (score == *best_score && *best_val && !perm.value) {
                        best = Some((score, perm.value, perm.node.clone()));
                    }
                }
            }
        }
    }
    best.map(|(_, val, node)| (val, node))
}
