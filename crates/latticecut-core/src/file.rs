//! Reading and writing project (`.lcut`, JSON) and config (TOML) files.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use serde::de::DeserializeOwned;
use serde::Serialize;
use thiserror::Error;

use crate::project::{Node, PieceImage, Project, FORMAT, SCHEMA_VERSION};

/// File extension of project files, without the dot.
pub const PROJECT_EXTENSION: &str = "lcut";

/// Errors reading or writing files.
#[derive(Debug, Error)]
pub enum FileError {
    /// The file could not be read or written.
    #[error("{}: {source}", path.display())]
    Io {
        /// File involved.
        path: PathBuf,
        /// Underlying error.
        #[source]
        source: std::io::Error,
    },
    /// The contents are not valid JSON/TOML for the expected type.
    #[error("{0}")]
    Parse(String),
    /// The JSON is not a LatticeCut project.
    #[error("not a LatticeCut project")]
    WrongFormat,
    /// The project was written by a newer version of the app.
    #[error(
        "project uses schema version {found}; this version of LatticeCut \
         reads up to {supported}"
    )]
    UnsupportedVersion {
        /// Version in the file.
        found: u64,
        /// Newest version this build reads.
        supported: u32,
    },
    /// The project's internal references are inconsistent.
    #[error("invalid project: {0}")]
    Invalid(String),
}

impl FileError {
    fn io(path: &Path, source: std::io::Error) -> Self {
        Self::Io {
            path: path.to_owned(),
            source,
        }
    }
}

impl Project {
    /// Parses a project from JSON and checks it.
    ///
    /// # Errors
    ///
    /// [`FileError::WrongFormat`] or [`FileError::UnsupportedVersion`] if the
    /// header doesn't match, [`FileError::Parse`] for malformed content and
    /// [`FileError::Invalid`] for broken references.
    pub fn from_json(text: &str) -> Result<Project, FileError> {
        let value: serde_json::Value =
            serde_json::from_str(strip_bom(text)).map_err(|e| FileError::Parse(e.to_string()))?;
        // Check the header first, so a newer file reports its version rather
        // than whatever field it fails to parse.
        if value.get("format").and_then(|f| f.as_str()) != Some(FORMAT) {
            return Err(FileError::WrongFormat);
        }
        let version = value
            .get("schema_version")
            .and_then(|v| v.as_u64())
            .ok_or_else(|| FileError::Parse("missing schema_version".into()))?;
        if version > u64::from(SCHEMA_VERSION) {
            return Err(FileError::UnsupportedVersion {
                found: version,
                supported: SCHEMA_VERSION,
            });
        }
        let mut value = value;
        migrate_mat_margins(&mut value);
        if let Some(nodes) = value.get_mut("nodes") {
            migrate_piece_fill(nodes);
        }
        let project: Project =
            serde_json::from_value(value).map_err(|e| FileError::Parse(e.to_string()))?;
        project.validate().map_err(FileError::Invalid)?;
        Ok(project)
    }

    /// Serializes the project as pretty-printed JSON, stamped with the current
    /// schema version.
    pub fn to_json(&self) -> String {
        let mut project = self.clone();
        project.format = FORMAT.into();
        project.schema_version = SCHEMA_VERSION;
        serde_json::to_string_pretty(&project).expect("project serializes") + "\n"
    }

    /// Reads a project file.
    ///
    /// # Errors
    ///
    /// [`FileError::Io`] if the file can't be read, otherwise as
    /// [`Project::from_json`].
    ///
    /// Linked images stored relative to the file are resolved against its
    /// folder.
    pub fn load(path: &Path) -> Result<Project, FileError> {
        let text = fs::read_to_string(path).map_err(|e| FileError::io(path, e))?;
        let mut project = Project::from_json(&text)?;
        if let Some(dir) = path.parent() {
            project.for_each_image(&mut |image| {
                if let Some(linked) = linked_path(image).filter(|p| p.is_relative()) {
                    // Rebuild with native separators.
                    let native: PathBuf = linked.iter().collect();
                    image.href = dir.join(native).to_string_lossy().into_owned();
                }
            });
        }
        Ok(project)
    }

