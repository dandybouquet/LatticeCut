//! App settings, material presets and the cut-settings cascade.
//!
//! Cut settings are resolved from the app defaults, overridden by the
//! project, then the layout, then the mat. App settings and material presets
//! are TOML files in the app's config directory, seeded from bundled defaults.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use latticecut_device::{Material, Point, Rect, Size, ToolKind};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::file::{read_toml, write_toml};
use crate::FileError;

/// Bundled default material presets.
pub const DEFAULT_MATERIALS: &str = include_str!("../defaults/materials.toml");

/// Bundled default app settings.
pub const DEFAULT_SETTINGS: &str = include_str!("../defaults/settings.toml");

/// Default paper size, inches.
pub const DEFAULT_PAPER: Size = Size::new(12.0, 12.0);

/// Default margin around the paper's edge, inches.
pub const DEFAULT_MARGIN: f64 = 0.25;

/// Default edge of the paper left unprinted, inches.
pub const DEFAULT_PRINT_MARGIN: f64 = 0.25;

/// Default alignment mark width, inches.
pub const DEFAULT_ALIGNMENT_WIDTH: f64 = 1.0;

/// Default alignment mark line thickness, inches.
pub const DEFAULT_ALIGNMENT_THICKNESS: f64 = 0.0625;

/// Default distance masked prints reach past the cut outline, inches.
pub const DEFAULT_MASKED_BLEED: f64 = 0.125;

/// Number of entries kept in [`AppSettings::recent_files`].
pub const MAX_RECENT_FILES: usize = 10;

/// Fully resolved cut settings.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(default)]
pub struct CutSettings {
    /// Material preset name.
    pub material: String,
    /// Mat size.
    pub mat_size: Size,
    /// Tool for pieces with the cut action.
    pub cut_tool: ToolKind,
    /// Tool for pieces with the score action.
    pub score_tool: ToolKind,
    /// Size of the paper (material) on the mat, in its top-left corner.
    pub paper_size: Size,
    /// Margin inside the paper's edge that pieces must stay out of, inches.
    pub margin: f64,
    /// Edge of the paper left unprinted, inches: art reaching into it is cut
    /// off there when printed. It doesn't limit where pieces go.
    pub print_margin: f64,
    /// Print alignment marks in the paper's corners and scan them before
    /// cutting.
    pub scan_alignment: bool,
    /// Alignment mark width, inches.
    pub alignment_width: f64,
    /// Alignment mark line thickness, inches.
    pub alignment_thickness: f64,
}

impl Default for CutSettings {
    fn default() -> Self {
        Self {
            material: "medium_cardstock".into(),
            mat_size: Size::new(12.0, 12.0),
            cut_tool: ToolKind::Blade,
            score_tool: ToolKind::Scorer,
            paper_size: DEFAULT_PAPER,
            margin: DEFAULT_MARGIN,
            print_margin: DEFAULT_PRINT_MARGIN,
            scan_alignment: false,
            alignment_width: DEFAULT_ALIGNMENT_WIDTH,
            alignment_thickness: DEFAULT_ALIGNMENT_THICKNESS,
        }
    }
}

impl CutSettings {
    /// Area pieces may occupy: the paper inset by the margin.
    pub fn usable_area(&self) -> Rect {
        let m = self.margin.max(0.0);
        Rect::new(
            m,
            m,
            (self.paper_size.width - 2.0 * m).max(0.0),
            (self.paper_size.height - 2.0 * m).max(0.0),
        )
    }

    /// Applies `levels` in order (later levels win) on top of `self`.
    pub fn resolve(&self, levels: &[&CutSettingsOverride]) -> CutSettings {
        let mut out = self.clone();
        for level in levels {
            level.apply(&mut out);
        }
        out
    }
}

/// Cut settings at one level of the cascade; unset fields fall through.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct CutSettingsOverride {
    /// Material preset name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub material: Option<String>,
    /// Mat size.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub mat_size: Option<Size>,
    /// Tool for pieces with the cut action.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub cut_tool: Option<ToolKind>,
    /// Tool for pieces with the score action.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub score_tool: Option<ToolKind>,
    /// Paper size.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub paper_size: Option<Size>,
    /// Margin inside the paper's edge, inches.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub margin: Option<f64>,
    /// Edge of the paper left unprinted, inches.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub print_margin: Option<f64>,
    /// Print and scan alignment marks.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub scan_alignment: Option<bool>,
    /// Alignment mark width, inches.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub alignment_width: Option<f64>,
    /// Alignment mark line thickness, inches.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub alignment_thickness: Option<f64>,
}

