use oakperms_core::{Group, GroupLayer, PermContext, PermNode, parse_duration_secs};
use pumpkin_plugin_api::{
    Context, Result, Server,
    command::{
        Arg, ArgumentType, Command, CommandError, CommandNode, CommandSender, CommandSuggestion,
        CommandSuggestions, ConsumedArgs, StringType, SuggestionRequest,
    },
    command_wit::Number,
    commands::{CommandHandler, CommandSuggestionHandler},
    player::Player,
    text::TextComponent,
};

use crate::{
    PERM_ADMIN,
    state::{SharedPerms, gamemode_str, now_secs, player_uuid},
    ui,
};

fn cmd_err(msg: impl Into<String>) -> CommandError {
    CommandError::CommandFailed(ui::err(&msg.into()))
}

fn extract_player(args: &ConsumedArgs, server: &Server, key: &str) -> Result<Player, CommandError> {
    match args.get_value(key) {
        Arg::Players(mut list) if !list.is_empty() => Ok(list.remove(0)),
        Arg::Simple(name) => server
            .get_player_by_name(&name)
            .ok_or_else(|| cmd_err(format!("Player '{name}' is not online."))),
        _ => Err(cmd_err("Specify an online player.")),
    }
}

struct GroupSuggestions(SharedPerms);
impl CommandSuggestionHandler for GroupSuggestions {
    async fn suggest(
        &self,
        _sender: CommandSender,
        _server: Server,
        request: SuggestionRequest,
    ) -> CommandSuggestions {
        let prefix = request.remaining.to_ascii_lowercase();
        let guard = self.0.lock().expect("OakPerms lock poisoned");
        let mut groups: Vec<_> = guard
            .engine
            .groups
            .groups
            .iter()
            .filter(|(name, _)| name.to_ascii_lowercase().starts_with(&prefix))
            .collect();
        groups.sort_by(|a, b| b.1.weight.cmp(&a.1.weight).then_with(|| a.0.cmp(b.0)));

        let values = groups
            .into_iter()
            .map(|(name, g)| CommandSuggestion {
                value: name.clone(),
                tooltip: Some(ui::text(
                    &format!("{} · weight {}", g.layer.as_str(), g.weight),
                    ui::layer_color(g.layer),
                )),
            })
            .collect();
        CommandSuggestions {
            start: request.start,
            length: request.remaining.len() as u32,
            values,
        }
    }
}

struct TrackSuggestions(SharedPerms);
impl CommandSuggestionHandler for TrackSuggestions {
    async fn suggest(
        &self,
        _sender: CommandSender,
        _server: Server,
        request: SuggestionRequest,
    ) -> CommandSuggestions {
        let prefix = request.remaining.to_ascii_lowercase();
        let guard = self.0.lock().expect("OakPerms lock poisoned");
        let values = guard
            .engine
            .tracks
            .tracks
            .iter()
            .filter(|(name, _)| name.to_ascii_lowercase().starts_with(&prefix))
            .map(|(name, t)| CommandSuggestion {
                value: name.clone(),
                tooltip: Some(ui::text(&t.groups.join(" → "), ui::CREAM)),
            })
            .collect();
        CommandSuggestions {
            start: request.start,
            length: request.remaining.len() as u32,
            values,
        }
    }
}

struct MetaKeySuggestions;
impl CommandSuggestionHandler for MetaKeySuggestions {
    async fn suggest(
        &self,
        _sender: CommandSender,
        _server: Server,
        request: SuggestionRequest,
    ) -> CommandSuggestions {
        let prefix = request.remaining.to_ascii_lowercase();
        let values = [
            ("badge", "Overhead nameplate line 1"),
            ("badge_font", "Custom resource pack font for badge"),
            ("color", "Hex color (e.g. #8FD16A)"),
            ("prefix", "Chat prefix"),
            ("suffix", "Chat suffix"),
            ("display_name", "Human-readable rank name"),
        ]
        .into_iter()
        .filter(|(k, _)| k.starts_with(&prefix))
        .map(|(k, tip)| CommandSuggestion {
            value: k.into(),
            tooltip: Some(ui::text(tip, ui::INFO)),
        })
        .collect();
        CommandSuggestions {
            start: request.start,
            length: request.remaining.len() as u32,
            values,
        }
    }
}

fn group_arg(name: &str, state: &SharedPerms) -> CommandNode {
    CommandNode::argument(name, &ArgumentType::String(StringType::SingleWord))
        .suggest(GroupSuggestions(state.clone()))
}

