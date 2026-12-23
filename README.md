# LatticeCut

Open source, machine-agnostic software for digital cutting machines. Also suited
to pen plotters, vinyl cutters and drag-knife machines, given a driver plugin.

Features:

- **Canvas view:** Import SVGs, inkscape files, images. Specify actions for each
  piece like cut, score, draw, print.
- **Layout view:** Place pieces onto mats. Supports multiple mats, customizable
  sizes and cut settings, and auto-packing features.
- **Print view:** print layouts with customizable double-sided printing.
- **Cut view:** Cut mats with your cutting machine.

The app is intended to work with any cutting machine, but it ships with no
machine drivers apart from a simulator. Each machine's driver is a separate
**driver plugin**, an executable you install into LatticeCut's `plugins` folder
(see "Driver plugins" in [docs/latticecut.md](docs/latticecut.md)).

## Installation

Build the Windows installers (see Development below for the tools):

```bash
pnpm --dir desktop tauri build
```

This writes two installers. Either one installs LatticeCut for the current user
with no admin rights, adds a Start menu entry, and registers `.lcut` files to
open in LatticeCut:

- `target/release/bundle/nsis/LatticeCut_<version>_x64-setup.exe`
- `target/release/bundle/msi/LatticeCut_<version>_x64_en-US.msi`

The app itself is `target/release/latticecut-desktop.exe` and also runs without
installing. Settings and material presets are stored in `%APPDATA%\LatticeCut\`,
and are created from built-in defaults on first run. Logs are in
`%LOCALAPPDATA%\LatticeCut\logs\`.

To use a machine, install its driver plugin: copy the plugin's folder (its
executable and `plugin.toml`) to `%APPDATA%\LatticeCut\plugins\<id>\` and
restart LatticeCut. The driver then appears in the device picker. While
developing a driver, point the `LATTICECUT_PLUGIN_PATH` environment variable at
its folder instead.

## Layout

| Path                       | What                                                                    |
| -------------------------- | ----------------------------------------------------------------------- |
| `crates/latticecut-core`   | Document model, `.lcut` files, SVG import, cut-job building             |
| `crates/latticecut-device` | Machine-agnostic driver and device interfaces                           |
| `crates/latticecut-plugin` | Driver plugins: manifest, stdio protocol, host and plugin side          |
| `crates/latticecut-sim`    | Simulated device for development and tests, also a reference plugin     |
| `desktop/`                 | Tauri 2 app: Vue 3 + TypeScript + Tailwind UI and the `src-tauri` crate |
| `docs/`                    | Docs site                                                               |

## Development

You need:

- Rust, C++ Build Tools
- Node and pnpm
- (optional) uv, for running zensical

```bash
pnpm --dir desktop install
pnpm --dir desktop tauri dev
```

Checks:

```bash
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
pnpm --dir desktop typecheck
pnpm --dir desktop test
```

Docs:

```bash
uv run zensical serve
```
