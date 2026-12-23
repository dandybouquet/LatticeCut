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

Download an installer from the
[latest release](https://github.com/dandybouquet/LatticeCut/releases/latest), or
build them yourself (see Development below for the tools):

```bash
pnpm --dir desktop tauri build
```

There are two installers. Either one installs LatticeCut for the current user
with no admin rights, adds a Start menu entry, and registers `.lcut` files to
open in LatticeCut:

- `target/release/bundle/nsis/LatticeCut_<version>_x64-setup.exe`
- `target/release/bundle/msi/LatticeCut_<version>_x64_en-US.msi`

The app itself is `target/release/latticecut-desktop.exe` and also runs without
installing. Settings and material presets are stored in `%APPDATA%\LatticeCut\`,
and are created from built-in defaults on first run. Logs are in
`%LOCALAPPDATA%\LatticeCut\logs\`.

On Linux (x86-64), download the `.AppImage` instead. It needs no installation:
make it executable and run it.

```bash
chmod +x LatticeCut_*.AppImage
./LatticeCut_*.AppImage
```

It doesn't add a menu entry or register `.lcut` files. Settings are in
`~/.config/LatticeCut/` and logs in `~/.local/share/LatticeCut/logs/`. To build
it, install
[Tauri's Linux packages](https://v2.tauri.app/start/prerequisites/#linux) and
run `pnpm --dir desktop tauri build --bundles appimage` on Linux.

To use a machine, install its driver plugin: copy the plugin's folder (its
executable and `plugin.toml`) to `%APPDATA%\LatticeCut\plugins\<id>\`
(`~/.config/LatticeCut/plugins/<id>/` on Linux) and restart LatticeCut. The
driver then appears in the device picker. While developing a driver, point the
`LATTICECUT_PLUGIN_PATH` environment variable at its folder instead.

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
pnpm --dir desktop exec biome ci ..
pnpm --dir desktop typecheck
pnpm --dir desktop test
```

Docs:

```bash
uv run zensical serve
```

Each release publishes them to <https://dandybouquet.github.io/LatticeCut/>,
with the Rust API docs for driver authors under
[`/api/`](https://dandybouquet.github.io/LatticeCut/api/).

## Releasing

Work happens on `develop`; `main` holds released code. As you work, describe
changes under "Unreleased" in [CHANGELOG.md](CHANGELOG.md). To release:

1. Merge `develop` into `main` and push. This publishes nothing.

   ```bash
   git switch main && git pull && git merge develop && git push
   git switch develop
   ```

2. On GitHub, open Actions > Release > Run workflow and choose `main`. Pick
   which part of the version to raise, or type an exact version. Before 1.0, use
   minor for features and breaking changes, and patch for fixes.
3. When it finishes, run `git pull` on `develop`.

The workflow runs the checks, sets the version in `Cargo.toml` and `Cargo.lock`,
moves the "Unreleased" notes under the new version, builds the installers, tags
`main`, publishes the GitHub release and docs, and merges `main` back into
`develop`. Nothing is pushed unless the checks and build pass.

Leave CHANGELOG.md on `develop` alone between steps 1 and 3; otherwise the last
merge stops and has to be done by hand. Tick "Dry run" to build the installers
without publishing; that works from any branch.
