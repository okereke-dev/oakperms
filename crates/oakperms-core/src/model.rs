use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GroupLayer {
    #[default]
    Progression,
    Utility,
    Staff,
}

impl GroupLayer {
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "progression" | "rpg" | "rank" => Some(Self::Progression),
            "utility" | "supporter" | "cosmetic" => Some(Self::Utility),
            "staff" | "mod" | "admin" => Some(Self::Staff),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Progression => "progression",
            Self::Utility => "utility",
            Self::Staff => "staff",
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PermContext<'a> {
    pub world: Option<&'a str>,
    pub gamemode: Option<&'a str>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct PermsConfig {
    pub default_group: String,
    pub debug_checks: bool,
    /// Plugin IDs allowed to mutate groups/tracks via IPC v1.
    pub ipc_write_allowlist: Vec<String>,
}

impl Default for PermsConfig {
    fn default() -> Self {
        Self {
            default_group: "default".into(),
            debug_checks: false,
            ipc_write_allowlist: vec!["friendlyoaks-core".into()],
        }
    }
}

impl PermsConfig {
    pub fn from_toml(src: &str) -> Result<Self, String> {
        let cfg: Self = toml::from_str(src).map_err(|e| e.to_string())?;
        if cfg.default_group.trim().is_empty() {
            return Err("default_group cannot be empty".into());
        }
        Ok(cfg)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PermNode {
    pub node: String,
    #[serde(default = "default_true")]
    pub value: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub world: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gamemode: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expires_at_secs: Option<u64>,
}

fn default_true() -> bool {
    true
}

impl PermNode {
    pub fn is_active(&self, ctx: &PermContext<'_>, now_secs: u64) -> bool {
        if let Some(exp) = self.expires_at_secs
            && now_secs >= exp
        {
            return false;
        }
        if let Some(req_world) = &self.world {
            match ctx.world {
                Some(cur) if req_world.eq_ignore_ascii_case(cur) => {}
                _ => return false,
            }
        }
        if let Some(req_gm) = &self.gamemode {
            match ctx.gamemode {
                Some(cur) if req_gm.eq_ignore_ascii_case(cur) => {}
                _ => return false,
            }
        }
        true
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GroupAssignment {
    pub group: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub world: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gamemode: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expires_at_secs: Option<u64>,
}

impl GroupAssignment {
    pub fn is_active(&self, ctx: &PermContext<'_>, now_secs: u64) -> bool {
        if let Some(exp) = self.expires_at_secs
            && now_secs >= exp
        {
            return false;
        }
        if let Some(req_world) = &self.world {
            match ctx.world {
                Some(cur) if req_world.eq_ignore_ascii_case(cur) => {}
                _ => return false,
            }
        }
        if let Some(req_gm) = &self.gamemode {
            match ctx.gamemode {
                Some(cur) if req_gm.eq_ignore_ascii_case(cur) => {}
                _ => return false,
            }
        }
        true
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Group {
    pub layer: GroupLayer,
    pub weight: i32,
    pub parents: Vec<String>,
    pub permissions: Vec<PermNode>,
    /// Free-form metadata: prefix, suffix, color, badge, badge_font, display_name, etc.
    pub meta: BTreeMap<String, String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct GroupsFile {
    pub groups: BTreeMap<String, Group>,
}

impl Default for GroupsFile {
    fn default() -> Self {
        let mut groups = BTreeMap::new();

        let mut default_meta = BTreeMap::new();
        default_meta.insert("display_name".into(), "Adventurer".into());
        default_meta.insert("badge".into(), "Adventurer".into());
        default_meta.insert("color".into(), "#7FB36A".into());
        groups.insert(
            "default".into(),
            Group {
                layer: GroupLayer::Progression,
                weight: 0,
                parents: Vec::new(),
                permissions: Vec::new(),
                meta: default_meta,
            },
        );

        let mut staff_meta = BTreeMap::new();
        staff_meta.insert("display_name".into(), "Staff".into());
        staff_meta.insert("badge".into(), "Staff".into());
        staff_meta.insert("color".into(), "#F3C93F".into());
        groups.insert(
            "staff".into(),
            Group {
                layer: GroupLayer::Staff,
                weight: 100,
                parents: vec!["default".into()],
                permissions: vec![PermNode {
                    node: "*".into(),
                    value: true,
                    world: None,
                    gamemode: None,
                    expires_at_secs: None,
                }],
                meta: staff_meta,
            },
        );

        Self { groups }
    }
}

impl GroupsFile {
    pub fn from_toml(src: &str) -> Result<Self, String> {
        toml::from_str(src).map_err(|e| e.to_string())
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Track {
    pub layer: GroupLayer,
    pub groups: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct TracksFile {
    pub tracks: BTreeMap<String, Track>,
}

impl TracksFile {
    pub fn from_toml(src: &str) -> Result<Self, String> {
        toml::from_str(src).map_err(|e| e.to_string())
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct UserRecord {
    pub last_name: Option<String>,
    pub groups: Vec<GroupAssignment>,
    pub permissions: Vec<PermNode>,
    pub meta: BTreeMap<String, String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct UsersFile {
    pub users: BTreeMap<String, UserRecord>,
}

/// Parses human durations like `30s`, `15m`, `2h`, `7d` into seconds.
pub fn parse_duration_secs(raw: &str) -> Option<u64> {
    let s = raw.trim();
    if s.is_empty() {
        return None;
    }
    let (num_part, mult) = if let Some(n) = s.strip_suffix('s') {
        (n, 1u64)
    } else if let Some(n) = s.strip_suffix('m') {
        (n, 60u64)
    } else if let Some(n) = s.strip_suffix('h') {
        (n, 3600u64)
    } else if let Some(n) = s.strip_suffix('d') {
        (n, 86_400u64)
    } else {
        (s, 1u64)
    };
    let val: u64 = num_part.parse().ok()?;
    if val == 0 {
        return None;
    }
    val.checked_mul(mult)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_durations_and_layers() {
        assert_eq!(parse_duration_secs("45s"), Some(45));
        assert_eq!(parse_duration_secs("10m"), Some(600));
        assert_eq!(parse_duration_secs("2h"), Some(7200));
        assert_eq!(parse_duration_secs("7d"), Some(604_800));
        assert_eq!(parse_duration_secs("0s"), None);
        assert_eq!(
            GroupLayer::parse("progression"),
            Some(GroupLayer::Progression)
        );
        assert_eq!(GroupLayer::parse("utility"), Some(GroupLayer::Utility));
        assert_eq!(GroupLayer::parse("staff"), Some(GroupLayer::Staff));
    }

    #[test]
    fn default_groups_round_trip_toml() {
        let gf = GroupsFile::default();
        let raw = toml::to_string_pretty(&gf).unwrap();
        let parsed = GroupsFile::from_toml(&raw).unwrap();
        assert_eq!(gf, parsed);
    }
}
