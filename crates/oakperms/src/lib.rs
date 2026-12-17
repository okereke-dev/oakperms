mod commands;
mod state;

use std::sync::{Arc, Mutex};

use oakperms_core::{
    IpcRequest, IpcResponse, ResolutionOutcome,
    ipc::{decode_request, encode_response},
};
use pumpkin_plugin_api::{
    Context, Plugin, PluginMetadata, Result, Server,
    events::{
        EventData, EventHandler, EventPriority, PlayerJoinEvent, PlayerLeaveEvent,
        PlayerPermissionCheckEvent,
    },
    permission::{Permission, PermissionDefault, PermissionLevel},
    permissions::FS_WRITE_DATA,
    register_plugin,
    scheduler::{SchedulerExt, cancel_task},
};
use state::{PermsState, SharedPerms, now_secs, player_uuid};

pub const PERM_ADMIN: &str = "oakperms:admin";

struct OakPerms {
    state: SharedPerms,
    flush_task: Mutex<Option<u32>>,
}

impl Plugin for OakPerms {
    fn new() -> Self {
        Self {
            state: Arc::new(Mutex::new(PermsState::new())),
            flush_task: Mutex::new(None),
        }
    }

    fn metadata(&self) -> PluginMetadata {
        PluginMetadata {
            name: "oakperms".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            authors: vec!["Friendly Oaks".into()],
            description: "Fast group, inheritance, wildcard, metadata, and IPC permission plugin for Pumpkin.".into(),
            dependencies: Vec::new(),
            permissions: vec![FS_WRITE_DATA.into()],
        }
    }

    fn on_load(&self, context: Context) -> Result<()> {
        {
            let mut guard = self.state.lock().expect("OakPerms lock poisoned");
            guard.load_all()?;
        }

        context.register_permission(&Permission {
            node: PERM_ADMIN.into(),
            description: "Allows managing OakPerms groups, users, permissions, and tracks.".into(),
            default: PermissionDefault::Op(PermissionLevel::Four),
            children: Vec::new(),
        })?;

        // Blocking handler: directly overrides Pumpkin's permission decision when a rule matches.
        context.register_event_handler::<PlayerPermissionCheckEvent, _>(
            PermsEvents(self.state.clone()),
            EventPriority::Normal,
            true,
        )?;
        // Non-blocking observers for player lifecycle / cache cleanup.
        context.register_event_handler::<PlayerJoinEvent, _>(
            PermsEvents(self.state.clone()),
            EventPriority::Normal,
            false,
        )?;
        context.register_event_handler::<PlayerLeaveEvent, _>(
            PermsEvents(self.state.clone()),
            EventPriority::Normal,
            false,
        )?;

        commands::register(&context, self.state.clone())?;

        let state_for_flush = self.state.clone();
        let task = context.schedule_repeating_task(200, 200, move |_server| {
            state_for_flush
                .lock()
                .expect("OakPerms lock poisoned")
                .flush_dirty();
        });
        *self.flush_task.lock().expect("OakPerms task lock poisoned") = Some(task);

        tracing::info!(
            "OakPerms {} loaded (groups, wildcards, expiry, tracks, IPC v1).",
            env!("CARGO_PKG_VERSION")
        );
        Ok(())
    }

    fn on_unload(&self, _context: Context) -> Result<()> {
        if let Some(task) = self
            .flush_task
            .lock()
            .expect("OakPerms task lock poisoned")
            .take()
        {
            cancel_task(task);
        }
        let mut guard = self.state.lock().expect("OakPerms lock poisoned");
        guard.flush_dirty();
        let _ = guard.save_groups();
        let _ = guard.save_users();
        Ok(())
    }

