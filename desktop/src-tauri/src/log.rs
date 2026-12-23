//! The app log: one text file per run in the log folder, recording what the
//! app did (files opened, imports, connections, jobs, device messages) and
//! actions the frontend reports. Drivers write their wire logs to the same
//! folder.

use std::fs::{self, File};
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

use latticecut_device::LogLevel;
use serde::Serialize;
use tauri::{AppHandle, Manager, State};
use ts_rs::TS;

/// Where logs are written.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct LogLocation {
    /// The log folder.
    pub dir: String,
    /// This run's app log, if it could be created.
    pub file: Option<String>,
}

/// App state for the app log.
pub struct AppLog {
    dir: Option<PathBuf>,
    file: Option<PathBuf>,
    out: Mutex<Option<BufWriter<File>>>,
}

impl AppLog {
    /// Opens `latticecut-<UTC date and time>.log` in `dir` (created if
    /// missing). Without a folder, or if the file can't be created, logging
    /// does nothing.
    pub fn open(dir: Option<PathBuf>) -> Self {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        let opened = dir.as_deref().and_then(|dir| {
            let path = dir.join(format!("latticecut-{}.log", file_stamp(now)));
            fs::create_dir_all(dir)
                .and_then(|()| File::create(&path))
                .ok()
                .map(|f| (path, BufWriter::new(f)))
        });
        let (file, out) = opened.map_or((None, None), |(p, o)| (Some(p), Some(o)));
        let log = Self {
            dir,
            file,
            out: Mutex::new(out),
        };
        log.write(
            LogLevel::Info,
            &format!("LatticeCut {} started", env!("CARGO_PKG_VERSION")),
        );
        log
    }

    /// Appends a line. Logging never fails the caller.
    pub fn write(&self, level: LogLevel, message: &str) {
        let mut out = self.out.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(out) = out.as_mut() {
            let now = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default();
            let level = match level {
                LogLevel::Debug => "DEBUG",
                LogLevel::Info => "INFO ",
                LogLevel::Warn => "WARN ",
                LogLevel::Error => "ERROR",
            };
            // One line per entry, so the file stays greppable.
            let message = message.replace(['\r', '\n'], " ");
            let _ = writeln!(
                out,
                "{}.{:03}Z {level} {message}",
                line_stamp(now.as_secs()),
                now.subsec_millis()
            )
            .and_then(|()| out.flush());
        }
    }
}

/// Logs through the app's [`AppLog`].
pub fn log(app: &AppHandle, level: LogLevel, message: &str) {
    app.state::<AppLog>().write(level, message);
}

/// Days since the Unix epoch to a (year, month, day) civil date.
fn civil(days: i64) -> (i64, u32, u32) {
    // Howard Hinnant's days_from_civil inverse.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let year = yoe + era * 400 + i64::from(month <= 2);
    (year, month, day)
}

fn parts(secs: u64) -> (i64, u32, u32, u64, u64, u64) {
    let days = i64::try_from(secs / 86_400).unwrap_or(0);
    let (y, m, d) = civil(days);
    let rem = secs % 86_400;
    (y, m, d, rem / 3600, rem / 60 % 60, rem % 60)
}

/// `2026-10-31T08:22:05`, UTC.
fn line_stamp(secs: u64) -> String {
    let (y, m, d, h, min, s) = parts(secs);
    format!("{y:04}-{m:02}-{d:02}T{h:02}:{min:02}:{s:02}")
}

/// `20261031-082205`, UTC.
fn file_stamp(secs: u64) -> String {
    let (y, m, d, h, min, s) = parts(secs);
    format!("{y:04}{m:02}{d:02}-{h:02}{min:02}{s:02}")
}

/// Records a frontend action, e.g. an edit or starting a cut.
#[tauri::command]
pub fn log_message(state: State<'_, AppLog>, level: LogLevel, message: String) {
    state.write(level, &message);
}

/// The log folder and this run's log file.
#[tauri::command]
pub fn log_location(state: State<'_, AppLog>) -> Result<LogLocation, String> {
    let dir = state.dir.as_deref().ok_or("no log folder")?;
    Ok(LogLocation {
        dir: dir.display().to_string(),
        file: state.file.as_deref().map(|f| f.display().to_string()),
    })
}

/// Opens the log folder in the system file manager.
#[tauri::command]
pub fn open_log_folder(state: State<'_, AppLog>) -> Result<(), String> {
    let dir = state.dir.as_deref().ok_or("no log folder")?;
    fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    reveal(dir).map_err(|e| format!("couldn't open {}: {e}", dir.display()))
}

fn reveal(dir: &Path) -> std::io::Result<()> {
    let program = if cfg!(target_os = "windows") {
        "explorer"
    } else if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    };
    std::process::Command::new(program)
        .arg(dir)
        .spawn()
        .map(drop)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stamps_are_utc_dates() {
        assert_eq!(line_stamp(0), "1970-01-01T00:00:00");
        // 2026-10-31 08:22:05 UTC.
        assert_eq!(line_stamp(1_793_434_925), "2026-10-31T08:22:05");
        assert_eq!(file_stamp(951_782_400), "20000229-000000");
    }

    #[test]
    fn writes_lines_to_the_log_folder() {
        let dir = tempfile::tempdir().unwrap();
        let log = AppLog::open(Some(dir.path().to_owned()));
        log.write(LogLevel::Warn, "two\nlines");
        let text = fs::read_to_string(log.file.as_ref().unwrap()).unwrap();
        let lines: Vec<_> = text.lines().collect();
        assert_eq!(lines.len(), 2);
        assert!(lines[0].contains("INFO  LatticeCut"), "{}", lines[0]);
        assert!(lines[1].ends_with("WARN  two lines"), "{}", lines[1]);
    }
}
