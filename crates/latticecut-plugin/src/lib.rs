//! Driver plugins: machine drivers that run as their own executables.
//!
//! LatticeCut ships with no machine drivers built in (only the simulator). A
//! driver is installed as a plugin: a folder holding a `plugin.toml`
//! [`Manifest`] and an executable. The app finds plugins with
//! [`find_plugins`], starts each with [`PluginDriver::start`] and registers it
//! like any other [`latticecut_device::Driver`]. Each plugin discovers and
//! connects to its own devices.
//!
//! The plugin executable calls [`serve`] from `main` with its driver. The two
//! sides talk newline-delimited JSON-RPC 2.0 over the plugin's stdin and
//! stdout (see [`wire`]); the plugin's stderr goes to the app log.

mod host;
mod manifest;
mod serve;
pub mod wire;

pub use host::{PluginDevice, PluginDriver, PluginOptions, StderrSink};
pub use manifest::{find_plugins, plugin_dirs, InstalledPlugin, Manifest, PLUGIN_PATH_ENV};
pub use serve::{serve, serve_with, PluginArgs};

/// Version of the plugin protocol. Host and plugin must agree; a manifest or
/// `hello` reply with another version is refused.
pub const PROTOCOL_VERSION: u32 = 1;
