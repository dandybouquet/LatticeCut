//! The drivers the app knows about: the built-in simulator, plus every
//! installed driver plugin. The app names no machine; each plugin finds and
//! connects to its own devices.

use std::path::Path;
use std::sync::Arc;

use latticecut_device::DriverRegistry;
use latticecut_plugin::{find_plugins, plugin_dirs, PluginDriver, PluginOptions};
use latticecut_sim::SimDriver;

/// The app's drivers.
pub struct Drivers {
    /// Every driver, in device-picker order: plugins, then the simulator.
    pub registry: DriverRegistry,
    /// The plugin drivers, to start them and learn their connect forms.
    pub plugins: Vec<Arc<PluginDriver>>,
    /// Plugins that could not be loaded, as readable messages.
    pub errors: Vec<String>,
}

impl Drivers {
    /// Finds the plugins in `LATTICECUT_PLUGIN_PATH` and `<config_dir>/plugins`.
    /// Nothing is started yet; see [`Drivers::launch`].
    pub fn load(config_dir: Option<&Path>, options: PluginOptions) -> Self {
        let options = PluginOptions {
            config_root: config_dir.map(|d| d.join("plugins")),
            ..options
        };
        let (found, errors) = find_plugins(&plugin_dirs(config_dir));
        let mut registry = DriverRegistry::new();
        let plugins: Vec<Arc<PluginDriver>> = found
            .into_iter()
            .map(|p| Arc::new(PluginDriver::new(p, options.clone())))
            .collect();
        for plugin in &plugins {
            registry.register_shared(plugin.clone());
        }
        registry.register(SimDriver::default());
        Self {
            registry,
            plugins,
            errors,
        }
    }

    /// Starts every plugin that isn't running. Returns the ones that failed.
    pub async fn launch(&self) -> Vec<String> {
        let mut errors = Vec::new();
        for plugin in &self.plugins {
            if let Err(e) = plugin.launch().await {
                errors.push(e.to_string());
            }
        }
        errors
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_simulator_is_always_there() {
        let tmp = tempfile::tempdir().unwrap();
        let drivers = Drivers::load(Some(tmp.path()), PluginOptions::default());
        let ids: Vec<_> = drivers.registry.drivers().iter().map(|d| d.id()).collect();
        assert!(ids.contains(&latticecut_sim::DRIVER_ID));
    }

    #[test]
    fn installed_plugins_are_registered() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("plugins").join("example");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("plugin.toml"),
            "id = \"example\"\ndisplay_name = \"Example\"\nexec = \"example\"\nprotocol = 1\n",
        )
        .unwrap();
        let drivers = Drivers::load(Some(tmp.path()), PluginOptions::default());
        assert!(drivers.errors.is_empty(), "{:?}", drivers.errors);
        let ids: Vec<_> = drivers.registry.drivers().iter().map(|d| d.id()).collect();
        assert_eq!(ids.first(), Some(&"example"));
    }
}
