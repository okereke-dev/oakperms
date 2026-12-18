# Changelog

All notable changes to OakPerms are documented in this file.
The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [0.2.1] - 2026-12-17

### Changed
- Upgraded plugin target to **Pumpkin `0.3.0+26.4-26.70`** (`wasm32-wasip3`, async `pumpkin:plugin@0.2.0` API).
- Set `ipc_write_allowlist` to empty (`[]`) by default for safer out-of-the-box community installations.
- Added project documentation (`docs/ARCHITECTURE.md`, `CONTRIBUTING.md`, `CHANGELOG.md`, dual `MIT`/`Apache-2.0` licenses), official pixel-art logo, and GitHub Actions CI.

## [0.2.0] - 2026-12-17

### Added
- **Layered group architecture:** explicit `layer` (`progression`, `utility`, `staff`) on groups and tracks so RPG progression, supporter/utility roles, and moderation roles remain decoupled.
- **Dual contexts:** per-dimension (`world`) and per-`gamemode` scoping on permission nodes and group assignments.
- **Governance tooling:**
  - `/perms diff <groupA> <groupB>` for side-by-side effective permission and metadata comparison.
  - `/perms audit` to detect redundant inherited permissions, non-staff `*` wildcards, missing parent references, inheritance cycles, and unobserved nodes.
  - `/perms verbose <on|off>` to stream live permission checks with source attribution.
- **Dynamic Tab-completion:** live server-side suggestions with layer/weight tooltips for existing groups, tracks, and standard metadata keys.
- **Formatted chat UI (`ui.rs`):** consistent RGB color palette (`#7FB36A` oak green, `#F2C14E` gold, `#E8E2D0` cream) across all commands and verbose traces.
- **RPG integration simulation tests** in `crates/oakperms-core/tests/simulation.rs`.

### Fixed
- Switched Brigadier permission node arguments to `StringType::Quotable` (allowing `:` and `*`) and metadata values to `StringType::Greedy` (allowing `#hex` and multi-word values without quotes).

## [0.1.0] - 2026-12-17

### Added
- Initial WebAssembly (`wasm32-wasip2`) permissions plugin for stock Pumpkin `0.2.2+26.3`.
- Pure host-testable permission engine (`oakperms-core`) with weighted groups, cycle-safe inheritance, wildcards (`*`, `ns:*`, `prefix.*`), explicit negations, temporary durations (`30s`, `15m`, `2h`, `7d`), tracks, and metadata.
- Native `PlayerPermissionCheckEvent` integration with per-player caching and atomic TOML/JSON persistence.
- Open **IPC v1** JSON contract for cross-plugin permission and metadata queries.