pub async fn register(context: &Context, state: SharedPerms) -> Result<()> {
    let group_node = CommandNode::literal("group")
        .then(CommandNode::literal("list").execute(GroupList(state.clone())))
        .then(
            CommandNode::literal("create").then(
                CommandNode::argument("name", &ArgumentType::String(StringType::SingleWord))
                    .execute(GroupCreate(state.clone())),
            ),
        )
        .then(
            CommandNode::literal("delete")
                .then(group_arg("name", &state).execute(GroupDelete(state.clone()))),
        )
        .then(
            CommandNode::literal("info")
                .then(group_arg("name", &state).execute(GroupInfo(state.clone()))),
        )
        .then(
            CommandNode::literal("weight").then(
                group_arg("name", &state).then(
                    CommandNode::argument(
                        "weight",
                        &ArgumentType::Integer((Some(-10000), Some(10000))),
                    )
                    .execute(GroupWeight(state.clone())),
                ),
            ),
        )
        .then(
            CommandNode::literal("layer").then(
                group_arg("name", &state)
                    .then(
                        CommandNode::literal("progression")
                            .execute(GroupSetLayer(state.clone(), GroupLayer::Progression)),
                    )
                    .then(
                        CommandNode::literal("utility")
                            .execute(GroupSetLayer(state.clone(), GroupLayer::Utility)),
                    )
                    .then(
                        CommandNode::literal("staff")
                            .execute(GroupSetLayer(state.clone(), GroupLayer::Staff)),
                    ),
            ),
        )
        .then(
            CommandNode::literal("set").then(
                group_arg("name", &state).then(
                    CommandNode::argument("node", &ArgumentType::String(StringType::Quotable))
                        .then(
                            CommandNode::literal("true").execute(GroupSetPerm(state.clone(), true)),
                        )
                        .then(
                            CommandNode::literal("false")
                                .execute(GroupSetPerm(state.clone(), false)),
                        ),
                ),
            ),
        )
        .then(
            CommandNode::literal("unset").then(
                group_arg("name", &state).then(
                    CommandNode::argument("node", &ArgumentType::String(StringType::Quotable))
                        .execute(GroupUnsetPerm(state.clone())),
                ),
            ),
        )
        .then(
            CommandNode::literal("parent")
                .then(CommandNode::literal("add").then(
                    group_arg("name", &state).then(
                        group_arg("parent", &state).execute(GroupParent(state.clone(), true)),
                    ),
                ))
                .then(CommandNode::literal("remove").then(
                    group_arg("name", &state).then(
                        group_arg("parent", &state).execute(GroupParent(state.clone(), false)),
                    ),
                )),
        )
        .then(
            CommandNode::literal("meta").then(
                CommandNode::literal("set").then(
                    group_arg("name", &state).then(
                        CommandNode::argument("key", &ArgumentType::String(StringType::SingleWord))
                            .suggest(MetaKeySuggestions)
                            .then(
                                CommandNode::argument(
                                    "value",
                                    &ArgumentType::String(StringType::Greedy),
                                )
                                .execute(GroupMetaSet(state.clone())),
                            ),
                    ),
                ),
            ),
        );

    let user_node = CommandNode::literal("user").then(
        CommandNode::argument("player", &ArgumentType::Players)
            .then(CommandNode::literal("info").execute(UserInfo(state.clone())))
            .then(
                CommandNode::literal("set").then(
                    CommandNode::argument("node", &ArgumentType::String(StringType::Quotable))
                        .then(
                            CommandNode::literal("true")
                                .execute(UserSetPerm(state.clone(), true, false))
                                .then(
                                    CommandNode::argument(
                                        "duration",
                                        &ArgumentType::String(StringType::SingleWord),
                                    )
                                    .execute(UserSetPerm(
                                        state.clone(),
                                        true,
                                        true,
                                    )),
                                ),
                        )
                        .then(
                            CommandNode::literal("false")
                                .execute(UserSetPerm(state.clone(), false, false))
                                .then(
                                    CommandNode::argument(
                                        "duration",
                                        &ArgumentType::String(StringType::SingleWord),
                                    )
                                    .execute(UserSetPerm(
                                        state.clone(),
                                        false,
                                        true,
                                    )),
                                ),
                        ),
                ),
            )
            .then(
                CommandNode::literal("unset").then(
                    CommandNode::argument("node", &ArgumentType::String(StringType::Quotable))
                        .execute(UserUnsetPerm(state.clone())),
                ),
            )
            .then(
                CommandNode::literal("parent")
                    .then(
                        CommandNode::literal("add").then(
                            group_arg("group", &state)
                                .execute(UserGroupAdd(state.clone(), false))
                                .then(
                                    CommandNode::argument(
                                        "duration",
                                        &ArgumentType::String(StringType::SingleWord),
                                    )
                                    .execute(UserGroupAdd(state.clone(), true)),
                                ),
                        ),
                    )
                    .then(
                        CommandNode::literal("remove").then(
                            group_arg("group", &state).execute(UserGroupRemove(state.clone())),
                        ),
                    ),
            )
            .then(
                CommandNode::literal("meta").then(
                    CommandNode::literal("set").then(
                        CommandNode::argument("key", &ArgumentType::String(StringType::SingleWord))
                            .suggest(MetaKeySuggestions)
                            .then(
                                CommandNode::argument(
                                    "value",
                                    &ArgumentType::String(StringType::Greedy),
                                )
                                .execute(UserMetaSet(state.clone())),
                            ),
                    ),
                ),
            )
            .then(
                CommandNode::literal("promote").then(
                    CommandNode::argument("track", &ArgumentType::String(StringType::SingleWord))
                        .suggest(TrackSuggestions(state.clone()))
                        .execute(UserTrack(state.clone(), true)),
                ),
            )
            .then(
                CommandNode::literal("demote").then(
                    CommandNode::argument("track", &ArgumentType::String(StringType::SingleWord))
                        .suggest(TrackSuggestions(state.clone()))
                        .execute(UserTrack(state.clone(), false)),
                ),
            ),
    );

    let check_node = CommandNode::literal("check").then(
        CommandNode::argument("player", &ArgumentType::Players).then(
            CommandNode::argument("node", &ArgumentType::String(StringType::Quotable))
                .execute(CheckPerm(state.clone())),
        ),
    );

    let diff_node = CommandNode::literal("diff").then(
        group_arg("group_a", &state)
            .then(group_arg("group_b", &state).execute(DiffGroupsCmd(state.clone()))),
    );

    let verbose_node = CommandNode::literal("verbose")
        .then(CommandNode::literal("on").execute(VerboseCmd(state.clone(), true)))
        .then(CommandNode::literal("off").execute(VerboseCmd(state.clone(), false)));

    let root = Command::new(
        &["perms".into(), "oakperms".into()],
        "Manage OakPerms groups, users, permissions, and tracks.",
    )
    .then(CommandNode::literal("reload").execute(ReloadCmd(state.clone())))
    .then(CommandNode::literal("audit").execute(AuditCmd(state)))
    .then(diff_node)
    .then(verbose_node)
    .then(group_node)
    .then(user_node)
    .then(check_node);

    context.register_command(root, PERM_ADMIN.to_string()).await;
    Ok(())
}

