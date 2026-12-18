use oakperms_core::{
    AuditSeverity, Group, GroupLayer, PermContext, PermNode, ResolutionOutcome, parse_duration_secs,
};
use pumpkin_plugin_api::{
    Context, Result, Server,
    command::{
        Arg, ArgumentType, Command, CommandError, CommandNode, CommandSender, ConsumedArgs,
        StringType,
    },
    command_wit::Number,
    commands::CommandHandler,
    player::Player,
    text::TextComponent,
};

use crate::{
    PERM_ADMIN,
    state::{SharedPerms, gamemode_str, now_secs, player_uuid},
};

fn cmd_err(msg: impl Into<String>) -> CommandError {
    CommandError::CommandFailed(TextComponent::text(&msg.into()))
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

pub fn register(context: &Context, state: SharedPerms) -> Result<()> {
    let group_node = CommandNode::literal("group")
        .then(CommandNode::literal("list").execute(GroupList(state.clone())))
        .then(
            CommandNode::literal("create").then(
                CommandNode::argument("name", &ArgumentType::String(StringType::SingleWord))
                    .execute(GroupCreate(state.clone())),
            ),
        )
        .then(
            CommandNode::literal("delete").then(
                CommandNode::argument("name", &ArgumentType::String(StringType::SingleWord))
                    .execute(GroupDelete(state.clone())),
            ),
        )
        .then(
            CommandNode::literal("info").then(
                CommandNode::argument("name", &ArgumentType::String(StringType::SingleWord))
                    .execute(GroupInfo(state.clone())),
            ),
        )
        .then(
            CommandNode::literal("weight").then(
                CommandNode::argument("name", &ArgumentType::String(StringType::SingleWord)).then(
                    CommandNode::argument("weight", &ArgumentType::Integer((Some(-10000), Some(10000))))
                        .execute(GroupWeight(state.clone())),
                ),
            ),
        )
        .then(
            CommandNode::literal("layer").then(
                CommandNode::argument("name", &ArgumentType::String(StringType::SingleWord))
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
                CommandNode::argument("name", &ArgumentType::String(StringType::SingleWord)).then(
                    CommandNode::argument("node", &ArgumentType::String(StringType::SingleWord))
                        .then(CommandNode::literal("true").execute(GroupSetPerm(state.clone(), true)))
                        .then(CommandNode::literal("false").execute(GroupSetPerm(state.clone(), false))),
                ),
            ),
        )
        .then(
            CommandNode::literal("unset").then(
                CommandNode::argument("name", &ArgumentType::String(StringType::SingleWord)).then(
                    CommandNode::argument("node", &ArgumentType::String(StringType::SingleWord))
                        .execute(GroupUnsetPerm(state.clone())),
                ),
            ),
        )
        .then(
            CommandNode::literal("parent")
                .then(
                    CommandNode::literal("add").then(
                        CommandNode::argument("name", &ArgumentType::String(StringType::SingleWord))
                            .then(
                                CommandNode::argument(
                                    "parent",
                                    &ArgumentType::String(StringType::SingleWord),
                                )
                                .execute(GroupParent(state.clone(), true)),
                            ),
                    ),
                )
                .then(
                    CommandNode::literal("remove").then(
                        CommandNode::argument("name", &ArgumentType::String(StringType::SingleWord))
                            .then(
                                CommandNode::argument(
                                    "parent",
                                    &ArgumentType::String(StringType::SingleWord),
                                )
                                .execute(GroupParent(state.clone(), false)),
                            ),
                    ),
                ),
        )
        .then(
            CommandNode::literal("meta").then(
                CommandNode::literal("set").then(
                    CommandNode::argument("name", &ArgumentType::String(StringType::SingleWord))
                        .then(
                            CommandNode::argument(
                                "key",
                                &ArgumentType::String(StringType::SingleWord),
                            )
                            .then(
                                CommandNode::argument(
                                    "value",
                                    &ArgumentType::String(StringType::SingleWord),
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
                    CommandNode::argument("node", &ArgumentType::String(StringType::SingleWord))
                        .then(
                            CommandNode::literal("true")
                                .execute(UserSetPerm(state.clone(), true, false))
                                .then(
                                    CommandNode::argument(
                                        "duration",
                                        &ArgumentType::String(StringType::SingleWord),
                                    )
                                    .execute(UserSetPerm(state.clone(), true, true)),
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
                                    .execute(UserSetPerm(state.clone(), false, true)),
                                ),
                        ),
                ),
            )
            .then(
                CommandNode::literal("unset").then(
                    CommandNode::argument("node", &ArgumentType::String(StringType::SingleWord))
                        .execute(UserUnsetPerm(state.clone())),
                ),
            )
            .then(
                CommandNode::literal("parent")
                    .then(
                        CommandNode::literal("add").then(
                            CommandNode::argument(
                                "group",
                                &ArgumentType::String(StringType::SingleWord),
                            )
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
                            CommandNode::argument(
                                "group",
                                &ArgumentType::String(StringType::SingleWord),
                            )
                            .execute(UserGroupRemove(state.clone())),
                        ),
                    ),
            )
            .then(
                CommandNode::literal("meta").then(
                    CommandNode::literal("set").then(
                        CommandNode::argument("key", &ArgumentType::String(StringType::SingleWord))
                            .then(
                                CommandNode::argument(
                                    "value",
                                    &ArgumentType::String(StringType::SingleWord),
                                )
                                .execute(UserMetaSet(state.clone())),
                            ),
                    ),
                ),
            )
            .then(
                CommandNode::literal("promote").then(
                    CommandNode::argument("track", &ArgumentType::String(StringType::SingleWord))
                        .execute(UserTrack(state.clone(), true)),
                ),
            )
            .then(
                CommandNode::literal("demote").then(
                    CommandNode::argument("track", &ArgumentType::String(StringType::SingleWord))
                        .execute(UserTrack(state.clone(), false)),
                ),
            ),
    );

    let check_node = CommandNode::literal("check").then(
        CommandNode::argument("player", &ArgumentType::Players).then(
            CommandNode::argument("node", &ArgumentType::String(StringType::SingleWord))
                .execute(CheckPerm(state.clone())),
        ),
    );

    let diff_node = CommandNode::literal("diff").then(
        CommandNode::argument("group_a", &ArgumentType::String(StringType::SingleWord)).then(
            CommandNode::argument("group_b", &ArgumentType::String(StringType::SingleWord))
                .execute(DiffGroupsCmd(state.clone())),
        ),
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

    context.register_command(root, PERM_ADMIN);
    Ok(())
}

struct ReloadCmd(SharedPerms);
impl CommandHandler for ReloadCmd {
    fn handle(&self, sender: CommandSender, _: Server, _: ConsumedArgs) -> Result<i32, CommandError> {
        let mut guard = self.0.lock().expect("OakPerms lock poisoned");
        guard.reload_configs().map_err(cmd_err)?;
        sender.send_message(TextComponent::text("OakPerms configuration reloaded."));
        Ok(1)
    }
}

struct CheckPerm(SharedPerms);
impl CommandHandler for CheckPerm {
    fn handle(&self, sender: CommandSender, server: Server, args: ConsumedArgs) -> Result<i32, CommandError> {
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
        let verdict = match decision.outcome {
            ResolutionOutcome::Allow => "ALLOW",
            ResolutionOutcome::Deny => "DENY",
            ResolutionOutcome::Unset => "UNSET (falls back to Pumpkin default)",
        };
        let rule = decision.matched_node.as_deref().unwrap_or("-");
        sender.send_message(TextComponent::text(&format!(
            "Check {} -> {} = {} (source: {}, rule: {})",
            target.get_name(),
            node,
            verdict,
            decision.source,
            rule
        )));
        Ok(1)
    }
}

struct GroupList(SharedPerms);
impl CommandHandler for GroupList {
    fn handle(&self, sender: CommandSender, _: Server, _: ConsumedArgs) -> Result<i32, CommandError> {
        let guard = self.0.lock().expect("OakPerms lock poisoned");
        let mut list: Vec<_> = guard.engine.groups.groups.iter().collect();
        list.sort_by(|a, b| b.1.weight.cmp(&a.1.weight).then_with(|| a.0.cmp(b.0)));
        sender.send_message(TextComponent::text(&format!(
            "OakPerms Groups ({}):",
            list.len()
        )));
        for (name, g) in list {
            sender.send_message(TextComponent::text(&format!(
                "  {} (layer={}, weight={}, perms={}, parents={})",
                name,
                g.layer.as_str(),
                g.weight,
                g.permissions.len(),
                g.parents.join(",")
            )));
        }
        Ok(1)
    }
}

struct GroupCreate(SharedPerms);
impl CommandHandler for GroupCreate {
    fn handle(&self, sender: CommandSender, _: Server, args: ConsumedArgs) -> Result<i32, CommandError> {
        let Arg::Simple(name) = args.get_value("name") else {
            return Err(cmd_err("Usage: /perms group create <name>"));
        };
        let mut guard = self.0.lock().expect("OakPerms lock poisoned");
        if guard.engine.groups.groups.contains_key(&name) {
            return Err(cmd_err(format!("Group '{name}' already exists.")));
        }
        guard.engine.groups.groups.insert(name.clone(), Group::default());
        guard.groups_dirty = true;
        guard.engine.invalidate_all_caches();
        sender.send_message(TextComponent::text(&format!("Created group '{name}'.")));
        Ok(1)
    }
}

struct GroupDelete(SharedPerms);
impl CommandHandler for GroupDelete {
    fn handle(&self, sender: CommandSender, _: Server, args: ConsumedArgs) -> Result<i32, CommandError> {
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
        sender.send_message(TextComponent::text(&format!("Deleted group '{name}'.")));
        Ok(1)
    }
}

struct GroupInfo(SharedPerms);
impl CommandHandler for GroupInfo {
    fn handle(&self, sender: CommandSender, _: Server, args: ConsumedArgs) -> Result<i32, CommandError> {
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
        sender.send_message(TextComponent::text(&format!(
            "Group '{}' | layer={} | weight={} | parents=[{}] | meta={:?}",
            name,
            group.layer.as_str(),
            group.weight,
            group.parents.join(", "),
            group.meta
        )));
        for p in &group.permissions {
            sender.send_message(TextComponent::text(&format!("  {} = {}", p.node, p.value)));
        }
        Ok(1)
    }
}

struct GroupWeight(SharedPerms);
impl CommandHandler for GroupWeight {
    fn handle(&self, sender: CommandSender, _: Server, args: ConsumedArgs) -> Result<i32, CommandError> {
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
        sender.send_message(TextComponent::text(&format!(
            "Set weight of group '{name}' to {weight}."
        )));
        Ok(1)
    }
}

struct GroupSetPerm(SharedPerms, bool);
impl CommandHandler for GroupSetPerm {
    fn handle(&self, sender: CommandSender, _: Server, args: ConsumedArgs) -> Result<i32, CommandError> {
        let Arg::Simple(name) = args.get_value("name") else {
            return Err(cmd_err("Usage: /perms group set <name> <node> <true|false>"));
        };
        let Arg::Simple(node) = args.get_value("node") else {
            return Err(cmd_err("Usage: /perms group set <name> <node> <true|false>"));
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
        sender.send_message(TextComponent::text(&format!(
            "Group '{name}': set '{node}' = {}.",
            self.1
        )));
        Ok(1)
    }
}

struct GroupUnsetPerm(SharedPerms);
impl CommandHandler for GroupUnsetPerm {
    fn handle(&self, sender: CommandSender, _: Server, args: ConsumedArgs) -> Result<i32, CommandError> {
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
        sender.send_message(TextComponent::text(&format!(
            "Group '{name}': unset '{node}'."
        )));
        Ok(1)
    }
}

struct GroupParent(SharedPerms, bool);
impl CommandHandler for GroupParent {
    fn handle(&self, sender: CommandSender, _: Server, args: ConsumedArgs) -> Result<i32, CommandError> {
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
        sender.send_message(TextComponent::text(&format!(
            "Updated parent '{parent}' for group '{name}'."
        )));
        Ok(1)
    }
}

struct GroupMetaSet(SharedPerms);
impl CommandHandler for GroupMetaSet {
    fn handle(&self, sender: CommandSender, _: Server, args: ConsumedArgs) -> Result<i32, CommandError> {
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
        sender.send_message(TextComponent::text(&format!(
            "Group '{name}': set meta '{key}' = '{value}'."
        )));
        Ok(1)
    }
}

struct UserInfo(SharedPerms);
impl CommandHandler for UserInfo {
    fn handle(&self, sender: CommandSender, server: Server, args: ConsumedArgs) -> Result<i32, CommandError> {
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
        sender.send_message(TextComponent::text(&format!(
            "User {} | primary={} (weight={}) | groups=[{}] | badge={:?} | color={:?}",
            target.get_name(),
            summary.primary_group,
            summary.weight,
            summary.groups.join(", "),
            summary.badge,
            summary.color
        )));
        Ok(1)
    }
}

struct UserSetPerm(SharedPerms, bool, bool);
impl CommandHandler for UserSetPerm {
    fn handle(&self, sender: CommandSender, server: Server, args: ConsumedArgs) -> Result<i32, CommandError> {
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
        sender.send_message(TextComponent::text(&format!(
            "User {}: set '{}' = {}.",
            target.get_name(),
            node,
            self.1
        )));
        Ok(1)
    }
}

struct UserUnsetPerm(SharedPerms);
impl CommandHandler for UserUnsetPerm {
    fn handle(&self, sender: CommandSender, server: Server, args: ConsumedArgs) -> Result<i32, CommandError> {
        let target = extract_player(&args, &server, "player")?;
        let Arg::Simple(node) = args.get_value("node") else {
            return Err(cmd_err("Specify permission node."));
        };
        let uuid = player_uuid(&target);
        let mut guard = self.0.lock().expect("OakPerms lock poisoned");
        guard.engine.unset_user_permission(&uuid, &node);
        guard.users_dirty = true;
        sender.send_message(TextComponent::text(&format!(
            "User {}: unset '{}'.",
            target.get_name(),
            node
        )));
        Ok(1)
    }
}

struct UserGroupAdd(SharedPerms, bool);
impl CommandHandler for UserGroupAdd {
    fn handle(&self, sender: CommandSender, server: Server, args: ConsumedArgs) -> Result<i32, CommandError> {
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
        sender.send_message(TextComponent::text(&format!(
            "Added {} to group '{}'.",
            target.get_name(),
            group
        )));
        Ok(1)
    }
}

struct UserGroupRemove(SharedPerms);
impl CommandHandler for UserGroupRemove {
    fn handle(&self, sender: CommandSender, server: Server, args: ConsumedArgs) -> Result<i32, CommandError> {
        let target = extract_player(&args, &server, "player")?;
        let Arg::Simple(group) = args.get_value("group") else {
            return Err(cmd_err("Specify group name."));
        };
        let uuid = player_uuid(&target);
        let mut guard = self.0.lock().expect("OakPerms lock poisoned");
        guard.engine.remove_user_group(&uuid, &group);
        guard.users_dirty = true;
        sender.send_message(TextComponent::text(&format!(
            "Removed {} from group '{}'.",
            target.get_name(),
            group
        )));
        Ok(1)
    }
}

struct UserMetaSet(SharedPerms);
impl CommandHandler for UserMetaSet {
    fn handle(&self, sender: CommandSender, server: Server, args: ConsumedArgs) -> Result<i32, CommandError> {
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
        sender.send_message(TextComponent::text(&format!(
            "User {}: set meta '{}' = '{}'.",
            target.get_name(),
            key,
            value
        )));
        Ok(1)
    }
}

struct UserTrack(SharedPerms, bool);
impl CommandHandler for UserTrack {
    fn handle(&self, sender: CommandSender, server: Server, args: ConsumedArgs) -> Result<i32, CommandError> {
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
        sender.send_message(TextComponent::text(&format!(
            "{} {} on track '{}' -> '{}'.",
            if self.1 { "Promoted" } else { "Demoted" },
            target.get_name(),
            track,
            next
        )));
        Ok(1)
    }
}

struct GroupSetLayer(SharedPerms, GroupLayer);
impl CommandHandler for GroupSetLayer {
    fn handle(&self, sender: CommandSender, _: Server, args: ConsumedArgs) -> Result<i32, CommandError> {
        let Arg::Simple(name) = args.get_value("name") else {
            return Err(cmd_err("Usage: /perms group layer <name> <progression|utility|staff>"));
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
        sender.send_message(TextComponent::text(&format!(
            "Group '{name}': set layer = {}.",
            self.1.as_str()
        )));
        Ok(1)
    }
}

struct DiffGroupsCmd(SharedPerms);
impl CommandHandler for DiffGroupsCmd {
    fn handle(&self, sender: CommandSender, _: Server, args: ConsumedArgs) -> Result<i32, CommandError> {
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
        sender.send_message(TextComponent::text(&format!(
            "Diff {} -> {}:",
            diff.group_a, diff.group_b
        )));
        if diff.added_perms.is_empty()
            && diff.removed_perms.is_empty()
            && diff.changed_perms.is_empty()
            && diff.meta_diffs.is_empty()
        {
            sender.send_message(TextComponent::text("  (no effective differences)"));
            return Ok(1);
        }
        for (node, val) in &diff.added_perms {
            sender.send_message(TextComponent::text(&format!("  + {node} = {val}")));
        }
        for (node, val) in &diff.removed_perms {
            sender.send_message(TextComponent::text(&format!("  - {node} = {val}")));
        }
        for (node, va, vb) in &diff.changed_perms {
            sender.send_message(TextComponent::text(&format!("  ~ {node}: {va} -> {vb}")));
        }
        for (k, va, vb) in &diff.meta_diffs {
            sender.send_message(TextComponent::text(&format!(
                "  meta.{k}: {} -> {}",
                va.as_deref().unwrap_or("<none>"),
                vb.as_deref().unwrap_or("<none>")
            )));
        }
        Ok(1)
    }
}

struct AuditCmd(SharedPerms);
impl CommandHandler for AuditCmd {
    fn handle(&self, sender: CommandSender, _: Server, _: ConsumedArgs) -> Result<i32, CommandError> {
        let report = {
            let guard = self.0.lock().expect("OakPerms lock poisoned");
            guard.engine.audit(&guard.observed_nodes)
        };
        if report.findings.is_empty() {
            sender.send_message(TextComponent::text(
                "OakPerms Audit: 0 issues found. Group hierarchy is clean.",
            ));
            return Ok(1);
        }
        sender.send_message(TextComponent::text(&format!(
            "OakPerms Audit ({} finding(s)):",
            report.findings.len()
        )));
        for f in &report.findings {
            let tag = match f.severity {
                AuditSeverity::Warning => "WARN",
                AuditSeverity::Info => "INFO",
            };
            sender.send_message(TextComponent::text(&format!(
                "  [{tag}:{}] {}",
                f.code, f.message
            )));
        }
        Ok(1)
    }
}

struct VerboseCmd(SharedPerms, bool);
impl CommandHandler for VerboseCmd {
    fn handle(&self, sender: CommandSender, _: Server, _: ConsumedArgs) -> Result<i32, CommandError> {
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
        sender.send_message(TextComponent::text(if self.1 {
            "OakPerms verbose check logging enabled."
        } else {
            "OakPerms verbose check logging disabled."
        }));
        Ok(1)
    }
}
