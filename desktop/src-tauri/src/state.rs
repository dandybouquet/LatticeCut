//! App-wide state: the config directory and loaded settings.

use std::sync::Mutex;

use latticecut_core::{
    AppSettings, ConfigDir, CutSettings, ImportSettings, MaterialLibrary, PrintOffsets, SavedDevice,
};
use tauri::{AppHandle, Runtime};

use crate::menu;

/// Shared by all commands.
pub struct AppState {
    config: ConfigDir,
    settings: Mutex<AppSettings>,
    materials: MaterialLibrary,
}

impl AppState {
    /// Loads settings and materials from `config`, falling back to defaults
    /// if a file is unreadable (the error is printed, and the file is left
    /// alone).
    pub fn load(config: ConfigDir) -> Self {
        let settings = config.load_settings().unwrap_or_else(|e| {
            eprintln!("failed to load settings, using defaults: {e}");
            AppSettings::defaults()
        });
        let materials = config.load_materials().unwrap_or_else(|e| {
            eprintln!("failed to load materials, using defaults: {e}");
            MaterialLibrary::defaults()
        });
        Self {
            config,
            settings: Mutex::new(settings),
            materials,
        }
    }

    /// A copy of the current settings.
    pub fn settings(&self) -> AppSettings {
        self.lock().clone()
    }

    /// Material presets.
    pub fn materials(&self) -> &MaterialLibrary {
        &self.materials
    }

    /// Recently opened projects, most recent first.
    pub fn recent_files(&self) -> Vec<String> {
        self.lock().recent_files.clone()
    }

    /// Moves `path` to the top of the recent files, saves the settings and
    /// refreshes the menu. Does nothing if `path` is already at the top, as on
    /// every save of an open file.
    pub fn remember_recent<R: Runtime>(&self, app: &AppHandle<R>, path: &str) {
        let recent = {
            let mut settings = self.lock();
            if settings.recent_files.first().is_some_and(|p| p == path) {
                return;
            }
            settings.add_recent(path);
            if let Err(e) = self.config.save_settings(&settings) {
                eprintln!("failed to save settings: {e}");
            }
            settings.recent_files.clone()
        };
        menu::refresh(app, &recent);
    }

    /// Remembers the device just connected to and its connect form, and
    /// saves the settings. A failed save is only logged to stderr.
    pub fn remember_device(&self, device: SavedDevice) {
        let mut settings = self.lock();
        settings.last_device = Some(device);
        if let Err(e) = self.config.save_settings(&settings) {
            eprintln!("failed to save settings: {e}");
        }
    }

    /// Replaces the printed-page offsets and saves the settings.
    ///
    /// # Errors
    ///
    /// A readable message if the settings file can't be written.
    pub fn set_print_offsets(&self, offsets: PrintOffsets) -> Result<AppSettings, String> {
        let mut settings = self.lock();
        settings.print_offsets = offsets;
        self.config
            .save_settings(&settings)
            .map_err(|e| e.to_string())?;
        Ok(settings.clone())
    }

    /// Replaces the print alignment offset and saves the settings.
    ///
    /// # Errors
    ///
    /// A readable message if the settings file can't be written.
    pub fn set_alignment_offset(
        &self,
        offset: latticecut_device::Point,
    ) -> Result<AppSettings, String> {
        let mut settings = self.lock();
        settings.alignment_offset = offset;
        self.config
            .save_settings(&settings)
            .map_err(|e| e.to_string())?;
        Ok(settings.clone())
    }

    /// Replaces the import options and saves the settings.
    ///
    /// # Errors
    ///
    /// A readable message if the settings file can't be written.
    pub fn set_import_settings(&self, import: ImportSettings) -> Result<AppSettings, String> {
        let mut settings = self.lock();
        settings.import = import;
        self.config
            .save_settings(&settings)
            .map_err(|e| e.to_string())?;
        Ok(settings.clone())
    }

    /// Replaces the default cut settings and saves the settings.
    ///
    /// # Errors
    ///
    /// A readable message if the settings file can't be written.
    pub fn set_cut_settings(&self, cut_settings: CutSettings) -> Result<AppSettings, String> {
        let mut settings = self.lock();
        settings.cut_settings = cut_settings;
        self.config
            .save_settings(&settings)
            .map_err(|e| e.to_string())?;
        Ok(settings.clone())
    }

    /// Empties the recent files, saves the settings and refreshes the menu.
    ///
    /// # Errors
    ///
    /// A readable message if the settings file can't be written.
    pub fn clear_recent<R: Runtime>(&self, app: &AppHandle<R>) -> Result<AppSettings, String> {
        let settings = {
            let mut settings = self.lock();
            settings.recent_files.clear();
            self.config
                .save_settings(&settings)
                .map_err(|e| e.to_string())?;
            settings.clone()
        };
        menu::refresh(app, &settings.recent_files);
        Ok(settings)
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, AppSettings> {
        // Settings stay usable even if a panic poisoned the lock.
        self.settings.lock().unwrap_or_else(|e| e.into_inner())
    }
}