struct ReloadCmd(SharedPerms);
impl CommandHandler for ReloadCmd {
    async fn handle(
        &self,
        sender: CommandSender,
        _: Server,
        _: ConsumedArgs,
    ) -> Result<i32, CommandError> {
        let mut guard = self.0.lock().expect("OakPerms lock poisoned");
        guard.reload_configs().map_err(cmd_err)?;
        sender.send_message(ui::ok("Configuration, groups, and tracks reloaded."));
        Ok(1)
    }
}

struct CheckPerm(SharedPerms);
impl CommandHandler for CheckPerm {
    async fn handle(
        &self,
        sender: CommandSender,
        server: Server,
        args: ConsumedArgs,
    ) -> Result<i32, CommandError> {
        let target = extract_player(&args, &server, "player")?;
        let Arg::Simple(node) = args.get_value("node") else {
            return Err(cmd_err("Usage: /perms check <player> <node>"));
        };
        let uuid = player_uuid(&target);
        let world = target.get_world().get_dimension();
        let gm = gamemode_str(target.get_gamemode());
        let ctx = PermContext {
            world: Some(&world),
            gamemode: Some(gm),
        };
        let decision = {
            let guard = self.0.lock().expect("OakPerms lock poisoned");
            guard.engine.check_detailed(&uuid, &node, &ctx, now_secs())
        };
        sender.send_message(ui::check_line(
            &target.get_name(),
            &node,
            decision.outcome,
            &decision.source,
            decision.matched_node.as_deref(),
        ));
        Ok(1)
    }
}

struct GroupList(SharedPerms);
impl CommandHandler for GroupList {
    async fn handle(
        &self,
        sender: CommandSender,
        _: Server,
        _: ConsumedArgs,
    ) -> Result<i32, CommandError> {
        let guard = self.0.lock().expect("OakPerms lock poisoned");
        let mut list: Vec<_> = guard.engine.groups.groups.iter().collect();
        list.sort_by(|a, b| b.1.weight.cmp(&a.1.weight).then_with(|| a.0.cmp(b.0)));
        sender.send_message(ui::header(&format!("Groups ({})", list.len())));
        for (name, g) in list {
            sender.send_message(ui::group_row(
                name,
                g.layer,
                g.weight,
                g.permissions.len(),
                &g.parents,
            ));
        }
        Ok(1)
    }
}