impl CutSettingsOverride {
    /// Whether no field is set.
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    /// Overwrites the fields of `settings` that this level sets.
    pub fn apply(&self, settings: &mut CutSettings) {
        if let Some(v) = &self.material {
            settings.material.clone_from(v);
        }
        if let Some(v) = self.mat_size {
            settings.mat_size = v;
        }
        if let Some(v) = self.cut_tool {
            settings.cut_tool = v;
        }
        if let Some(v) = self.score_tool {
            settings.score_tool = v;
        }
        if let Some(v) = self.paper_size {
            settings.paper_size = v;
        }
        if let Some(v) = self.margin {
            settings.margin = v;
        }
        if let Some(v) = self.print_margin {
            settings.print_margin = v;
        }
        if let Some(v) = self.scan_alignment {
            settings.scan_alignment = v;
        }
        if let Some(v) = self.alignment_width {
            settings.alignment_width = v;
        }
        if let Some(v) = self.alignment_thickness {
            settings.alignment_thickness = v;
        }
    }
}

/// A material preset (`[materials.<key>]` in `materials.toml`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct MaterialPreset {
    /// Display name.
    pub name: String,
    /// Group in the material picker, e.g. "Cardstock".
    #[serde(rename = "type", default)]
    pub kind: String,
    /// Cutting force in grams-force. A quoted number is accepted too.
    #[serde(deserialize_with = "number_or_string")]
    pub force: f64,
}

/// Reads a number written either bare (`150`) or quoted (`"150"`).
fn number_or_string<'de, D: serde::Deserializer<'de>>(d: D) -> Result<f64, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Value {
        Number(f64),
        Text(String),
    }
    match Value::deserialize(d)? {
        Value::Number(n) => Ok(n),
        Value::Text(t) => t
            .trim()
            .parse()
            .map_err(|_| serde::de::Error::custom(format!("force {t:?} is not a number"))),
    }
}

impl MaterialPreset {
    /// The preset under `key` as the device layer's material.
    pub fn to_device(&self, key: &str) -> Material {
        Material {
            key: key.to_owned(),
            name: self.name.clone(),
            force: self.force,
        }
    }
}

/// All material presets (`materials.toml`), by key.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct MaterialLibrary {
    /// Presets by key, e.g. `light_cardstock`.
    #[serde(default)]
    pub materials: BTreeMap<String, MaterialPreset>,
}

impl MaterialLibrary {
    /// The bundled default presets.
    pub fn defaults() -> Self {
        toml::from_str(DEFAULT_MATERIALS).expect("bundled materials.toml parses")
    }

    /// Looks up a preset and its key. `id` is a key, or for settings and
    /// projects written before keys, a name: exact (ignoring case), else
    /// the first preset whose name starts with it followed by ` - ` or ` (`
    /// ("Medium Cardstock" finds "Medium Cardstock - 80 lb (216 gsm)").
    pub fn get(&self, id: &str) -> Option<(&str, &MaterialPreset)> {
        fn entry<'a>((k, m): (&'a String, &'a MaterialPreset)) -> (&'a str, &'a MaterialPreset) {
            (k.as_str(), m)
        }
        if let Some(found) = self.materials.get_key_value(id) {
            return Some(entry(found));
        }
        let id = id.trim().to_lowercase();
        let by_name = |test: &dyn Fn(&str) -> bool| {
            self.materials
                .iter()
                .find(|(_, m)| test(&m.name.to_lowercase()))
                .map(entry)
        };
        by_name(&|n| n == id).or_else(|| {
            by_name(&|n| {
                n.strip_prefix(id.as_str())
                    .is_some_and(|rest| rest.starts_with(" - ") || rest.starts_with(" ("))
            })
        })
    }
}

/// The device last connected to, whose connect form is filled in on startup.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct SavedDevice {
    /// Driver id.
    pub driver: String,
    /// Device id from the driver.
    pub id: String,
    /// The connect form's values, the session key among them, so the form
    /// is filled in next time. Kept in plain text in `settings.toml`.
    #[serde(default)]
    pub params: BTreeMap<String, String>,
}

