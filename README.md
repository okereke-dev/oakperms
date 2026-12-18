# OakPerms (Rust · Pumpkin 26.3+)

A fast, zero-patch WebAssembly (`wasm32-wasip2`) permissions plugin for **Pumpkin** servers.

OakPerms hooks directly into Pumpkin's native `PlayerPermissionCheckEvent` with a per-player in-memory cache, human-editable TOML groups, inheritance, wildcards, explicit negations, temporary expirations, world contexts, promotion tracks, metadata, and an open **IPC v1** contract for other Wasm plugins.

## Features

- **No server patches required:** works out-of-the-box on stock Pumpkin `0.2.2+26.3`.
- **Layered Groups & Inheritance:** explicit `layer` (`progression`, `utility`, `staff`), weighted groups, cycle-safe parent inheritance, and implicit `default` group.
- **Wildcards & Negation:** exact match (`plugin:command.foo`), prefix wildcard (`plugin:command.*`), namespace wildcard (`plugin:*`), global wildcard (`*`), and explicit `false` denials.
- **Temporary Permissions & Dual Contexts:** duration syntax (`30s`, `15m`, `2h`, `7d`), per-dimension (`world`) and per-`gamemode` scoping.
- **Built-in Governance Tools:** `/perms diff <groupA> <groupB>` (effective side-by-side diff), `/perms audit` (detects redundant inherited permissions, dangerous `*` outside `staff`, missing parents, cycles, and unobserved nodes), and `/perms verbose on|off` (live check tracing).
- **Tracks & Metadata:** promotion/demotion tracks and free-form group/user metadata (`prefix`, `suffix`, `color`, `badge`, `badge_font`, `display_name`, etc.).
- **Open IPC v1 Contract:** allows any Pumpkin Wasm plugin to query ranks, prefixes, badges, colors, and permissions without Vault or LuckPerms.

## Commands (`/perms`, alias `/oakperms`)

All commands require `oakperms:admin` (OP level 4 by default) and support native Tab-completion:

- `/perms reload` — safely reloads `config.toml`, `groups.toml`, and `tracks.toml` (keeps previous state on error).
- `/perms check <player> <node>` — shows `ALLOW` / `DENY` / `UNSET` and which group or rule decided it.
- `/perms diff <groupA> <groupB>` — compares effective permissions and metadata between two groups.
- `/perms audit` — reports redundant inherited nodes, dangerous non-staff `*` wildcards, missing parents, cycles, and unobserved nodes.
- `/perms verbose <on|off>` — streams live permission checks to console or your chat.
- `/perms group list | create <name> | delete <name> | info <name> | weight <name> <n> | layer <name> <progression|utility|staff>`
- `/perms group set <name> <node> <true|false>` · `/perms group unset <name> <node>`
- `/perms group parent add|remove <name> <parent>`
- `/perms group meta set <name> <key> <value>`
- `/perms user <player> info`
- `/perms user <player> set <node> <true|false> [duration]` · `unset <node>`
- `/perms user <player> parent add <group> [duration]` · `parent remove <group>`
- `/perms user <player> meta set <key> <value>`
- `/perms user <player> promote|demote <track>`

## Data Files (`/data/`)

Grant `fs.write.data` to `oakperms` on first startup. OakPerms generates:

- `config.toml` — `default_group`, `debug_checks`, `ipc_write_allowlist`.
- `groups.toml` — groups, weights, parents, permissions, and metadata (`default` and `staff` included out-of-the-box).
- `tracks.toml` — promotion tracks.
- `users.json` — user group/permission/meta assignments (atomic dirty-flush).

## Open IPC v1 Contract (`oakperms`)

Requests are JSON envelopes `{"version": 1, "payload": ...}` sent via `pumpkin_plugin_api::ipc::send_ipc_message("oakperms", bytes)`:

- `{"op": "ping"}` → `{"status": "pong", "plugin": "oakperms", "plugin_version": "..."}`
- `{"op": "get_user_summary", "player_uuid": "<32-hex>", "world": null}` → `{"status": "user_summary", ...}` (`primary_group`, `groups`, `weight`, `prefix`, `suffix`, `color`, `badge`, `badge_font`, `meta`)
- `{"op": "get_meta", "player_uuid": "<32-hex>", "key": "badge", "world": null}` → `{"status": "meta_value", ...}`
- `{"op": "has_permission", "player_uuid": "<32-hex>", "permission": "...", "world": null}` → `{"status": "permission_result", ...}`
- Write ops (`add_group`, `remove_group`, `promote`, `demote`) require the caller plugin ID in `config.toml`'s `ipc_write_allowlist`.

## Build & Test

```bash
make test    # run oakperms-core unit tests on host
make build   # compile target/wasm32-wasip2/release/oakperms.wasm
```

## License

Dual-licensed under MIT or Apache-2.0.