struct GroupCreate(SharedPerms);
impl CommandHandler for GroupCreate {
    async fn handle(
        &self,
        sender: CommandSender,
        _: Server,
        args: ConsumedArgs,
    ) -> Result<i32, CommandError> {
        let Arg::Simple(name) = args.get_value("name") else {
            return Err(cmd_err("Usage: /perms group create <name>"));
        };
        let mut guard = self.0.lock().expect("OakPerms lock poisoned");
        if guard.engine.groups.groups.contains_key(&name) {
            return Err(cmd_err(format!("Group '{name}' already exists.")));
        }
        guard
            .engine
            .groups
            .groups
            .insert(name.clone(), Group::default());
        guard.groups_dirty = true;
        guard.engine.invalidate_all_caches();
        sender.send_message(ui::ok_kv("Created group ", &name, "."));
        Ok(1)
    }
}

struct GroupDelete(SharedPerms);
impl CommandHandler for GroupDelete {
    async fn handle(
        &self,
        sender: CommandSender,
        _: Server,
        args: ConsumedArgs,
    ) -> Result<i32, CommandError> {
        let Arg::Simple(name) = args.get_value("name") else {
            return Err(cmd_err("Usage: /perms group delete <name>"));
        };
        let mut guard = self.0.lock().expect("OakPerms lock poisoned");
        if name == guard.engine.config.default_group {
            return Err(cmd_err("Cannot delete the configured default_group."));
        }
        if guard.engine.groups.groups.remove(&name).is_none() {
            return Err(cmd_err(format!("Group '{name}' does not exist.")));
        }
        guard.groups_dirty = true;
        guard.engine.invalidate_all_caches();
        sender.send_message(ui::ok_kv("Deleted group ", &name, "."));
        Ok(1)
    }
}

struct GroupInfo(SharedPerms);
impl CommandHandler for GroupInfo {
    async fn handle(
        &self,
        sender: CommandSender,
        _: Server,
        args: ConsumedArgs,
    ) -> Result<i32, CommandError> {
        let Arg::Simple(name) = args.get_value("name") else {
            return Err(cmd_err("Usage: /perms group info <name>"));
        };
        let guard = self.0.lock().expect("OakPerms lock poisoned");
        let group = guard
            .engine
            .groups
            .groups
            .get(&name)
            .ok_or_else(|| cmd_err(format!("Group '{name}' does not exist.")))?;
        sender.send_message(ui::header(&format!("Group · {name}")));
        sender.send_message(ui::group_row(
            &name,
            group.layer,
            group.weight,
            group.permissions.len(),
            &group.parents,
        ));
        if !group.meta.is_empty() {
            for (k, v) in &group.meta {
                sender.send_message(
                    TextComponent::text("")
                        .add_child(ui::text("  ◈ ", ui::INFO))
                        .add_child(ui::text(&format!("meta.{k}"), ui::INFO))
                        .add_child(ui::text(" = ", ui::MUTED))
                        .add_child(ui::bold(v, ui::WHITE)),
                );
            }
        }
        for p in &group.permissions {
            sender.send_message(ui::perm_row(&p.node, p.value));
        }
        Ok(1)
    }
}

struct GroupWeight(SharedPerms);
impl CommandHandler for GroupWeight {
    async fn handle(
        &self,
        sender: CommandSender,
        _: Server,
        args: ConsumedArgs,
    ) -> Result<i32, CommandError> {
        let Arg::Simple(name) = args.get_value("name") else {
            return Err(cmd_err("Usage: /perms group weight <name> <weight>"));
        };
        let weight = match args.get_value("weight") {
            Arg::Num(Ok(Number::Int32(v))) => v,
            Arg::Num(Ok(Number::Int64(v))) => v as i32,
            _ => return Err(cmd_err("Weight must be an integer.")),
        };
        let mut guard = self.0.lock().expect("OakPerms lock poisoned");
        let group = guard
            .engine
            .groups
            .groups
            .get_mut(&name)
            .ok_or_else(|| cmd_err(format!("Group '{name}' does not exist.")))?;
        group.weight = weight;
        guard.groups_dirty = true;
        guard.engine.invalidate_all_caches();
        sender.send_message(ui::ok_kv(
            &format!("Group '{name}' weight set to "),
            &weight.to_string(),
            ".",
        ));
        Ok(1)
    }
}

