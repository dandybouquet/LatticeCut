//! The native menu bar. Menu clicks are forwarded to the frontend as a
//! `menu` event; the frontend owns the document and does the work.

use serde::Serialize;
use tauri::menu::{
    IsMenuItem, Menu, MenuBuilder, MenuEvent, MenuItem, MenuItemBuilder, Submenu, SubmenuBuilder,
};
use tauri::{AppHandle, Emitter, Manager, Runtime};
use ts_rs::TS;

use crate::state::AppState;

/// Payload of the `menu` event.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct MenuAction {
    /// Item id: a File menu item (`new`, `open`, `open_recent`, `save`,
    /// `save_as`, `import_svg`, `exit`...) or an editor command the frontend
    /// also runs from the keyboard (`undo`, `group`, `toggle_grid`, `docs`...).
    pub id: String,
    /// File path, for `open_recent`.
    pub path: Option<String>,
}

const RECENT_PREFIX: &str = "recent:";
const FILE_MENU_ID: &str = "menu:file";
const RECENT_MENU_ID: &str = "menu:open_recent";

/// The items of File > Open Recent.
fn recent_items<R: Runtime>(
    app: &AppHandle<R>,
    recent: &[String],
) -> tauri::Result<Vec<MenuItem<R>>> {
    if recent.is_empty() {
        return Ok(vec![MenuItemBuilder::with_id(
            "recent:none",
            "No recent files",
        )
        .enabled(false)
        .build(app)?]);
    }
    recent
        .iter()
        .enumerate()
        .map(|(i, path)| MenuItemBuilder::with_id(format!("{RECENT_PREFIX}{i}"), path).build(app))
        .collect()
}

/// Builds the menu bar, listing `recent` under File > Open Recent.
pub fn build<R: Runtime>(app: &AppHandle<R>, recent: &[String]) -> tauri::Result<Menu<R>> {
    let item = |id: &str, text: &str, accel: Option<&str>| {
        let mut b = MenuItemBuilder::with_id(id, text);
        if let Some(a) = accel {
            b = b.accelerator(a);
        }
        b.build(app)
    };

    let mut recent_menu = SubmenuBuilder::with_id(app, RECENT_MENU_ID, "Open Recent");
    for it in recent_items(app, recent)? {
        recent_menu = recent_menu.item(&it);
    }

    let file = SubmenuBuilder::with_id(app, FILE_MENU_ID, "File")
        .item(&item("new", "New", Some("CmdOrCtrl+N"))?)
        .item(&item("open", "Open…", Some("CmdOrCtrl+O"))?)
        .item(&recent_menu.build()?)
        .separator()
        .item(&item("save", "Save", Some("CmdOrCtrl+S"))?)
        .item(&item("save_as", "Save As…", Some("CmdOrCtrl+Shift+S"))?)
        .separator()
        .item(&item("import_svg", "Import SVG…", Some("CmdOrCtrl+I"))?)
        .item(&item("load_demo", "Load Demo Project", None)?)
        .separator()
        .item(&item("properties", "Properties…	F4", None)?)
        .separator()
        .item(&item("exit", "Exit", None)?)
        .build()?;

    // Shortcuts below are handled by the frontend, so text fields keep their
    // own undo and keys aren't run twice; the menu only shows them.
    let edit = SubmenuBuilder::new(app, "Edit")
        .item(&item("undo", "Undo	Ctrl+Z", None)?)
        .item(&item("redo", "Redo	Ctrl+Y", None)?)
        .separator()
        .item(&item("cut", "Cut	Ctrl+X", None)?)
        .item(&item("copy", "Copy	Ctrl+C", None)?)
        .item(&item("paste", "Paste	Ctrl+V", None)?)
        .item(&item("duplicate", "Duplicate	Ctrl+D", None)?)
        .item(&item("delete", "Delete	Del", None)?)
        .item(&item("rename", "Rename	F2", None)?)
        .separator()
        .item(&item("select_all", "Select All	Ctrl+A", None)?)
        .item(&item("deselect", "Deselect	Esc", None)?)
        .separator()
        .item(&item("preferences", "Preferences…", Some("CmdOrCtrl+,"))?)
        .build()?;

    let align = SubmenuBuilder::new(app, "Align")
        .item(&item("align_left", "Left", None)?)
        .item(&item("align_hcenter", "Centers Horizontally", None)?)
        .item(&item("align_right", "Right", None)?)
        .separator()
        .item(&item("align_top", "Top", None)?)
        .item(&item("align_vcenter", "Centers Vertically", None)?)
        .item(&item("align_bottom", "Bottom", None)?)
        .separator()
        .item(&item("distribute_x", "Distribute Horizontally", None)?)
        .item(&item("distribute_y", "Distribute Vertically", None)?)
        .build()?;
    let object = SubmenuBuilder::new(app, "Object")
        .item(&item("group", "Group	Ctrl+G", None)?)
        .item(&item("ungroup", "Ungroup	Ctrl+Shift+G", None)?)
        .item(&item("attach", "Attach	Alt+A", None)?)
        .separator()
        .item(&align)
        .separator()
        .item(&item("flip_h", "Flip Horizontally	H", None)?)
        .item(&item("flip_v", "Flip Vertically	V", None)?)
        .item(&item(
            "rotate_ccw",
            "Rotate 90° Counter-clockwise	Ctrl+[",
            None,
        )?)
        .item(&item("rotate_cw", "Rotate 90° Clockwise	Ctrl+]", None)?)
        .separator()
        .item(&item("lock_ratio", "Keep Proportions	L", None)?)
        .build()?;

    let view = SubmenuBuilder::new(app, "View")
        .item(&item("view_canvas", "Canvas", None)?)
        .item(&item("view_layout", "Layout", None)?)
        .item(&item("view_print", "Print", None)?)
        .item(&item("view_cut", "Cut", None)?)
        .item(&item("view_next", "Next View	Ctrl+Tab", None)?)
        .separator()
        .item(&item("zoom_in", "Zoom In	Ctrl+=", None)?)
        .item(&item("zoom_out", "Zoom Out	Ctrl+-", None)?)
        .item(&item("fit", "Fit to View	Home", None)?)
        .separator()
        .item(&item("toggle_grid", "Grid	G", None)?)
        .item(&item("toggle_snap_grid", "Snap to Grid", None)?)
        .item(&item("toggle_snap_objects", "Snap to Objects", None)?)
        .item(&item("toggle_rulers", "Rulers	Ctrl+R", None)?)
        .item(&item("toggle_wireframe", "Wireframe	W", None)?)
        .item(&item("toggle_fill", "Show Fill	F", None)?)
        .item(&item("toggle_back", "Show Back (Layout)	B", None)?)
        .separator()
        .item(&item("reload_images", "Reload Linked Images	Alt+R", None)?)
        .build()?;

    let help = SubmenuBuilder::new(app, "Help")
        .item(&item("docs", "Documentation	F1", None)?)
        .item(&item("welcome", "Welcome Screen	F5", None)?)
        .separator()
        .item(&item("about", "About LatticeCut", None)?)
        .build()?;

    MenuBuilder::new(app)
        .item(&file)
        .item(&edit)
        .item(&object)
        .item(&view)
        .item(&help)
        .build()
}

