mod commands;
mod state;
mod ui;

use std::sync::{Arc, Mutex};

use oakperms_core::{
    IpcRequest, IpcResponse, PermContext, ResolutionOutcome,
    ipc::{decode_request, encode_response},
};
use pumpkin_plugin_api::{
    Context, Plugin, PluginMetadata, Result, Server,
    events::{
        EventHandler, EventPriority, EventRef, PlayerJoinEvent, PlayerLeaveEvent,
        PlayerPermissionCheckEvent,
    },
    permission::{Permission, PermissionDefault, PermissionLevel},
    permissions::FS_WRITE_DATA,
    register_plugin,
    scheduler::{cancel_task, schedule_repeating_task},
};
use state::{PermsState, SharedPerms, gamemode_str, now_secs, player_uuid};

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
            authors: vec!["okereke-dev".into()],
            description: "Fast layered groups, inheritance, wildcards, contexts, governance audit, metadata, and IPC permission plugin for Pumpkin.".into(),
            dependencies: Vec::new(),
            permissions: vec![FS_WRITE_DATA.into()],
        }
    }

    async fn on_load(&self, context: Context) -> Result<()> {
        {
            let mut guard = self.state.lock().expect("OakPerms lock poisoned");
            guard.load_all()?;
        }

        context.register_permission(&Permission {
            node: PERM_ADMIN.into(),
            description: "Allows managing OakPerms groups, users, permissions, tracks, and audits."
                .into(),
            default: PermissionDefault::Op(PermissionLevel::Four),
            children: Vec::new(),
        })?;

        context.register_event_handler::<PlayerPermissionCheckEvent, _>(
            PermsEvents(self.state.clone()),
            EventPriority::Normal,
            true,
        );
        context.register_event_handler::<PlayerJoinEvent, _>(
            PermsEvents(self.state.clone()),
            EventPriority::Normal,
            false,
        );
        context.register_event_handler::<PlayerLeaveEvent, _>(
            PermsEvents(self.state.clone()),
            EventPriority::Normal,
            false,
        );

        commands::register(&context, self.state.clone()).await?;

        let state_for_flush = self.state.clone();
        let task = schedule_repeating_task(200, 200, move |_server| {
            let state = state_for_flush.clone();
            async move {
                state.lock().expect("OakPerms lock poisoned").flush_dirty();
            }
        });
        *self.flush_task.lock().expect("OakPerms task lock poisoned") = Some(task);

        tracing::info!(
            "OakPerms {} loaded (layered groups, wildcards, world+gamemode contexts, diff, audit, verbose, IPC v1).",
            env!("CARGO_PKG_VERSION")
        );
        Ok(())
    }

    async fn on_unload(&self, _context: Context) -> Result<()> {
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

    async fn handle_ipc_message(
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
                let ctx = PermContext {
                    world: world.as_deref(),
                    gamemode: None,
                };
                let res = match guard
                    .engine
                    .check_cached(&player_uuid, &permission, &ctx, now)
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
                let ctx = PermContext {
                    world: world.as_deref(),
                    gamemode: None,
                };
                IpcResponse::UserSummary(guard.engine.user_summary(&player_uuid, &ctx, now))
            }
            IpcRequest::GetMeta {
                player_uuid,
                key,
                world,
            } => {
                let guard = self.state.lock().expect("OakPerms lock poisoned");
                let ctx = PermContext {
                    world: world.as_deref(),
                    gamemode: None,
                };
                let summary = guard.engine.user_summary(&player_uuid, &ctx, now);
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
                    match guard
                        .engine
                        .add_user_group(&player_uuid, &group, None, None, exp)
                    {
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
    async fn handle(&self, server: Server, event_ref: EventRef<'_, PlayerPermissionCheckEvent>) {
        let Ok(mut event) = event_ref.get() else {
            return;
        };
        let uuid = player_uuid(&event.player);
        let world = event.player.get_world().get_dimension();
        let gm = gamemode_str(event.player.get_gamemode());
        let ctx = PermContext {
            world: Some(&world),
            gamemode: Some(gm),
        };
        let now = now_secs();

        let (outcome, verbose_info, subscribers) = {
            let mut guard = self.0.lock().expect("OakPerms lock poisoned");
            guard.observed_nodes.insert(event.permission.clone());
            let want_verbose = guard.verbose_console || !guard.verbose_subscribers.is_empty();
            if want_verbose {
                let d = guard
                    .engine
                    .check_detailed(&uuid, &event.permission, &ctx, now);
                let final_res = match d.outcome {
                    ResolutionOutcome::Allow => true,
                    ResolutionOutcome::Deny => false,
                    ResolutionOutcome::Unset => event.permission_result,
                };
                if guard.verbose_console {
                    tracing::info!(
                        "[OakPerms] {} -> {} = {} (src={}, rule={}, world={}, gm={})",
                        event.player.get_name(),
                        event.permission,
                        final_res,
                        d.source,
                        d.matched_node.as_deref().unwrap_or("-"),
                        world,
                        gm
                    );
                }
                let subs = if guard.verbose_subscribers.is_empty() {
                    Vec::new()
                } else {
                    guard.verbose_subscribers.iter().cloned().collect()
                };
                (d.outcome, Some((final_res, d.source, d.matched_node)), subs)
            } else {
                let o = guard
                    .engine
                    .check_cached(&uuid, &event.permission, &ctx, now);
                (o, None, Vec::new())
            }
        };

        let mut changed = false;
        match outcome {
            ResolutionOutcome::Allow => {
                event.permission_result = true;
                changed = true;
            }
            ResolutionOutcome::Deny => {
                event.permission_result = false;
                changed = true;
            }
            ResolutionOutcome::Unset => {}
        }

        let target_name = if verbose_info.is_some() && !subscribers.is_empty() {
            Some(event.player.get_name())
        } else {
            None
        };
        let perm_name = event.permission.clone();

        if changed {
            let _ = event_ref.set(event);
        }

        if let (Some((final_res, source, matched_rule)), Some(target_name)) =
            (verbose_info, target_name)
        {
            for p in server.get_all_players() {
                if subscribers.contains(&player_uuid(&p)) {
                    p.send_system_message(
                        ui::verbose_line(
                            &target_name,
                            &perm_name,
                            final_res,
                            &source,
                            matched_rule.as_deref(),
                            &world,
                            gm,
                        ),
                        false,
                    );
                }
            }
        }
    }
}

impl EventHandler<PlayerJoinEvent> for PermsEvents {
    async fn handle(&self, _server: Server, event_ref: EventRef<'_, PlayerJoinEvent>) {
        let Ok(event) = event_ref.get() else {
            return;
        };
        let uuid = player_uuid(&event.player);
        let name = event.player.get_name();
        let mut guard = self.0.lock().expect("OakPerms lock poisoned");
        let entry = guard.engine.users.users.entry(uuid.clone()).or_default();
        if entry.last_name.as_deref() != Some(&name) {
            entry.last_name = Some(name);
            guard.users_dirty = true;
        }
        guard.engine.invalidate_user_cache(&uuid);
    }
}

impl EventHandler<PlayerLeaveEvent> for PermsEvents {
    async fn handle(&self, _server: Server, event_ref: EventRef<'_, PlayerLeaveEvent>) {
        let Ok(event) = event_ref.get() else {
            return;
        };
        let uuid = player_uuid(&event.player);
        let mut guard = self.0.lock().expect("OakPerms lock poisoned");
        guard.engine.invalidate_user_cache(&uuid);
        guard.verbose_subscribers.remove(&uuid);
    }
}

register_plugin!(OakPerms);