struct GroupSetPerm(SharedPerms, bool);
impl CommandHandler for GroupSetPerm {
    async fn handle(
        &self,
        sender: CommandSender,
        _: Server,
        args: ConsumedArgs,
    ) -> Result<i32, CommandError> {
        let Arg::Simple(name) = args.get_value("name") else {
            return Err(cmd_err(
                "Usage: /perms group set <name> <node> <true|false>",
            ));
        };
        let Arg::Simple(node) = args.get_value("node") else {
            return Err(cmd_err(
                "Usage: /perms group set <name> <node> <true|false>",
            ));
        };
        let mut guard = self.0.lock().expect("OakPerms lock poisoned");
        let group = guard
            .engine
            .groups
            .groups
            .get_mut(&name)
            .ok_or_else(|| cmd_err(format!("Group '{name}' does not exist.")))?;
        group
            .permissions
            .retain(|p| !p.node.eq_ignore_ascii_case(&node));
        group.permissions.push(PermNode {
            node: node.clone(),
            value: self.1,
            world: None,
            gamemode: None,
            expires_at_secs: None,
        });
        guard.groups_dirty = true;
        guard.engine.invalidate_all_caches();
        sender.send_message(
            ui::prefix()
                .add_child(ui::bold(&name, ui::WHITE))
                .add_child(ui::text(" · set ", ui::CREAM))
                .add_child(ui::text(&node, ui::INFO))
                .add_child(ui::text(" = ", ui::MUTED))
                .add_child(ui::bool_badge(self.1)),
        );
        Ok(1)
    }
}

struct GroupUnsetPerm(SharedPerms);
impl CommandHandler for GroupUnsetPerm {
    async fn handle(
        &self,
        sender: CommandSender,
        _: Server,
        args: ConsumedArgs,
    ) -> Result<i32, CommandError> {
        let Arg::Simple(name) = args.get_value("name") else {
            return Err(cmd_err("Usage: /perms group unset <name> <node>"));
        };
        let Arg::Simple(node) = args.get_value("node") else {
            return Err(cmd_err("Usage: /perms group unset <name> <node>"));
        };
        let mut guard = self.0.lock().expect("OakPerms lock poisoned");
        let group = guard
            .engine
            .groups
            .groups
            .get_mut(&name)
            .ok_or_else(|| cmd_err(format!("Group '{name}' does not exist.")))?;
        group
            .permissions
            .retain(|p| !p.node.eq_ignore_ascii_case(&node));
        guard.groups_dirty = true;
        guard.engine.invalidate_all_caches();
        sender.send_message(
            ui::prefix()
                .add_child(ui::bold(&name, ui::WHITE))
                .add_child(ui::text(" · unset ", ui::CREAM))
                .add_child(ui::text(&node, ui::INFO)),
        );
        Ok(1)
    }
}

struct GroupParent(SharedPerms, bool);
impl CommandHandler for GroupParent {
    async fn handle(
        &self,
        sender: CommandSender,
        _: Server,
        args: ConsumedArgs,
    ) -> Result<i32, CommandError> {
        let Arg::Simple(name) = args.get_value("name") else {
            return Err(cmd_err("Specify group name."));
        };
        let Arg::Simple(parent) = args.get_value("parent") else {
            return Err(cmd_err("Specify parent group."));
        };
        let mut guard = self.0.lock().expect("OakPerms lock poisoned");
        if self.1 && !guard.engine.groups.groups.contains_key(&parent) {
            return Err(cmd_err(format!("Parent group '{parent}' does not exist.")));
        }
        let group = guard
            .engine
            .groups
            .groups
            .get_mut(&name)
            .ok_or_else(|| cmd_err(format!("Group '{name}' does not exist.")))?;
        if self.1 {
            if !group.parents.contains(&parent) {
                group.parents.push(parent.clone());
            }
        } else {
            group.parents.retain(|p| p != &parent);
        }
        guard.groups_dirty = true;
        guard.engine.invalidate_all_caches();
        let lead = if self.1 {
            format!("Group '{name}' now inherits from ")
        } else {
            format!("Group '{name}' no longer inherits from ")
        };
        sender.send_message(ui::ok_kv(&lead, &parent, "."));
        Ok(1)
    }
}

