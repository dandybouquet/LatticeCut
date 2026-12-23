# Project Guidelines

LatticeCut is a machine-agnostic die-cutting desktop app.

## Rust (`crates/`, `desktop/src-tauri/`)

- Cargo workspace at the repo root: shared crates in `crates/`, the Tauri app in
  `desktop/src-tauri/`
- Format with `cargo fmt`, lint with
  `cargo clippy --workspace --all-targets -- -D warnings`, test with
  `cargo test --workspace`
- Document public items with `///` doc comments
- Types shared with the UI derive `ts_rs::TS` with `#[ts(export)]`; `cargo test`
  regenerates `desktop/src/generated/`, commit those files with the Rust change
  and never edit them by hand

## Frontend (`desktop/`)

- Vue 3 + TypeScript + Tailwind 4, managed with pnpm
- Biome for formatting and linting
- Check with `pnpm --dir desktop typecheck` and `pnpm --dir desktop test`
  (Vitest)
- Run the app with `pnpm --dir desktop tauri dev`

## Machine independence

- Nothing in this repo may name a vendor, machine model, opcode or wire
  protocol. App code talks only to the `latticecut-device` traits
- Do NOT attempt to connect to a real device and send commands during testing,
  leave this to a human operator. Develop and test against the simulator
  (`latticecut-sim`)

## Changelog and releases

- Commit to `develop`; `main` only receives merges for a release
- Add user-visible changes under "Unreleased" in `CHANGELOG.md`
- The version in the root `Cargo.toml` is the only one; the Release workflow
  sets it (see "Releasing" in `README.md`)

## Driver plugins

- Machine drivers are separate plugins in their own repositories, loaded at
  runtime (`crates/latticecut-plugin`, "Driver plugins" in `docs/latticecut.md`)
- Changing `latticecut-device` types or the plugin protocol
  (`latticecut_plugin::wire`) affects every plugin: keep them compatible, or
  bump `PROTOCOL_VERSION`
- `latticecut-sim-plugin` is the reference plugin; test protocol changes with it
