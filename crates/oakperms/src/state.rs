use std::{
    collections::BTreeSet,
    fs,
    io::ErrorKind,
    sync::{Arc, Mutex},
    time::{SystemTime, UNIX_EPOCH},
};

use oakperms_core::{GroupsFile, PermissionEngine, PermsConfig, TracksFile, UsersFile};
use pumpkin_plugin_api::{common::GameMode, player::Player};
use serde::{Deserialize, Serialize};

pub const CONFIG_PATH: &str = "/data/config.toml";
pub const GROUPS_PATH: &str = "/data/groups.toml";
pub const TRACKS_PATH: &str = "/data/tracks.toml";
pub const USERS_PATH: &str = "/data/users.json";

pub struct PermsState {
    pub engine: PermissionEngine,
    pub groups_dirty: bool,
    pub users_dirty: bool,
    /// When true, logs every permission check decision to server console (tracing::info).
    pub verbose_console: bool,
    /// Player UUIDs subscribed to live verbose check messages in chat.
    pub verbose_subscribers: BTreeSet<String>,
    /// Permission nodes observed since startup (for `/perms audit`).
    pub observed_nodes: BTreeSet<String>,
}

pub type SharedPerms = Arc<Mutex<PermsState>>;

impl PermsState {
    pub fn new() -> Self {
        Self {
            engine: PermissionEngine::default(),
            groups_dirty: false,
            users_dirty: false,
            verbose_console: false,
            verbose_subscribers: BTreeSet::new(),
            observed_nodes: BTreeSet::new(),
        }
    }

    pub fn load_all(&mut self) -> Result<(), String> {
        let config =
            load_or_create_toml(CONFIG_PATH, PermsConfig::default, PermsConfig::from_toml)?;
        let groups = load_or_create_toml(GROUPS_PATH, GroupsFile::default, GroupsFile::from_toml)?;
        let tracks = load_or_create_toml(TRACKS_PATH, TracksFile::default, TracksFile::from_toml)?;
        let users: UsersFile = load_json_or_default(USERS_PATH)?;
        self.verbose_console = config.debug_checks;
        self.engine = PermissionEngine::new(config, groups, tracks, users);
        self.groups_dirty = false;
        self.users_dirty = false;
        Ok(())
    }

    /// Safe reload: parses config, groups, and tracks before swapping, preserving users & rollback on error.
    pub fn reload_configs(&mut self) -> Result<(), String> {
        let config =
            load_or_create_toml(CONFIG_PATH, PermsConfig::default, PermsConfig::from_toml)?;
        let groups = load_or_create_toml(GROUPS_PATH, GroupsFile::default, GroupsFile::from_toml)?;
        let tracks = load_or_create_toml(TRACKS_PATH, TracksFile::default, TracksFile::from_toml)?;
        self.verbose_console = config.debug_checks;
        self.engine.config = config;
        self.engine.groups = groups;
        self.engine.tracks = tracks;
        self.engine.invalidate_all_caches();
        self.groups_dirty = false;
        Ok(())
    }

    pub fn save_groups(&self) -> Result<(), String> {
        let raw = toml::to_string_pretty(&self.engine.groups).map_err(|e| e.to_string())?;
        write_atomic(GROUPS_PATH, &raw)
    }

    pub fn save_users(&self) -> Result<(), String> {
        let raw = serde_json::to_string_pretty(&self.engine.users).map_err(|e| e.to_string())?;
        write_atomic(USERS_PATH, &raw)
    }

    pub fn flush_dirty(&mut self) {
        if self.groups_dirty && self.save_groups().is_ok() {
            self.groups_dirty = false;
        }
        if self.users_dirty && self.save_users().is_ok() {
            self.users_dirty = false;
        }
    }
}

fn load_or_create_toml<T, D, P>(path: &str, default_fn: D, parse_fn: P) -> Result<T, String>
where
    T: Serialize,
    D: FnOnce() -> T,
    P: FnOnce(&str) -> Result<T, String>,
{
    match fs::read_to_string(path) {
        Ok(raw) => parse_fn(&raw).map_err(|e| format!("{path}: {e}")),
        Err(err) if err.kind() == ErrorKind::NotFound => {
            let val = default_fn();
            let raw = toml::to_string_pretty(&val).map_err(|e| e.to_string())?;
            write_atomic(path, &raw)?;
            Ok(val)
        }
        Err(err) => Err(format!("{path}: {err}")),
    }
}

fn load_json_or_default<T: Default + for<'de> Deserialize<'de>>(path: &str) -> Result<T, String> {
    match fs::read_to_string(path) {
        Ok(raw) => serde_json::from_str(&raw).map_err(|e| format!("{path}: {e}")),
        Err(err) if err.kind() == ErrorKind::NotFound => Ok(T::default()),
        Err(err) => Err(format!("{path}: {err}")),
    }
}

fn write_atomic(path: &str, contents: &str) -> Result<(), String> {
    let tmp = format!("{path}.tmp");
    fs::write(&tmp, contents).map_err(|e| format!("write {tmp}: {e}"))?;
    fs::rename(&tmp, path).map_err(|e| format!("rename {tmp} -> {path}: {e}"))
}

pub fn player_uuid(player: &Player) -> String {
    let id = player.get_id();
    format!("{:016x}{:016x}", id.high, id.low)
}

pub fn gamemode_str(mode: GameMode) -> &'static str {
    match mode {
        GameMode::Survival => "survival",
        GameMode::Creative => "creative",
        GameMode::Adventure => "adventure",
        GameMode::Spectator => "spectator",
    }
}

pub fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}