struct GroupMetaSet(SharedPerms);
impl CommandHandler for GroupMetaSet {
    async fn handle(
        &self,
        sender: CommandSender,
        _: Server,
        args: ConsumedArgs,
    ) -> Result<i32, CommandError> {
        let Arg::Simple(name) = args.get_value("name") else {
            return Err(cmd_err("Specify group name."));
        };
        let Arg::Simple(key) = args.get_value("key") else {
            return Err(cmd_err("Specify meta key."));
        };
        let Arg::Simple(value) = args.get_value("value") else {
            return Err(cmd_err("Specify meta value."));
        };
        let mut guard = self.0.lock().expect("OakPerms lock poisoned");
        let group = guard
            .engine
            .groups
            .groups
            .get_mut(&name)
            .ok_or_else(|| cmd_err(format!("Group '{name}' does not exist.")))?;
        group.meta.insert(key.clone(), value.clone());
        guard.groups_dirty = true;
        sender.send_message(
            ui::prefix()
                .add_child(ui::bold(&name, ui::WHITE))
                .add_child(ui::text(&format!(" · meta.{key} = "), ui::CREAM))
                .add_child(ui::bold(&value, ui::OAK_GOLD)),
        );
        Ok(1)
    }
}

struct UserInfo(SharedPerms);
impl CommandHandler for UserInfo {
    async fn handle(
        &self,
        sender: CommandSender,
        server: Server,
        args: ConsumedArgs,
    ) -> Result<i32, CommandError> {
        let target = extract_player(&args, &server, "player")?;
        let uuid = player_uuid(&target);
        let world = target.get_world().get_dimension();
        let gm = gamemode_str(target.get_gamemode());
        let ctx = PermContext {
            world: Some(&world),
            gamemode: Some(gm),
        };
        let summary = {
            let guard = self.0.lock().expect("OakPerms lock poisoned");
            guard.engine.user_summary(&uuid, &ctx, now_secs())
        };
        sender.send_message(ui::header(&format!("User · {}", target.get_name())));
        sender.send_message(
            TextComponent::text("")
                .add_child(ui::text("  • Primary: ", ui::MUTED))
                .add_child(ui::bold(&summary.primary_group, ui::OAK_GOLD))
                .add_child(ui::text(
                    &format!(" (weight={})", summary.weight),
                    ui::MUTED,
                ))
                .add_child(ui::text("  Groups: ", ui::MUTED))
                .add_child(ui::text(&summary.groups.join(", "), ui::CREAM)),
        );
        sender.send_message(
            TextComponent::text("")
                .add_child(ui::text("  • Badge: ", ui::MUTED))
                .add_child(ui::bold(summary.badge.as_deref().unwrap_or("-"), ui::WHITE))
                .add_child(ui::text("  Color: ", ui::MUTED))
                .add_child(ui::text(summary.color.as_deref().unwrap_or("-"), ui::INFO)),
        );
        Ok(1)
    }
}

struct UserSetPerm(SharedPerms, bool, bool);
impl CommandHandler for UserSetPerm {
    async fn handle(
        &self,
        sender: CommandSender,
        server: Server,
        args: ConsumedArgs,
    ) -> Result<i32, CommandError> {
        let target = extract_player(&args, &server, "player")?;
        let Arg::Simple(node) = args.get_value("node") else {
            return Err(cmd_err("Specify permission node."));
        };
        let expires = if self.2 {
            let Arg::Simple(dur) = args.get_value("duration") else {
                return Err(cmd_err("Invalid duration (e.g. 30m, 2h, 7d)."));
            };
            let secs = parse_duration_secs(&dur)
                .ok_or_else(|| cmd_err("Invalid duration (e.g. 30m, 2h, 7d)."))?;
            Some(now_secs().saturating_add(secs))
        } else {
            None
        };
        let uuid = player_uuid(&target);
        let mut guard = self.0.lock().expect("OakPerms lock poisoned");
        guard
            .engine
            .set_user_permission(&uuid, node.clone(), self.1, None, None, expires);
        guard.users_dirty = true;
        sender.send_message(
            ui::prefix()
                .add_child(ui::bold(&target.get_name(), ui::WHITE))
                .add_child(ui::text(" · set ", ui::CREAM))
                .add_child(ui::text(&node, ui::INFO))
                .add_child(ui::text(" = ", ui::MUTED))
                .add_child(ui::bool_badge(self.1)),
        );
        Ok(1)
    }
}

struct UserUnsetPerm(SharedPerms);
impl CommandHandler for UserUnsetPerm {
    async fn handle(
        &self,
        sender: CommandSender,
        server: Server,
        args: ConsumedArgs,
    ) -> Result<i32, CommandError> {
        let target = extract_player(&args, &server, "player")?;
        let Arg::Simple(node) = args.get_value("node") else {
            return Err(cmd_err("Specify permission node."));
        };
        let uuid = player_uuid(&target);
        let mut guard = self.0.lock().expect("OakPerms lock poisoned");
        guard.engine.unset_user_permission(&uuid, &node);
        guard.users_dirty = true;
        sender.send_message(
            ui::prefix()
                .add_child(ui::bold(&target.get_name(), ui::WHITE))
                .add_child(ui::text(" · unset ", ui::CREAM))
                .add_child(ui::text(&node, ui::INFO)),
        );
        Ok(1)
    }
}

