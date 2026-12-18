# Contributing to OakPerms

Contributions, bug reports, and architecture discussions are welcome.

## Project Layout

- `crates/oakperms-core`: Pure Rust permission engine (model, resolver, diff, audit, IPC v1). Has **zero** Pumpkin or Wasm runtime dependencies so all business logic can be unit-tested and simulated directly on the host.
- `crates/oakperms`: Thin `wasm32-wasip2` adapter targeting `pumpkin-plugin-api` (commands, event hooks, atomic file persistence, chat formatting, IPC handler).

## Local Development

```bash
# Run host unit tests and RPG simulation tests
cargo test

# Enforce formatting and strict clippy lints
cargo fmt --check
cargo clippy -p oakperms-core --all-targets -- -D warnings

# Build the WebAssembly plugin (requires wasm32-wasip2 target)
rustup target add wasm32-wasip2
make build
```

## Guidelines

1. **Keep logic in `oakperms-core`:** Any change to resolution precedence, contexts, inheritance, auditing, or IPC should live in `oakperms-core` with deterministic unit or simulation tests before wiring it into the Wasm crate.
2. **Avoid server patches:** `oakperms` must compile and run against stock `pumpkin-plugin-api`.
3. **Preserve data safety:** Configuration reloads must validate completely before replacing live state, and file writes must remain atomic (`write .tmp` + `rename`).
4. **Conventional Commits:** Use clear prefixes (`feat:`, `fix:`, `docs:`, `refactor:`, `test:`, `chore:`).