/// App preferences (`settings.toml`).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(default)]
pub struct AppSettings {
    /// Default cut settings, the base of the cascade.
    pub cut_settings: CutSettings,
    /// Recently opened projects, most recent first.
    pub recent_files: Vec<String>,
    /// Last device connected to.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub last_device: Option<SavedDevice>,
    /// SVG import options.
    pub import: ImportSettings,
    /// Print alignment offset, inches: added to the correction found from
    /// the marks, to calibrate where the blade cuts relative to where the
    /// sensor sees.
    pub alignment_offset: Point,
    /// Where the printer puts each side of the sheet, corrected for.
    pub print_offsets: PrintOffsets,
}

/// Shifts applied to printed pages, inches, both as seen from the front of
/// the sheet (x right, y down), to cancel where a printer places each side.
/// E.g. a back that prints 4 mm right of the front: back `x = -0.157`.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(default)]
pub struct PrintOffsets {
    /// Shift of the front page.
    pub front: Point,
    /// Shift of the back page, as seen from the front.
    pub back: Point,
}

/// SVG import options (`[import]` in `settings.toml`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(default)]
pub struct ImportSettings {
    /// How far the art cut from a masked print reaches past the cut outline,
    /// inches.
    pub masked_bleed: f64,
    /// Patterns matched against element labels (or ids) to set actions.
    pub regexes: ImportRegexes,
}

impl Default for ImportSettings {
    fn default() -> Self {
        Self {
            masked_bleed: DEFAULT_MASKED_BLEED,
            regexes: ImportRegexes::default(),
        }
    }
}

/// Regular expressions matched, ignoring case, against each imported
/// element's label (or id). A blank pattern turns that rule off.
///
/// Side-specific print patterns are tried before `print`; the others in the
/// order score, draw, cut, guide, print.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(default)]
pub struct ImportRegexes {
    /// Cut with the cut tool.
    pub cut: String,
    /// Score with the score tool.
    pub score: String,
    /// Draw with the pen.
    pub draw: String,
    /// Guide only: shown, never cut.
    pub guide: String,
    /// Print on both sides.
    pub print: String,
    /// Print on the front only.
    pub print_front: String,
    /// Print on the back only.
    pub print_back: String,
    /// Groups placed on mats as one unit.
    pub attach: String,
    /// Elements left out of the import, with everything inside them.
    pub ignore: String,
    /// Masked prints: images cut up and attached to every cut shape they
    /// cover, instead of becoming pieces themselves.
    pub mask: String,
}

impl Default for ImportRegexes {
    fn default() -> Self {
        Self {
            cut: r"^\s*cut".into(),
            score: r"^\s*score|score\s*$".into(),
            draw: r"^\s*draw|draw\s*$".into(),
            guide: r"^\s*guide|guide\s*$".into(),
            print: r"^\s*print|print\s*$".into(),
            print_front: r"print[\s_-]*front|front[\s_-]*print".into(),
            print_back: r"print[\s_-]*back|back[\s_-]*print".into(),
            attach: r"^\s*(&|attach)".into(),
            ignore: r"^\s*#".into(),
            mask: "mask".into(),
        }
    }
}

impl AppSettings {
    /// The bundled default settings.
    pub fn defaults() -> Self {
        toml::from_str(DEFAULT_SETTINGS).expect("bundled settings.toml parses")
    }

    /// Moves `path` to the front of the recent-files list.
    pub fn add_recent(&mut self, path: &str) {
        self.recent_files.retain(|p| p != path);
        self.recent_files.insert(0, path.to_owned());
        self.recent_files.truncate(MAX_RECENT_FILES);
    }
}

/// The app's config directory, holding `settings.toml` and `materials.toml`.
#[derive(Debug, Clone)]
pub struct ConfigDir {
    dir: PathBuf,
}