struct UserGroupAdd(SharedPerms, bool);
impl CommandHandler for UserGroupAdd {
    async fn handle(
        &self,
        sender: CommandSender,
        server: Server,
        args: ConsumedArgs,
    ) -> Result<i32, CommandError> {
        let target = extract_player(&args, &server, "player")?;
        let Arg::Simple(group) = args.get_value("group") else {
            return Err(cmd_err("Specify group name."));
        };
        let expires = if self.1 {
            let Arg::Simple(dur) = args.get_value("duration") else {
                return Err(cmd_err("Invalid duration (e.g. 30m, 2h, 7d)."));
            };
            let secs = parse_duration_secs(&dur)
                .ok_or_else(|| cmd_err("Invalid duration (e.g. 30m, 2h, 7d)."))?;
            Some(now_secs().saturating_add(secs))
        } else {
            None
        };
        let uuid = player_uuid(&target);
        let mut guard = self.0.lock().expect("OakPerms lock poisoned");
        guard
            .engine
            .add_user_group(&uuid, &group, None, None, expires)
            .map_err(cmd_err)?;
        guard.users_dirty = true;
        sender.send_message(ui::ok_kv(
            &format!("Added {} to group ", target.get_name()),
            &group,
            ".",
        ));
        Ok(1)
    }
}

struct UserGroupRemove(SharedPerms);
impl CommandHandler for UserGroupRemove {
    async fn handle(
        &self,
        sender: CommandSender,
        server: Server,
        args: ConsumedArgs,
    ) -> Result<i32, CommandError> {
        let target = extract_player(&args, &server, "player")?;
        let Arg::Simple(group) = args.get_value("group") else {
            return Err(cmd_err("Specify group name."));
        };
        let uuid = player_uuid(&target);
        let mut guard = self.0.lock().expect("OakPerms lock poisoned");
        guard.engine.remove_user_group(&uuid, &group);
        guard.users_dirty = true;
        sender.send_message(ui::ok_kv(
            &format!("Removed {} from group ", target.get_name()),
            &group,
            ".",
        ));
        Ok(1)
    }
}

struct UserMetaSet(SharedPerms);
impl CommandHandler for UserMetaSet {
    async fn handle(
        &self,
        sender: CommandSender,
        server: Server,
        args: ConsumedArgs,
    ) -> Result<i32, CommandError> {
        let target = extract_player(&args, &server, "player")?;
        let Arg::Simple(key) = args.get_value("key") else {
            return Err(cmd_err("Specify meta key."));
        };
        let Arg::Simple(value) = args.get_value("value") else {
            return Err(cmd_err("Specify meta value."));
        };
        let uuid = player_uuid(&target);
        let mut guard = self.0.lock().expect("OakPerms lock poisoned");
        guard
            .engine
            .users
            .users
            .entry(uuid)
            .or_default()
            .meta
            .insert(key.clone(), value.clone());
        guard.users_dirty = true;
        sender.send_message(
            ui::prefix()
                .add_child(ui::bold(&target.get_name(), ui::WHITE))
                .add_child(ui::text(&format!(" · meta.{key} = "), ui::CREAM))
                .add_child(ui::bold(&value, ui::OAK_GOLD)),
        );
        Ok(1)
    }
}

struct UserTrack(SharedPerms, bool);
impl CommandHandler for UserTrack {
    async fn handle(
        &self,
        sender: CommandSender,
        server: Server,
        args: ConsumedArgs,
    ) -> Result<i32, CommandError> {
        let target = extract_player(&args, &server, "player")?;
        let Arg::Simple(track) = args.get_value("track") else {
            return Err(cmd_err("Specify track name."));
        };
        let uuid = player_uuid(&target);
        let mut guard = self.0.lock().expect("OakPerms lock poisoned");
        let next = if self.1 {
            guard.engine.promote(&uuid, &track).map_err(cmd_err)?
        } else {
            guard.engine.demote(&uuid, &track).map_err(cmd_err)?
        };
        guard.users_dirty = true;
        sender.send_message(ui::ok_kv(
            &format!(
                "{} {} on track '{track}' → ",
                if self.1 { "Promoted" } else { "Demoted" },
                target.get_name()
            ),
            &next,
            ".",
        ));
        Ok(1)
    }
}

