//! Project file and import commands. The frontend owns the open project and
//! passes it in whole; these commands do the file work in Rust.

use std::path::Path;

use latticecut_core::{
    build_job as build, import_svg_with as read_svg, AppSettings, CutSettings, ImportReport,
    ImportSettings, LabelRules, MaterialLibrary, PrintOffsets, Project,
};
use latticecut_device::{CutJob, LogLevel};
use serde::Serialize;
use tauri::{AppHandle, Manager, State};
use ts_rs::TS;

use crate::log;
use crate::state::AppState;

/// Result of importing an SVG into a project.
#[derive(Debug, Serialize, TS)]
#[ts(export)]
pub struct ImportResponse {
    /// The project with the import added.
    pub project: Project,
    /// What the import did.
    pub report: ImportReport,
}

/// Creates an empty project.
#[tauri::command]
pub async fn new_project() -> Project {
    Project::new()
}

/// Current app settings.
#[tauri::command]
pub async fn get_settings(state: State<'_, AppState>) -> Result<AppSettings, String> {
    Ok(state.settings())
}

/// The bundled default app settings, for resetting preferences.
#[tauri::command]
pub async fn default_settings() -> AppSettings {
    AppSettings::defaults()
}

/// Replaces the import options (Edit > Preferences) and saves them.
///
/// # Errors
///
/// A readable message if a pattern is not a valid regular expression, the
/// masked bleed is not within 0 to 1 in, or the settings file can't be written.
#[tauri::command]
pub async fn set_import_settings(
    state: State<'_, AppState>,
    import: ImportSettings,
) -> Result<AppSettings, String> {
    LabelRules::new(&import.regexes).map_err(|e| e.to_string())?;
    if !(0.0..=1.0).contains(&import.masked_bleed) {
        return Err("the masked bleed must be from 0 to 1 in".into());
    }
    state.set_import_settings(import)
}

/// Replaces the default cut settings (Edit > Preferences) and saves them.
#[tauri::command]
pub async fn set_cut_settings(
    state: State<'_, AppState>,
    cut_settings: CutSettings,
) -> Result<AppSettings, String> {
    state.set_cut_settings(cut_settings)
}

