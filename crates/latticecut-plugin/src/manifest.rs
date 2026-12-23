//! Finding installed plugins.
//!
//! A plugin is a folder with a `plugin.toml`:
//!
//! ```toml
//! id = "example"              # driver id
//! display_name = "Example"    # name in the device picker
//! exec = "example-plugin"     # executable, relative to the folder
//! args = []                   # optional extra arguments
//! protocol = 1                # PROTOCOL_VERSION it speaks
//! ```
//!
//! The executable name may leave out the platform's suffix (`.exe`).

use std::path::{Path, PathBuf};

use serde::Deserialize;

/// Environment variable with extra plugin folders (the platform's path list
/// syntax), searched before the installed plugins. For development.
pub const PLUGIN_PATH_ENV: &str = "LATTICECUT_PLUGIN_PATH";

/// File name of a plugin's manifest.
pub const MANIFEST: &str = "plugin.toml";

/// A plugin's `plugin.toml`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    /// Driver id.
    pub id: String,
    /// Driver display name.
    pub display_name: String,
    /// Executable, relative to the manifest's folder.
    pub exec: String,
    /// Extra arguments for the executable.
    #[serde(default)]
    pub args: Vec<String>,
    /// Protocol version the plugin speaks.
    pub protocol: u32,
}

/// A plugin found on disk.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstalledPlugin {
    /// Its manifest.
    pub manifest: Manifest,
    /// The folder holding the manifest.
    pub dir: PathBuf,
}

impl InstalledPlugin {
    /// Reads the manifest in `dir`.
    ///
    /// # Errors
    ///
    /// A readable message if the manifest is missing or invalid.
    pub fn load(dir: &Path) -> Result<Self, String> {
        let path = dir.join(MANIFEST);
        let text =
            std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        let manifest: Manifest =
            toml::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))?;
        if manifest.id.trim().is_empty() {
            return Err(format!("{}: empty id", path.display()));
        }
        Ok(Self {
            manifest,
            dir: dir.to_owned(),
        })
    }

    /// The executable to run: `exec` in the plugin folder, with the
    /// platform's executable suffix added if `exec` has none and the file
    /// without it does not exist.
    pub fn executable(&self) -> PathBuf {
        let path = self.dir.join(&self.manifest.exec);
        let suffix = std::env::consts::EXE_SUFFIX;
        if !path.exists() && !suffix.is_empty() && path.extension().is_none() {
            let mut name = path.clone().into_os_string();
            name.push(suffix);
            return PathBuf::from(name);
        }
        path
    }
}

/// Where to look for plugins: the folders in [`PLUGIN_PATH_ENV`], then
/// `plugins` in the app's config folder.
pub fn plugin_dirs(config_dir: Option<&Path>) -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = std::env::var_os(PLUGIN_PATH_ENV)
        .map(|v| std::env::split_paths(&v).collect())
        .unwrap_or_default();
    dirs.extend(config_dir.map(|d| d.join("plugins")));
    dirs
}

/// Finds plugins in `dirs`. Each folder may be a plugin itself (it holds a
/// `plugin.toml`) or hold plugin folders. When two plugins have the same id
/// the first found wins. Missing folders are skipped; invalid manifests are
/// returned as errors.
pub fn find_plugins(dirs: &[PathBuf]) -> (Vec<InstalledPlugin>, Vec<String>) {
    let mut found: Vec<InstalledPlugin> = Vec::new();
    let mut errors = Vec::new();
    let mut add = |dir: &Path| match InstalledPlugin::load(dir) {
        Ok(p) if found.iter().any(|f| f.manifest.id == p.manifest.id) => {}
        Ok(p) => found.push(p),
        Err(e) => errors.push(e),
    };
    for dir in dirs {
        if dir.join(MANIFEST).is_file() {
            add(dir);
            continue;
        }
        let Ok(entries) = std::fs::read_dir(dir) else {
            continue;
        };
        let mut subdirs: Vec<PathBuf> = entries
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| p.join(MANIFEST).is_file())
            .collect();
        subdirs.sort();
        for sub in subdirs {
            add(&sub);
        }
    }
    (found, errors)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write_plugin(dir: &Path, id: &str) {
        std::fs::create_dir_all(dir).unwrap();
        std::fs::write(
            dir.join(MANIFEST),
            format!("id = \"{id}\"\ndisplay_name = \"{id}\"\nexec = \"run\"\nprotocol = 1\n"),
        )
        .unwrap();
    }

    #[test]
    fn finds_plugin_folders_and_single_plugins() {
        let tmp = tempfile::tempdir().unwrap();
        let installed = tmp.path().join("plugins");
        write_plugin(&installed.join("b"), "b");
        write_plugin(&installed.join("a"), "a");
        std::fs::create_dir_all(installed.join("empty")).unwrap();
        let dev = tmp.path().join("dev");
        write_plugin(&dev, "b");
        std::fs::write(dev.join("run"), "").unwrap();

        let dirs = [dev.clone(), tmp.path().join("missing"), installed.clone()];
        let (found, errors) = find_plugins(&dirs);
        assert!(errors.is_empty(), "{errors:?}");
        let ids: Vec<_> = found.iter().map(|p| p.manifest.id.as_str()).collect();
        assert_eq!(ids, ["b", "a"]);
        assert_eq!(found[0].dir, dev, "the first folder wins");
        assert_eq!(found[0].executable(), dev.join("run"));
    }

    #[test]
    fn bad_manifests_are_reported() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("bad");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join(MANIFEST), "id = \"x\"\n").unwrap();
        let (found, errors) = find_plugins(&[tmp.path().to_owned()]);
        assert!(found.is_empty());
        assert_eq!(errors.len(), 1);
        assert!(errors[0].contains("plugin.toml"), "{}", errors[0]);
    }

    #[test]
    fn executable_gets_the_platform_suffix() {
        let plugin = InstalledPlugin {
            manifest: Manifest {
                id: "x".into(),
                display_name: "X".into(),
                exec: "driver".into(),
                args: Vec::new(),
                protocol: 1,
            },
            dir: PathBuf::from("nowhere"),
        };
        let expected = format!("driver{}", std::env::consts::EXE_SUFFIX);
        assert_eq!(plugin.executable(), Path::new("nowhere").join(expected));
    }
}