struct GroupSetLayer(SharedPerms, GroupLayer);
impl CommandHandler for GroupSetLayer {
    async fn handle(
        &self,
        sender: CommandSender,
        _: Server,
        args: ConsumedArgs,
    ) -> Result<i32, CommandError> {
        let Arg::Simple(name) = args.get_value("name") else {
            return Err(cmd_err(
                "Usage: /perms group layer <name> <progression|utility|staff>",
            ));
        };
        let mut guard = self.0.lock().expect("OakPerms lock poisoned");
        let group = guard
            .engine
            .groups
            .groups
            .get_mut(&name)
            .ok_or_else(|| cmd_err(format!("Group '{name}' does not exist.")))?;
        group.layer = self.1;
        guard.groups_dirty = true;
        sender.send_message(
            ui::prefix()
                .add_child(ui::bold(&name, ui::WHITE))
                .add_child(ui::text(" · layer = ", ui::CREAM))
                .add_child(ui::layer_badge(self.1)),
        );
        Ok(1)
    }
}

struct DiffGroupsCmd(SharedPerms);
impl CommandHandler for DiffGroupsCmd {
    async fn handle(
        &self,
        sender: CommandSender,
        _: Server,
        args: ConsumedArgs,
    ) -> Result<i32, CommandError> {
        let Arg::Simple(a) = args.get_value("group_a") else {
            return Err(cmd_err("Usage: /perms diff <groupA> <groupB>"));
        };
        let Arg::Simple(b) = args.get_value("group_b") else {
            return Err(cmd_err("Usage: /perms diff <groupA> <groupB>"));
        };
        let diff = {
            let guard = self.0.lock().expect("OakPerms lock poisoned");
            guard.engine.diff_groups(&a, &b).map_err(cmd_err)?
        };
        sender.send_message(ui::header(&format!(
            "Diff {} → {}",
            diff.group_a, diff.group_b
        )));
        if diff.added_perms.is_empty()
            && diff.removed_perms.is_empty()
            && diff.changed_perms.is_empty()
            && diff.meta_diffs.is_empty()
        {
            sender.send_message(ui::text("  (no effective differences)", ui::MUTED));
            return Ok(1);
        }
        for (node, val) in &diff.added_perms {
            sender.send_message(ui::diff_added(node, *val));
        }
        for (node, val) in &diff.removed_perms {
            sender.send_message(ui::diff_removed(node, *val));
        }
        for (node, va, vb) in &diff.changed_perms {
            sender.send_message(ui::diff_changed(node, *va, *vb));
        }
        for (k, va, vb) in &diff.meta_diffs {
            sender.send_message(ui::diff_meta(k, va.as_deref(), vb.as_deref()));
        }
        Ok(1)
    }
}

struct AuditCmd(SharedPerms);
impl CommandHandler for AuditCmd {
    async fn handle(
        &self,
        sender: CommandSender,
        _: Server,
        _: ConsumedArgs,
    ) -> Result<i32, CommandError> {
        let report = {
            let guard = self.0.lock().expect("OakPerms lock poisoned");
            guard.engine.audit(&guard.observed_nodes)
        };
        if report.findings.is_empty() {
            sender.send_message(
                ui::prefix()
                    .add_child(ui::bold("✔ ", ui::SUCCESS))
                    .add_child(ui::text("Audit clean — 0 issues found.", ui::SUCCESS)),
            );
            return Ok(1);
        }
        sender.send_message(ui::header(&format!(
            "Audit ({} finding(s))",
            report.findings.len()
        )));
        for f in &report.findings {
            sender.send_message(ui::audit_line(&f.severity, f.code, &f.message));
        }
        Ok(1)
    }
}

struct VerboseCmd(SharedPerms, bool);
impl CommandHandler for VerboseCmd {
    async fn handle(
        &self,
        sender: CommandSender,
        _: Server,
        _: ConsumedArgs,
    ) -> Result<i32, CommandError> {
        let mut guard = self.0.lock().expect("OakPerms lock poisoned");
        if let Some(player) = sender.as_player() {
            let uuid = player_uuid(&player);
            if self.1 {
                guard.verbose_subscribers.insert(uuid);
            } else {
                guard.verbose_subscribers.remove(&uuid);
            }
        } else {
            guard.verbose_console = self.1;
        }
        sender.send_message(
            ui::prefix()
                .add_child(ui::text("Verbose check logging ", ui::CREAM))
                .add_child(if self.1 {
                    ui::bold("ENABLED", ui::SUCCESS)
                } else {
                    ui::bold("DISABLED", ui::MUTED)
                }),
        );
        Ok(1)
    }
}
