//! LatticeCut desktop app: the Tauri shell around `latticecut-core` and the
//! machine-agnostic device layer.

mod device;
mod drivers;
mod log;
mod menu;
mod pdf;
mod print;
mod project;
mod state;

use std::path::PathBuf;

use latticecut_core::ConfigDir;
use tauri::{Manager, WebviewWindowBuilder};

use crate::state::AppState;

/// Returns the app version, so the frontend can check the bridge is up.
#[tauri::command]
fn app_version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

/// A project file given on the command line, e.g. by double-clicking an
/// `.lcut` file (the installer registers the extension).
struct StartupFile(std::sync::Mutex<Option<String>>);

/// The first `.lcut` argument, if any.
fn project_arg(args: impl IntoIterator<Item = String>) -> Option<String> {
    args.into_iter()
        .skip(1)
        .find(|a| a.to_lowercase().ends_with(".lcut"))
}

/// Hands the command-line project file to the frontend, once.
#[tauri::command]
fn take_startup_file(state: tauri::State<'_, StartupFile>) -> Option<String> {
    state.0.lock().unwrap_or_else(|e| e.into_inner()).take()
}

/// Name of the app's folders in the user's config directory (settings and
/// driver plugins) and local data directory (logs and webview data). Not
/// Tauri's default, the app identifier, as people open these folders.
const APP_FOLDER: &str = "LatticeCut";

/// Opens the main window from `tauri.conf.json`, keeping its webview data in
/// `data_dir`. The config has `create: false` for it, as Tauri would put the
/// data in a folder named after the app identifier.
fn open_main_window(app: &tauri::App, data_dir: PathBuf) -> tauri::Result<()> {
    for config in &app.config().app.windows {
        let window = WebviewWindowBuilder::from_config(app, config)?
            .data_directory(data_dir.clone())
            .build()?;
        #[cfg(target_os = "linux")]
        print::use_real_size(&window)?;
        #[cfg(not(target_os = "linux"))]
        let _ = window;
    }
    Ok(())
}

/// Builds and runs the Tauri application.
#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .setup(|app| {
            let dir = app.path().config_dir()?.join(APP_FOLDER);
            let local_dir = app.path().local_data_dir()?.join(APP_FOLDER);
            let state = AppState::load(ConfigDir::new(dir.clone()));
            let menu = menu::build(app.handle(), &state.recent_files())?;
            app.manage(state);
            #[cfg(target_os = "linux")]
            app.manage(print::PrintPaper::default());
            let log_dir = Some(local_dir.join("logs"));
            app.manage(log::AppLog::open(log_dir.clone()));
            app.manage(device::DeviceManager::new(app.handle(), log_dir, Some(dir)));
            app.manage(StartupFile(std::sync::Mutex::new(project_arg(
                std::env::args(),
            ))));
            app.set_menu(menu)?;
            app.on_menu_event(menu::on_event);
            open_main_window(app, local_dir)?;
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            app_version,
            take_startup_file,
            project::new_project,
            project::get_settings,
            project::default_settings,
            project::set_cut_settings,
            project::set_import_settings,
            project::set_alignment_offset,
            project::set_print_offsets,
            print::set_print_paper,
            pdf::export_pdf,
            project::clear_recent_files,
            project::get_materials,
            project::open_project,
            project::save_project,
            project::import_svg,
            project::import_svg_text,
            project::build_job,
            device::list_drivers,
            device::discover_devices,
            device::device_session,
            device::connect_device,
            device::disconnect_device,
            device::start_job,
            device::confirm_prompt,
            device::abort_job,
            log::log_message,
            log::log_location,
            log::open_log_folder,
        ])
        .run(tauri::generate_context!())
        .expect("failed to run LatticeCut");
}

#[cfg(test)]
mod tests {
    use super::project_arg;

    #[test]
    fn finds_the_project_argument() {
        let args = |a: &[&str]| a.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(
            project_arg(args(&["latticecut.exe", r"C:\Users\me\Box.LCUT"])),
            Some(r"C:\Users\me\Box.LCUT".to_owned())
        );
        assert_eq!(project_arg(args(&["latticecut.exe"])), None);
        assert_eq!(
            project_arg(args(&["x.lcut"])),
            None,
            "the program itself is skipped"
        );
        assert_eq!(
            project_arg(args(&["latticecut.exe", "--flag", "a.svg"])),
            None
        );
    }
}