/// Empties the recent-files list.
#[tauri::command]
pub async fn clear_recent_files(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<AppSettings, String> {
    state.clear_recent(&app)
}

/// Material presets.
#[tauri::command]
pub async fn get_materials(state: State<'_, AppState>) -> Result<MaterialLibrary, String> {
    Ok(state.materials().clone())
}

/// Reads a project file and adds it to the recent files.
#[tauri::command]
pub async fn open_project(
    app: AppHandle,
    state: State<'_, AppState>,
    path: String,
) -> Result<Project, String> {
    let project = Project::load(Path::new(&path)).map_err(|e| {
        log::log(&app, LogLevel::Error, &format!("couldn't open {path}: {e}"));
        e.to_string()
    })?;
    log::log(&app, LogLevel::Info, &format!("opened {path}"));
    state.remember_recent(&app, &path);
    Ok(project)
}

/// Writes a project file after checking its references, and adds it to the
/// recent files.
#[tauri::command]
pub async fn save_project(
    app: AppHandle,
    state: State<'_, AppState>,
    path: String,
    project: Project,
) -> Result<(), String> {
    project
        .validate()
        .map_err(|e| format!("invalid project: {e}"))?;
    project.save(Path::new(&path)).map_err(|e| {
        log::log(&app, LogLevel::Error, &format!("couldn't save {path}: {e}"));
        e.to_string()
    })?;
    log::log(&app, LogLevel::Info, &format!("saved {path}"));
    state.remember_recent(&app, &path);
    Ok(())
}

/// Builds the cut job for one mat, using the app settings and material
/// presets for anything the project doesn't set.
#[tauri::command]
pub async fn build_job(
    state: State<'_, AppState>,
    project: Project,
    layout_id: String,
    mat_id: String,
) -> Result<CutJob, String> {
    let settings = state.settings();
    let mut job = build(
        &project,
        &layout_id,
        &mat_id,
        &settings.cut_settings,
        state.materials(),
    )
    .map_err(|e| e.to_string())?;
    if let Some(alignment) = &mut job.alignment {
        alignment.offset = settings.alignment_offset;
    }
    Ok(job)
}

/// Replaces the printed-page offsets (Edit > Preferences) and saves them.
///
/// # Errors
///
/// A readable message if an offset is not finite or over an inch, or the
/// settings file can't be written.
#[tauri::command]
pub async fn set_print_offsets(
    state: State<'_, AppState>,
    offsets: PrintOffsets,
) -> Result<AppSettings, String> {
    let ok = |p: latticecut_device::Point| {
        p.x.is_finite() && p.y.is_finite() && p.x.abs() <= 1.0 && p.y.abs() <= 1.0
    };
    if !ok(offsets.front) || !ok(offsets.back) {
        return Err("print offsets must be within ±1 in".into());
    }
    state.set_print_offsets(offsets)
}

/// Replaces the print alignment offset (Edit > Preferences) and saves it.
///
/// # Errors
///
/// A readable message if an offset is not finite or over half an inch, or
/// the settings file can't be written.
#[tauri::command]
pub async fn set_alignment_offset(
    state: State<'_, AppState>,
    offset: latticecut_device::Point,
) -> Result<AppSettings, String> {
    if !(offset.x.is_finite() && offset.y.is_finite())
        || offset.x.abs() > 0.5
        || offset.y.abs() > 0.5
    {
        return Err("the print alignment offset must be within ±0.5 in".into());
    }
    state.set_alignment_offset(offset)
}

/// Imports the SVG at `path` into `project` as a new top-level group. The
/// pieces are left unplaced.
#[tauri::command]
pub async fn import_svg(
    app: AppHandle,
    path: String,
    mut project: Project,
) -> Result<ImportResponse, String> {
    let path = Path::new(&path);
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    log::log(
        &app,
        LogLevel::Info,
        &format!("importing {}", path.display()),
    );
    let name = path
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "Import".into());
    import(&app, &mut project, &text, &name, path.parent())
}

/// Imports SVG `text` (e.g. from a file dropped on the window) into
/// `project` as a new top-level group named `name`.
///
/// A dropped file's folder isn't known, so relative image links resolve
/// against the folder of the project file at `project_path`, if saved.
#[tauri::command]
pub async fn import_svg_text(
    app: AppHandle,
    name: String,
    text: String,
    mut project: Project,
    project_path: Option<String>,
) -> Result<ImportResponse, String> {
    let base = project_path
        .as_deref()
        .map(Path::new)
        .and_then(Path::parent);
    log::log(
        &app,
        LogLevel::Info,
        &format!("importing dropped file {name}.svg"),
    );
    import(&app, &mut project, &text, &name, base)
}

fn import(
    app: &AppHandle,
    project: &mut Project,
    text: &str,
    name: &str,
    base_dir: Option<&Path>,
) -> Result<ImportResponse, String> {
    let options = app.state::<AppState>().settings().import;
    let rules = LabelRules::new(&options.regexes).map_err(|e| e.to_string())?;
    let imported = read_svg(text, name, base_dir, &rules, options.masked_bleed).map_err(|e| {
        log::log(
            app,
            LogLevel::Error,
            &format!("couldn't import {name}: {e}"),
        );
        e.to_string()
    })?;
    let report = project.add_import(imported);
    log::log(
        app,
        LogLevel::Info,
        &format!("imported {name}: {} piece(s)", report.pieces),
    );
    for w in &report.warnings {
        log::log(app, LogLevel::Warn, &format!("import {name}: {w}"));
    }
    Ok(ImportResponse {
        project: project.clone(),
        report,
    })
}