impl ConfigDir {
    /// Uses `dir` as the config directory. Nothing is read until asked.
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self { dir: dir.into() }
    }

    /// Path of `settings.toml`.
    pub fn settings_path(&self) -> PathBuf {
        self.dir.join("settings.toml")
    }

    /// Path of `materials.toml`.
    pub fn materials_path(&self) -> PathBuf {
        self.dir.join("materials.toml")
    }

    /// Reads the app settings, writing the bundled defaults first if the file
    /// doesn't exist. Missing keys take their default values.
    ///
    /// # Errors
    ///
    /// [`FileError`] if the file can't be read, written or parsed.
    pub fn load_settings(&self) -> Result<AppSettings, FileError> {
        load_or_seed(&self.settings_path(), DEFAULT_SETTINGS)
    }

    /// Writes the app settings.
    ///
    /// # Errors
    ///
    /// [`FileError`] if the file can't be written.
    pub fn save_settings(&self, settings: &AppSettings) -> Result<(), FileError> {
        write_toml(&self.settings_path(), settings)
    }

    /// Reads the material presets, writing the bundled defaults first if the
    /// file doesn't exist.
    ///
    /// # Errors
    ///
    /// [`FileError`] if the file can't be read, written or parsed.
    ///
    /// A file in the old list format (`[[material]]`) is kept as
    /// `materials.old.toml` and replaced by the bundled presets.
    pub fn load_materials(&self) -> Result<MaterialLibrary, FileError> {
        let path = self.materials_path();
        if std::fs::read_to_string(&path).is_ok_and(|t| t.contains("[[material]]")) {
            let old = self.dir.join("materials.old.toml");
            std::fs::rename(&path, &old).map_err(|source| FileError::Io {
                path: old.clone(),
                source,
            })?;
        }
        load_or_seed(&path, DEFAULT_MATERIALS)
    }

    /// Writes the material presets.
    ///
    /// # Errors
    ///
    /// [`FileError`] if the file can't be written.
    pub fn save_materials(&self, materials: &MaterialLibrary) -> Result<(), FileError> {
        write_toml(&self.materials_path(), materials)
    }
}