    /// Writes the project file atomically: a crash mid-save leaves the old
    /// file intact.
    ///
    /// # Errors
    ///
    /// [`FileError::Io`] if the file can't be written.
    ///
    /// Linked images inside the file's folder are stored relative to it, so
    /// the folder can be moved as a whole.
    pub fn save(&self, path: &Path) -> Result<(), FileError> {
        let mut project = self.clone();
        if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
            project.for_each_image(&mut |image| {
                let relative = linked_path(image).and_then(|p| {
                    p.strip_prefix(dir)
                        .ok()
                        .map(|r| r.to_string_lossy().replace('\\', "/"))
                });
                if let Some(relative) = relative {
                    image.href = relative;
                }
            });
        }
        write_atomic(path, &project.to_json())
    }

    fn for_each_image(&mut self, f: &mut impl FnMut(&mut PieceImage)) {
        fn visit(nodes: &mut [Node], f: &mut impl FnMut(&mut PieceImage)) {
            for node in nodes {
                match node {
                    Node::Group(g) => visit(&mut g.children, f),
                    Node::Piece(p) => {
                        if let Some(image) = p.image.as_mut() {
                            f(image);
                        }
                    }
                }
            }
        }
        visit(&mut self.nodes, f);
    }
}

/// The file a linked image points at; `None` for embedded (`data:`) images.
fn linked_path(image: &PieceImage) -> Option<PathBuf> {
    (!image.href.starts_with("data:")).then(|| PathBuf::from(&image.href))
}

/// Reads a TOML file into `T`.
///
/// # Errors
///
/// [`FileError::Io`] or [`FileError::Parse`].
pub fn read_toml<T: DeserializeOwned>(path: &Path) -> Result<T, FileError> {
    let text = fs::read_to_string(path).map_err(|e| FileError::io(path, e))?;
    toml::from_str(strip_bom(&text))
        .map_err(|e| FileError::Parse(format!("{}: {e}", path.display())))
}

/// Drops a leading UTF-8 byte-order mark, which some editors (e.g. Notepad)
/// add and the JSON and TOML parsers reject.
/// Files written before margins and paper sizes joined the cut settings
/// store `margin` and `paper_size` on each mat; move them into the mat's cut
/// settings.
fn migrate_mat_margins(value: &mut serde_json::Value) {
    let Some(layouts) = value.get_mut("layouts").and_then(|l| l.as_array_mut()) else {
        return;
    };
    for layout in layouts {
        let Some(mats) = layout.get_mut("mats").and_then(|m| m.as_array_mut()) else {
            continue;
        };
        for mat in mats.iter_mut().filter_map(|m| m.as_object_mut()) {
            for key in ["margin", "paper_size"] {
                let Some(old) = mat.remove(key) else {
                    continue;
                };
                let cs = mat
                    .entry("cut_settings")
                    .or_insert_with(|| serde_json::json!({}));
                if let Some(cs) = cs.as_object_mut() {
                    cs.entry(key).or_insert(old);
                }
            }
        }
    }
}

/// Files written before pieces had one color store an optional `fill` color
/// on each piece besides `color`; drop it, keeping `color`, and mark the
/// pieces that had a fill as `filled`.
fn migrate_piece_fill(nodes: &mut serde_json::Value) {
    let Some(nodes) = nodes.as_array_mut() else {
        return;
    };
    for node in nodes.iter_mut().filter_map(|n| n.as_object_mut()) {
        if let Some(children) = node.get_mut("children") {
            migrate_piece_fill(children);
        }
        if let Some(fill) = node.remove("fill") {
            node.entry("filled")
                .or_insert(serde_json::Value::Bool(!fill.is_null()));
        }
    }
}

fn strip_bom(text: &str) -> &str {
    text.strip_prefix('\u{feff}').unwrap_or(text)
}

/// Writes `value` to a TOML file atomically.
///
/// # Errors
///
/// [`FileError::Io`] or [`FileError::Parse`] if `value` has no TOML form.
pub fn write_toml<T: Serialize>(path: &Path, value: &T) -> Result<(), FileError> {
    let text = toml::to_string_pretty(value).map_err(|e| FileError::Parse(e.to_string()))?;
    write_atomic(path, &text)
}

