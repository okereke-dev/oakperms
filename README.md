<div align="center">
  <img src="assets/logo.jpg" alt="OakPerms Logo" width="140" />
  <h1>OakPerms</h1>
  <p><strong>Layered permissions, rank tracks, and governance tooling for Pumpkin (Minecraft in Rust).</strong></p>
  <p>
    <a href="https://github.com/okereke-dev/oakperms/actions/workflows/ci.yml"><img src="https://github.com/okereke-dev/oakperms/actions/workflows/ci.yml/badge.svg" alt="CI" /></a>
    <img src="https://img.shields.io/badge/Pumpkin-0.3.0%2B26.4-orange" alt="Pumpkin 0.3.0+26.4" />
    <img src="https://img.shields.io/badge/target-wasm32--wasip3-654FF0" alt="wasm32-wasip3" />
    <a href="https://github.com/okereke-dev/oakperms/wiki"><img src="https://img.shields.io/badge/docs-Wiki-7FB36A" alt="Wiki" /></a>
    <img src="https://img.shields.io/badge/license-MIT%20%2F%20Apache--2.0-7FB36A" alt="License: MIT OR Apache-2.0" />
  </p>
</div>

---

OakPerms is a zero-patch WebAssembly (`wasm32-wasip3`) permissions plugin built for **Pumpkin**. It hooks directly into Pumpkin's native `PlayerPermissionCheckEvent` with an in-memory cache, human-editable TOML groups, layered inheritance, dual contexts, built-in audit/diff tooling, dynamic Tab-completion, and an open **IPC v1** contract for other Wasm plugins.

## Why OakPerms?

As servers grow—especially RPG and SMP servers with dozens of progression ranks, supporter roles, and staff tiers—flat permission lists become fragile. OakPerms treats permissions as a structured system:

- **Zero server patches:** compiles and runs against stock `pumpkin-plugin-api` (`0.3.0+26.4-26.70`).
- **Explicit group layers:** separates `progression`, `utility`, and `staff` groups so RPG ladders, cosmetics/supporters, and moderation hierarchies never collide.
- **Cycle-safe weighted inheritance:** each rank only declares what it adds; higher weights override lower ancestors cleanly.
- **Wildcards, negations, and contexts:** supports exact nodes, `prefix.*`, `namespace:*`, `*`, explicit `false` denials, temporary durations (`30s`, `15m`, `2h`, `7d`), and `world` + `gamemode` scoping.
- **Built-in governance:** compare effective permissions between two groups (`/perms diff`), audit misconfigurations and non-staff wildcards (`/perms audit`), and trace live checks (`/perms verbose`).
- **Dynamic Tab-completion:** suggests live groups (with layer/weight tooltips), tracks, and metadata keys directly in chat.
- **Open IPC v1:** lets other Wasm plugins query primary group, badges, colors, metadata, and permissions through a clean JSON contract.

## Quick Start

1. Build `oakperms.wasm` (see [Build & Test](#build--test)) and place it in your Pumpkin server's `plugins/` directory.
2. Start Pumpkin and grant `fs.write.data` to `oakperms`.
3. OakPerms generates default files under `plugins/data/oakperms/`:
   - `config.toml` — `default_group`, `debug_checks`, `ipc_write_allowlist`
   - `groups.toml` — groups, layers, weights, parents, permissions, and metadata
   - `tracks.toml` — promotion/demotion tracks
   - `users.json` — player assignments (atomic dirty-flush)
4. Edit `groups.toml` or manage everything in-game via `/perms` (validated reload via `/perms reload`).

## Commands (`/perms`, alias `/oakperms`)

All commands require `oakperms:admin` (OP level 4 by default):

| Command | Description |
| --- | --- |
| `/perms reload` | Validates and hot-reloads `config.toml`, `groups.toml`, and `tracks.toml` (keeps previous state on error). |
| `/perms check <player> <node>` | Evaluates a node and reports `ALLOW` / `DENY` / `UNSET` plus the deciding group or rule. |
| `/perms diff <groupA> <groupB>` | Side-by-side diff of effective permissions and metadata between two groups. |
| `/perms audit` | Flags redundant inherited nodes, non-staff `*` wildcards, missing parents, cycles, and unobserved nodes. |
| `/perms verbose <on\|off>` | Streams live permission checks with source attribution to console or chat. |
| `/perms group list \| create \| delete \| info \| weight \| layer` | Manage groups, weights, and layers (`progression`, `utility`, `staff`). |
| `/perms group set <group> <node> <true\|false>` · `unset` | Grant, negate, or remove permission nodes on a group. |
| `/perms group parent add\|remove <group> <parent>` | Manage group inheritance. |
| `/perms group meta set <group> <key> <value>` | Set group metadata (`badge`, `badge_font`, `color`, `prefix`, `suffix`, `display_name`). |
| `/perms user <player> info` | Inspect a player's groups, effective metadata, and direct nodes. |
| `/perms user <player> set\|unset` · `parent add\|remove` · `meta set` | Manage direct user permissions, temporary assignments, groups, and metadata. |
| `/perms user <player> promote\|demote <track>` | Move a player up or down a configured track. |

> **Tip:** Quote permission nodes containing `:` or `*` in chat (for example, `/perms group set staff "*" true`).

## Architecture

OakPerms separates pure permission logic from Pumpkin host bindings:

- **`crates/oakperms-core`** — pure Rust engine (data model, precedence resolver, cache, diff, audit, IPC v1) with zero server dependencies, fully testable on the host.
- **`crates/oakperms`** — thin `wasm32-wasip3` plugin adapter wiring `oakperms-core` to Pumpkin events, Brigadier commands, chat UI, and atomic persistence.

See [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) for resolution precedence, caching, and persistence details.

## Open IPC v1 Contract

Any Pumpkin Wasm plugin can query OakPerms via `pumpkin_plugin_api::ipc::send_ipc_message("oakperms", bytes)` using JSON envelopes `{"version": 1, "payload": ...}`:

- **Read ops (open):** `ping`, `get_user_summary`, `get_meta`, `has_permission`
- **Write ops (gated by `ipc_write_allowlist`):** `add_group`, `remove_group`, `promote`, `demote`

Full message schemas are defined in [`crates/oakperms-core/src/ipc.rs`](crates/oakperms-core/src/ipc.rs).

## Build & Test

```bash
# Run host unit tests and RPG integration simulations
make test

# Build target/wasm32-wasip3/release/oakperms.wasm
make build
```

Formatting and lints are enforced in CI:

```bash
cargo fmt --all -- --check
cargo clippy -p oakperms-core --all-targets -- -D warnings
cargo clippy --manifest-path crates/oakperms/Cargo.toml --target wasm32-wasip3 -- -D warnings -D clippy::await_holding_lock
```

## Development & AI Assistance

OakPerms was designed and directed for real-world RPG and SMP Pumpkin servers and developed with AI coding assistance for Rust implementation, refactoring, and documentation. Architecture decisions, crate boundaries, permission governance rules, and UX were reviewed by the maintainer and verified through:

- Deterministic host unit tests and multi-layer RPG simulation suites (`crates/oakperms-core/tests/simulation.rs`).
- Strict `cargo clippy -- -D warnings`, `rustfmt`, and automated GitHub Actions CI.
- Live integration testing on Pumpkin (including 100-rank progression hierarchies and cross-plugin IPC).

## License

Dual-licensed under [MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE), at your option.