    fn handle_ipc_message(
        &self,
        sender: String,
        message: Vec<u8>,
    ) -> std::result::Result<Vec<u8>, String> {
        let req = decode_request(&message)?;
        let now = now_secs();
        let resp = match req {
            IpcRequest::Ping => IpcResponse::Pong {
                plugin: "oakperms".into(),
                plugin_version: env!("CARGO_PKG_VERSION").into(),
            },
            IpcRequest::HasPermission {
                player_uuid,
                permission,
                world,
            } => {
                let mut guard = self.state.lock().expect("OakPerms lock poisoned");
                let res = match guard
                    .engine
                    .check_cached(&player_uuid, &permission, world.as_deref(), now)
                {
                    ResolutionOutcome::Allow => Some(true),
                    ResolutionOutcome::Deny => Some(false),
                    ResolutionOutcome::Unset => None,
                };
                IpcResponse::PermissionResult {
                    player_uuid,
                    permission,
                    result: res,
                }
            }
            IpcRequest::GetUserSummary { player_uuid, world } => {
                let guard = self.state.lock().expect("OakPerms lock poisoned");
                IpcResponse::UserSummary(guard.engine.user_summary(
                    &player_uuid,
                    world.as_deref(),
                    now,
                ))
            }
            IpcRequest::GetMeta {
                player_uuid,
                key,
                world,
            } => {
                let guard = self.state.lock().expect("OakPerms lock poisoned");
                let summary = guard
                    .engine
                    .user_summary(&player_uuid, world.as_deref(), now);
                IpcResponse::MetaValue {
                    player_uuid,
                    value: summary.meta.get(&key).cloned(),
                    key,
                }
            }
            IpcRequest::AddGroup {
                player_uuid,
                group,
                duration_secs,
            } => {
                let mut guard = self.state.lock().expect("OakPerms lock poisoned");
                if !guard
                    .engine
                    .config
                    .ipc_write_allowlist
                    .iter()
                    .any(|p| p == &sender)
                {
                    IpcResponse::Error {
                        message: format!("Plugin '{sender}' is not in ipc_write_allowlist."),
                    }
                } else {
                    let exp = duration_secs.map(|d| now.saturating_add(d));
                    match guard.engine.add_user_group(&player_uuid, &group, None, exp) {
                        Ok(()) => {
                            guard.users_dirty = true;
                            IpcResponse::Ok {
                                message: format!("Added group '{group}'."),
                            }
                        }
                        Err(message) => IpcResponse::Error { message },
                    }
                }
            }
            IpcRequest::RemoveGroup { player_uuid, group } => {
                let mut guard = self.state.lock().expect("OakPerms lock poisoned");
                if !guard
                    .engine
                    .config
                    .ipc_write_allowlist
                    .iter()
                    .any(|p| p == &sender)
                {
                    IpcResponse::Error {
                        message: format!("Plugin '{sender}' is not in ipc_write_allowlist."),
                    }
                } else {
                    guard.engine.remove_user_group(&player_uuid, &group);
                    guard.users_dirty = true;
                    IpcResponse::Ok {
                        message: format!("Removed group '{group}'."),
                    }
                }
            }
            IpcRequest::Promote { player_uuid, track } => {
                let mut guard = self.state.lock().expect("OakPerms lock poisoned");
                if !guard
                    .engine
                    .config
                    .ipc_write_allowlist
                    .iter()
                    .any(|p| p == &sender)
                {
                    IpcResponse::Error {
                        message: format!("Plugin '{sender}' is not in ipc_write_allowlist."),
                    }
                } else {
                    match guard.engine.promote(&player_uuid, &track) {
                        Ok(next) => {
                            guard.users_dirty = true;
                            IpcResponse::Ok { message: next }
                        }
                        Err(message) => IpcResponse::Error { message },
                    }
                }
            }
            IpcRequest::Demote { player_uuid, track } => {
                let mut guard = self.state.lock().expect("OakPerms lock poisoned");
                if !guard
                    .engine
                    .config
                    .ipc_write_allowlist
                    .iter()
                    .any(|p| p == &sender)
                {
                    IpcResponse::Error {
                        message: format!("Plugin '{sender}' is not in ipc_write_allowlist."),
                    }
                } else {
                    match guard.engine.demote(&player_uuid, &track) {
                        Ok(prev) => {
                            guard.users_dirty = true;
                            IpcResponse::Ok { message: prev }
                        }
                        Err(message) => IpcResponse::Error { message },
                    }
                }
            }
        };
        encode_response(resp)
    }
}

struct PermsEvents(SharedPerms);

impl EventHandler<PlayerPermissionCheckEvent> for PermsEvents {
    fn handle(
        &self,
        _server: Server,
        mut event: EventData<PlayerPermissionCheckEvent>,
    ) -> EventData<PlayerPermissionCheckEvent> {
        let uuid = player_uuid(&event.player);
        let world = event.player.get_world().get_dimension();
        let outcome = self
            .0
            .lock()
            .expect("OakPerms lock poisoned")
            .engine
            .check_cached(&uuid, &event.permission, Some(&world), now_secs());
        match outcome {
            ResolutionOutcome::Allow => event.permission_result = true,
            ResolutionOutcome::Deny => event.permission_result = false,
            ResolutionOutcome::Unset => {}
        }
        event
    }
}

impl EventHandler<PlayerJoinEvent> for PermsEvents {
    fn handle(
        &self,
        _server: Server,
        event: EventData<PlayerJoinEvent>,
    ) -> EventData<PlayerJoinEvent> {
        let uuid = player_uuid(&event.player);
        let name = event.player.get_name();
        let mut guard = self.0.lock().expect("OakPerms lock poisoned");
        let entry = guard.engine.users.users.entry(uuid.clone()).or_default();
        if entry.last_name.as_deref() != Some(&name) {
            entry.last_name = Some(name);
            guard.users_dirty = true;
        }
        guard.engine.invalidate_user_cache(&uuid);
        event
    }
}

impl EventHandler<PlayerLeaveEvent> for PermsEvents {
    fn handle(
        &self,
        _server: Server,
        event: EventData<PlayerLeaveEvent>,
    ) -> EventData<PlayerLeaveEvent> {
        let uuid = player_uuid(&event.player);
        self.0
            .lock()
            .expect("OakPerms lock poisoned")
            .engine
            .invalidate_user_cache(&uuid);
        event
    }
}

register_plugin!(OakPerms);