/// Writes `contents` to a temporary file next to `path`, then renames it over
/// `path`.
fn write_atomic(path: &Path, contents: &str) -> Result<(), FileError> {
    let dir = match path.parent() {
        Some(d) if !d.as_os_str().is_empty() => d,
        _ => Path::new("."),
    };
    fs::create_dir_all(dir).map_err(|e| FileError::io(dir, e))?;
    let mut tmp = tempfile::NamedTempFile::new_in(dir).map_err(|e| FileError::io(dir, e))?;
    tmp.write_all(contents.as_bytes())
        .and_then(|()| tmp.as_file().sync_all())
        .map_err(|e| FileError::io(tmp.path(), e))?;
    tmp.persist(path)
        .map_err(|e| FileError::io(path, e.error))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::project::tests::sample;

    #[test]
    fn old_mat_margins_and_paper_move_into_cut_settings() {
        let text = r##"{
            "format": "latticecut",
            "schema_version": 1,
            "nodes": [{"kind": "piece", "id": "p", "name": "p", "path": "M0 0 L1 1"}],
            "layouts": [{"id": "l", "name": "L", "mats": [
                {"id": "a", "name": "A", "margin": 0.5, "paper_size": {"width": 8.5, "height": 11}},
                {"id": "b", "name": "B", "margin": 0.5, "cut_settings": {"margin": 0.125}}
            ]}]
        }"##;
        let project = Project::from_json(text).unwrap();
        let mats = &project.layouts[0].mats;
        assert_eq!(mats[0].cut_settings.margin, Some(0.5));
        assert_eq!(
            mats[0].cut_settings.paper_size,
            Some(latticecut_device::Size::new(8.5, 11.0))
        );
        assert_eq!(mats[1].cut_settings.margin, Some(0.125));
    }

    #[test]
    fn old_piece_fill_is_dropped_for_one_color() {
        let text = r##"{
            "format": "latticecut",
            "schema_version": 1,
            "nodes": [
                {"kind": "piece", "id": "a", "name": "a", "path": "M0 0 L1 1",
                 "color": "#ff0000", "fill": "#0000ff"},
                {"kind": "group", "id": "g", "name": "g", "children": [
                    {"kind": "piece", "id": "b", "name": "b", "path": "M0 0 L1 1",
                     "color": "#00ff00", "fill": null}
                ]}
            ]
        }"##;
        let project = Project::from_json(text).unwrap();
        let a = project.nodes[0].as_piece().unwrap();
        assert_eq!(a.color, crate::Color::rgb(255, 0, 0));
        assert!(a.filled);
        let b = project.nodes[1].children()[0].as_piece().unwrap();
        assert_eq!(b.color, crate::Color::rgb(0, 255, 0));
        assert!(!b.filled);
        let saved: serde_json::Value = serde_json::from_str(&project.to_json()).unwrap();
        assert!(saved["nodes"][0].get("fill").is_none());
        assert_eq!(saved["nodes"][0]["filled"], true);
    }

    #[test]
    fn json_round_trip() {
        let project = sample();
        let text = project.to_json();
        assert_eq!(Project::from_json(&text).unwrap(), project);
    }

    #[test]
    fn json_shape_is_stable() {
        let text = sample().to_json();
        let v: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert_eq!(v["format"], "latticecut");
        assert_eq!(v["schema_version"], 1);
        assert_eq!(v["nodes"][0]["kind"], "group");
        assert_eq!(v["nodes"][0]["children"][0]["kind"], "piece");
        assert_eq!(v["nodes"][0]["children"][0]["color"], "#ff0000");
        assert_eq!(v["nodes"][0]["children"][0]["action"], "cut");
        assert_eq!(
            v["layouts"][0]["mats"][1]["cut_settings"]["cut_tool"],
            "pen"
        );
        // Unset overrides are left out rather than written as null.
        assert!(v["layouts"][0]["mats"][0]["cut_settings"]
            .as_object()
            .unwrap()
            .is_empty());
    }

    #[test]
    fn minimal_file_fills_defaults() {
        let text = r##"{
            "format": "latticecut",
            "schema_version": 1,
            "nodes": [{"kind": "piece", "id": "p", "name": "p", "path": "M0 0 L1 1"}],
            "layouts": [{"id": "l", "name": "L", "mats": [{"id": "m", "name": "M"}]}]
        }"##;
        let project = Project::from_json(text).unwrap();
        let piece = project.nodes[0].as_piece().unwrap();
        assert_eq!(piece.color, crate::Color::BLACK);
        assert_eq!(piece.canvas_transform, crate::Transform::IDENTITY);
        let mat = &project.layouts[0].mats[0];
        assert_eq!(mat.cut_settings.margin, None);
        assert_eq!(mat.cut_settings.paper_size, None);
    }

    #[test]
    fn rejects_other_formats_and_newer_versions() {
        assert!(matches!(
            Project::from_json(r#"{"format": "svg"}"#),
            Err(FileError::WrongFormat)
        ));
        assert!(matches!(
            Project::from_json(r#"{"format": "latticecut", "schema_version": 2, "nodes": 5}"#),
            Err(FileError::UnsupportedVersion { found: 2, .. })
        ));
        assert!(matches!(
            Project::from_json("not json"),
            Err(FileError::Parse(_))
        ));
        assert!(matches!(
            Project::from_json(r#"{"format": "latticecut", "schema_version": 1, "nodes": 5}"#),
            Err(FileError::Parse(_))
        ));
    }

    #[test]
    fn save_and_load_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("nested").join("box.lcut");
        let project = sample();
        project.save(&path).unwrap();
        assert_eq!(Project::load(&path).unwrap(), project);

        // Saving again replaces the file.
        let mut changed = project.clone();
        changed.layouts[0].mats[0].completed = true;
        changed.save(&path).unwrap();
        assert!(Project::load(&path).unwrap().layouts[0].mats[0].completed);
    }

    #[test]
    fn linked_images_are_stored_relative_to_the_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("box.lcut");
        let linked = dir.path().join("art").join("sticker.png");
        let mut project = sample();
        let href = linked.to_string_lossy().into_owned();
        // Give the first piece a linked image.
        fn first_piece(nodes: &mut [Node]) -> Option<&mut crate::project::Piece> {
            nodes.iter_mut().find_map(|n| match n {
                Node::Piece(p) => Some(p),
                Node::Group(g) => first_piece(&mut g.children),
            })
        }
        first_piece(&mut project.nodes).unwrap().image = Some(PieceImage {
            href,
            width: 1.0,
            height: 1.0,
            matrix: [1.0, 0.0, 0.0, 1.0, 0.0, 0.0],
        });
        project.save(&path).unwrap();
        assert!(fs::read_to_string(&path)
            .unwrap()
            .contains(r#""href": "art/sticker.png""#));
        assert_eq!(Project::load(&path).unwrap(), project);

        // Moving the folder keeps the link.
        let moved = tempfile::tempdir().unwrap();
        let moved_path = moved.path().join("box.lcut");
        fs::copy(&path, &moved_path).unwrap();
        let loaded = Project::load(&moved_path).unwrap();
        let href = &loaded.pieces()[0].image.as_ref().unwrap().href;
        assert_eq!(Path::new(href), moved.path().join("art/sticker.png"));
    }

    #[test]
    fn files_with_a_byte_order_mark_load() {
        let project = sample();
        assert_eq!(
            Project::from_json(&format!("\u{feff}{}", project.to_json())).unwrap(),
            project
        );

        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.toml");
        std::fs::write(&path, "\u{feff}recent_files = []\n").unwrap();
        let settings: crate::AppSettings = read_toml(&path).unwrap();
        assert!(settings.recent_files.is_empty());
    }

    #[test]
    fn load_reports_missing_file() {
        let err = Project::load(Path::new("does/not/exist.lcut")).unwrap_err();
        assert!(matches!(err, FileError::Io { .. }));
    }
}
