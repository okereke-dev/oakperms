# OakPerms Architecture

OakPerms is split into two crates to keep permission logic deterministic, fast to test, and isolated from WebAssembly host bindings:

```text
crates/oakperms-core  (host-testable pure Rust)
  ├── model.rs        Groups, layers, tracks, contexts, durations, TOML/JSON schema
  ├── resolver.rs     Precedence engine, cycle-safe graph walk, cache, diff, audit
  └── ipc.rs          Versioned IPC v1 request/response envelope

crates/oakperms       (wasm32-wasip2 Pumpkin plugin)
  ├── lib.rs          Plugin lifecycle, PlayerPermissionCheckEvent, IPC listener
  ├── state.rs        Atomic file persistence (config.toml, groups.toml, tracks.toml, users.json)
  ├── commands.rs     Brigadier command tree + dynamic Tab-completion providers
  └── ui.rs           Chat formatting and RGB palette helpers
```

## Resolution Precedence

When Pumpkin fires `PlayerPermissionCheckEvent`, `PermissionEngine::check` evaluates rules in deterministic order:

1. **Context & expiry filtering:** Nodes or group assignments whose `expires_at_secs` has passed, or whose `world` / `gamemode` does not match the current `PermContext`, are ignored.
2. **Specificity score:**
   - Exact match (`plugin:command.foo`): highest specificity (`1000 + len`)
   - Dot-prefix wildcard (`plugin:command.*`): medium specificity (`500 + prefix_len`)
   - Namespace wildcard (`plugin:*`): lower specificity (`200 + prefix_len`)
   - Global wildcard (`*`): lowest specificity (`1`)
3. **Source priority:** Direct user nodes beat group nodes. Among groups, higher `weight` wins; ties break deterministically by group name.
4. **Cycle-safe inheritance:** Parent traversal uses a visited set so cyclic graphs never loop indefinitely (and are flagged by `/perms audit`).
5. **Default fallback:** Every player implicitly inherits `config.default_group` (default: `"default"`). If no rule matches, OakPerms returns `UNSET` and leaves Pumpkin's default permission behavior intact.

## Layered Group Design

Groups carry an explicit `layer` (`progression`, `utility`, or `staff`) instead of mixing everything into a flat list:

- **`progression`:** Linear gameplay or RPG rank ladders (for example, 100 playtime tiers with strict single-parent inheritance and weights `0..99`).
- **`utility`:** Orthogonal roles such as supporters, cosmetics, or Discord sync markers (`weight = 0` or low weight) that never clobber a player's progression ladder.
- **`staff`:** Moderation and administration hierarchy (`weight` above progression, e.g. `800..1000`) so staff badges and permissions take precedence cleanly.

`/perms audit` uses these layers to flag governance mistakes—such as granting `*` outside `staff` or duplicating a permission already inherited from a parent group.

## Caching & Persistence

- **In-memory lookup cache:** Results are cached per `(player_uuid, world, gamemode, node)` and invalidated automatically whenever groups, users, or reloads mutate state.
- **Safe reloads:** `/perms reload` parses and validates `config.toml`, `groups.toml`, and `tracks.toml` before swapping live state; a syntax error leaves the active server permissions untouched.
- **Atomic writes:** Mutations mark `groups_dirty` / `users_dirty` and write via `<file>.tmp` + `fs::rename` so crashes never produce half-written TOML/JSON files.

## Open IPC v1

Other Pumpkin Wasm plugins can query OakPerms via `pumpkin_plugin_api::ipc::send_ipc_message("oakperms", json_bytes)` using the versioned envelope:

```json
{ "version": 1, "payload": { "op": "get_user_summary", "player_uuid": "<32-hex>", "world": "minecraft:overworld" } }
```

Read operations (`ping`, `get_user_summary`, `get_meta`, `has_permission`) are open to all plugins. Write operations (`add_group`, `remove_group`, `promote`, `demote`) are gated by `ipc_write_allowlist` in `config.toml`.