fn load_or_seed<T: serde::de::DeserializeOwned>(
    path: &Path,
    default: &str,
) -> Result<T, FileError> {
    if !path.exists() {
        let dir = path.parent().unwrap_or(Path::new("."));
        std::fs::create_dir_all(dir).map_err(|source| FileError::Io {
            path: dir.to_owned(),
            source,
        })?;
        std::fs::write(path, default).map_err(|source| FileError::Io {
            path: path.to_owned(),
            source,
        })?;
    }
    read_toml(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bundled_defaults_parse() {
        let materials = MaterialLibrary::defaults();
        assert!(!materials.materials.is_empty());
        let settings = AppSettings::defaults();
        assert!(
            materials.get(&settings.cut_settings.material).is_some(),
            "default material must exist in the default library"
        );
    }

    #[test]
    fn cascade_later_levels_win() {
        let app = CutSettings::default();
        let project = CutSettingsOverride {
            material: Some("Vinyl".into()),
            cut_tool: Some(ToolKind::Pen),
            ..Default::default()
        };
        let layout = CutSettingsOverride::default();
        let mat = CutSettingsOverride {
            cut_tool: Some(ToolKind::Blade),
            mat_size: Some(Size::new(12.0, 24.0)),
            ..Default::default()
        };
        let resolved = app.resolve(&[&project, &layout, &mat]);
        assert_eq!(resolved.material, "Vinyl");
        assert_eq!(resolved.cut_tool, ToolKind::Blade);
        assert_eq!(resolved.mat_size, Size::new(12.0, 24.0));
        assert_eq!(resolved.score_tool, ToolKind::Scorer);
        assert!(layout.is_empty() && !mat.is_empty());
    }

    #[test]
    fn materials_are_keyed() {
        let text = r#"
            [materials.light_cardstock]
            name = "Light Cardstock - 65 lb (176 gsm)"
            type = "Cardstock"
            force = 150

            [materials.bengaline]
            name = "Bengaline"
            type = "Fabric"
            force = "1200"
        "#;
        let lib: MaterialLibrary = toml::from_str(text).unwrap();
        let (key, card) = lib.get("light_cardstock").unwrap();
        assert_eq!(
            (key, card.force, card.kind.as_str()),
            ("light_cardstock", 150.0, "Cardstock")
        );
        assert_eq!(lib.get("bengaline").unwrap().1.force, 1200.0);
        // Names from before keys still resolve.
        assert_eq!(lib.get("Light Cardstock").unwrap().0, "light_cardstock");
        assert_eq!(lib.get("BENGALINE").unwrap().0, "bengaline");
        assert!(lib.get("Light").is_none());
        let device = card.to_device(key);
        assert_eq!(
            (device.key.as_str(), device.force),
            ("light_cardstock", 150.0)
        );
    }

    #[test]
    fn old_materials_files_are_replaced() {
        let tmp = tempfile::tempdir().unwrap();
        let config = ConfigDir::new(tmp.path());
        std::fs::write(
            config.materials_path(),
            "[[material]]\nname = \"Felt\"\nforce = 400\n",
        )
        .unwrap();
        assert_eq!(
            config.load_materials().unwrap(),
            MaterialLibrary::defaults()
        );
        assert!(tmp.path().join("materials.old.toml").exists());
    }

    #[test]
    fn bundled_materials_load() {
        let lib = MaterialLibrary::defaults();
        let force = |k: &str| lib.get(k).unwrap().1.force;
        assert_eq!(force("copy_paper"), 100.0);
        assert_eq!(force("light_cardstock"), 200.0);
        assert_eq!(force("medium_cardstock"), 300.0);
        assert_eq!(force("heavy_cardstock"), 300.0);
    }

    #[test]
    fn print_margin_defaults_and_cascades() {
        // Settings saved before it existed get the default.
        let old: CutSettings = toml::from_str("margin = 0.5").unwrap();
        assert_eq!((old.margin, old.print_margin), (0.5, 0.25));
        let level = CutSettingsOverride {
            print_margin: Some(0.2),
            ..Default::default()
        };
        let set = old.resolve(&[&level]);
        assert_eq!((set.margin, set.print_margin), (0.5, 0.2));
        assert_eq!(set.usable_area(), old.usable_area());
    }

    #[test]
    fn partial_settings_fill_defaults() {
        let settings: AppSettings = toml::from_str(
            r#"
            [cut_settings]
            material = "Vinyl"
            "#,
        )
        .unwrap();
        assert_eq!(settings.cut_settings.material, "Vinyl");
        assert_eq!(settings.cut_settings.cut_tool, ToolKind::Blade);
        assert!(settings.recent_files.is_empty());
        assert_eq!(settings.last_device, None);
        assert_eq!(settings.import, ImportSettings::default());
        assert_eq!(AppSettings::defaults().import, ImportSettings::default());
    }

    #[test]
    fn recent_files_dedupe_and_cap() {
        let mut s = AppSettings::default();
        for i in 0..12 {
            s.add_recent(&format!("{i}.lcut"));
        }
        s.add_recent("5.lcut");
        assert_eq!(s.recent_files.len(), MAX_RECENT_FILES);
        assert_eq!(s.recent_files[0], "5.lcut");
        assert_eq!(s.recent_files[1], "11.lcut");
        assert_eq!(s.recent_files.iter().filter(|p| *p == "5.lcut").count(), 1);
    }

    #[test]
    fn config_dir_seeds_and_round_trips() {
        let tmp = tempfile::tempdir().unwrap();
        let config = ConfigDir::new(tmp.path().join("LatticeCut"));

        let settings = config.load_settings().unwrap();
        assert_eq!(settings, AppSettings::defaults());
        assert!(config.settings_path().exists());
        let materials = config.load_materials().unwrap();
        assert_eq!(materials, MaterialLibrary::defaults());

        let mut settings = settings;
        settings.add_recent("C:/projects/box.lcut");
        settings.last_device = Some(SavedDevice {
            driver: "sim".into(),
            id: "sim-0".into(),
            params: BTreeMap::from([("key".into(), "00ff".into())]),
        });
        config.save_settings(&settings).unwrap();
        assert_eq!(config.load_settings().unwrap(), settings);

        let mut materials = materials;
        materials
            .materials
            .get_mut("medium_cardstock")
            .unwrap()
            .force = 999.0;
        config.save_materials(&materials).unwrap();
        assert_eq!(config.load_materials().unwrap(), materials);
    }

    #[test]
    fn config_dir_reports_bad_toml() {
        let tmp = tempfile::tempdir().unwrap();
        let config = ConfigDir::new(tmp.path());
        std::fs::write(config.settings_path(), "cut_settings = 5").unwrap();
        assert!(matches!(config.load_settings(), Err(FileError::Parse(_))));
    }
}