/// Updates File > Open Recent after the recent-files list changed.
///
/// The submenu's items are swapped in place: replacing the whole menu bar with
/// `set_menu` makes it flash on Windows. Falls back to a rebuild if the
/// submenu can't be found.
pub fn refresh<R: Runtime>(app: &AppHandle<R>, recent: &[String]) {
    let updated = recent_submenu(app).is_some_and(|sub| replace_items(app, &sub, recent).is_ok());
    if !updated {
        if let Ok(menu) = build(app, recent) {
            let _ = app.set_menu(menu);
        }
    }
}

fn recent_submenu<R: Runtime>(app: &AppHandle<R>) -> Option<Submenu<R>> {
    let file = app.menu()?.get(FILE_MENU_ID)?.as_submenu()?.clone();
    file.get(RECENT_MENU_ID)?.as_submenu().cloned()
}

fn replace_items<R: Runtime>(
    app: &AppHandle<R>,
    sub: &Submenu<R>,
    recent: &[String],
) -> tauri::Result<()> {
    while sub.remove_at(0)?.is_some() {}
    for it in recent_items(app, recent)? {
        sub.append(&it as &dyn IsMenuItem<R>)?;
    }
    Ok(())
}

/// Forwards a menu click to the frontend.
pub fn on_event<R: Runtime>(app: &AppHandle<R>, event: MenuEvent) {
    let id = event.id().0.as_str();
    let action = match id.strip_prefix(RECENT_PREFIX) {
        Some(index) => {
            let state = app.state::<AppState>();
            let path = index
                .parse::<usize>()
                .ok()
                .and_then(|i| state.recent_files().get(i).cloned());
            let Some(path) = path else { return };
            MenuAction {
                id: "open_recent".into(),
                path: Some(path),
            }
        }
        None => MenuAction {
            id: id.to_owned(),
            path: None,
        },
    };
    let _ = app.emit("menu", action);
}
