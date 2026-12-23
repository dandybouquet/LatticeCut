//! The device manager: one connected device at a time, driven through the
//! machine-agnostic `latticecut-device` traits.
//!
//! Device events are forwarded to the frontend as `device://event`
//! ([`DeviceEvent`]); connecting and disconnecting send `device://session`
//! ([`Session`] or null); a finished job sends `device://job-finished`
//! ([`JobFinished`]). A job runs in a background task that holds the device;
//! the frontend answers prompts and aborts through the job's handle.

use std::sync::Mutex;

use latticecut_core::SavedDevice;
use latticecut_device::{
    job_control, Capabilities, CutJob, Device, DeviceError, DeviceEvent, DeviceInfo, DeviceStatus,
    JobHandle, JobReport, JobStage, LogLevel, ParamSpec, ParamValues,
};
use latticecut_plugin::PluginOptions;
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State};
use tokio::sync::broadcast::error::RecvError;
use ts_rs::TS;

use crate::drivers::Drivers;
use crate::log::{self, AppLog};
use crate::state::AppState;

/// A driver, for the connect form.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct DriverInfo {
    /// Driver id.
    pub id: String,
    /// Display name.
    pub name: String,
    /// Fields of its connect form.
    pub params: Vec<ParamSpec>,
}

/// Devices found by all drivers.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct Discovery {
    /// Devices found.
    pub devices: Vec<DeviceInfo>,
    /// Drivers whose search failed, with the reason.
    pub errors: Vec<String>,
}

/// The connected device.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct Session {
    /// Which device.
    pub info: DeviceInfo,
    /// What it can do.
    pub capabilities: Capabilities,
    /// Latest status.
    pub status: DeviceStatus,
}

/// How a job ended.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
#[serde(tag = "outcome", rename_all = "snake_case")]
pub enum JobFinished {
    /// Completed.
    Done {
        /// Summary.
        report: JobReport,
    },
    /// Stopped by the user.
    Aborted,
    /// Stopped by an error.
    Failed {
        /// What went wrong.
        message: String,
    },
}

/// App state for devices.
pub struct DeviceManager {
    drivers: Drivers,
    /// The connected device. Held by the job task while a job runs.
    device: tokio::sync::Mutex<Option<Box<dyn Device>>>,
    /// Snapshot of the session, kept current from device events so it can be
    /// read while a job holds the device.
    session: Mutex<Option<Session>>,
    /// Handle of the running job.
    job: Mutex<Option<JobHandle>>,
}

impl DeviceManager {
    /// Creates a manager with the simulator, every driver plugin installed
    /// under `config_dir`, and no device. Plugins may write logs to
    /// `log_dir`; their stderr goes to the app log.
    pub fn new(
        app: &AppHandle,
        log_dir: Option<std::path::PathBuf>,
        config_dir: Option<std::path::PathBuf>,
    ) -> Self {
        let log = app.clone();
        let options = PluginOptions {
            log_dir,
            stderr: Some(std::sync::Arc::new(move |id: &str, line: &str| {
                log.state::<AppLog>()
                    .write(LogLevel::Info, &format!("plugin {id}: {line}"));
            })),
            ..PluginOptions::default()
        };
        let drivers = Drivers::load(config_dir.as_deref(), options);
        for e in &drivers.errors {
            app.state::<AppLog>()
                .write(LogLevel::Error, &format!("driver plugin not loaded: {e}"));
        }
        Self {
            drivers,
            device: tokio::sync::Mutex::new(None),
            session: Mutex::new(None),
            job: Mutex::new(None),
        }
    }

    fn session(&self) -> Option<Session> {
        lock(&self.session).clone()
    }

    fn job_running(&self) -> bool {
        lock(&self.job).is_some()
    }
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn err(e: DeviceError) -> String {
    e.to_string()
}

/// Available drivers and their connect forms.
#[tauri::command]
pub async fn list_drivers(state: State<'_, DeviceManager>) -> Result<Vec<DriverInfo>, String> {
    // Plugins tell their connect forms once started. One that won't start
    // is reported when searching for devices.
    state.drivers.launch().await;
    Ok(state
        .drivers
        .registry
        .drivers()
        .iter()
        .map(|d| DriverInfo {
            id: d.id().to_owned(),
            name: d.display_name().to_owned(),
            params: d.connection_params(),
        })
        .collect())
}

/// Searches every driver for devices.
#[tauri::command]
pub async fn discover_devices(state: State<'_, DeviceManager>) -> Result<Discovery, String> {
    let (devices, errors) = state.drivers.registry.discover().await;
    let errors = errors
        .into_iter()
        .map(|(driver, e)| format!("{driver}: {e}"));
    Ok(Discovery {
        devices,
        errors: state.drivers.errors.iter().cloned().chain(errors).collect(),
    })
}

/// The connected device, if any.
#[tauri::command]
pub async fn device_session(state: State<'_, DeviceManager>) -> Result<Option<Session>, String> {
    Ok(state.session())
}

/// Connects to a device, replacing any current connection.
#[tauri::command]
pub async fn connect_device(
    app: AppHandle,
    state: State<'_, DeviceManager>,
    info: DeviceInfo,
    params: ParamValues,
) -> Result<Session, String> {
    if state.job_running() {
        return Err("a job is running".into());
    }
    let mut slot = state.device.lock().await;
    if let Some(mut old) = slot.take() {
        let _ = old.disconnect().await;
    }
    log::log(
        &app,
        LogLevel::Info,
        &format!("connecting to {} ({})", info.label, info.driver),
    );
    let device = state
        .drivers
        .registry
        .connect(&info, &params)
        .await
        .map_err(|e| {
            log::log(
                &app,
                LogLevel::Error,
                &format!("couldn't connect to {}: {e}", info.label),
            );
            err(e)
        })?;
    log::log(
        &app,
        LogLevel::Info,
        &format!("connected to {}", device.info().label),
    );
    app.state::<AppState>().remember_device(SavedDevice {
        driver: info.driver.clone(),
        id: info.id.clone(),
        params,
    });
    let session = Session {
        info: device.info().clone(),
        capabilities: device.capabilities(),
        status: device.status(),
    };
    let mut events = device.subscribe();
    *slot = Some(device);
    *lock(&state.session) = Some(session.clone());

    // Forward events until the device is dropped.
    let forward = app.clone();
    tauri::async_runtime::spawn(async move {
        loop {
            match events.recv().await {
                Ok(event) => {
                    match &event {
                        DeviceEvent::Status(status) => {
                            let mgr = forward.state::<DeviceManager>();
                            if let Some(s) = lock(&mgr.session).as_mut() {
                                s.status = status.clone();
                            };
                        }
                        DeviceEvent::Log(entry) => forward
                            .state::<AppLog>()
                            .write(entry.level, &format!("device: {}", entry.message)),
                        DeviceEvent::Stage(stage) => log_stage(&forward, stage),
                    }
                    let _ = forward.emit("device://event", event);
                }
                Err(RecvError::Lagged(_)) => continue,
                Err(RecvError::Closed) => break,
            }
        }
    });
    let _ = app.emit("device://session", Some(session.clone()));
    Ok(session)
}

/// Disconnects the current device.
#[tauri::command]
pub async fn disconnect_device(
    app: AppHandle,
    state: State<'_, DeviceManager>,
) -> Result<(), String> {
    if state.job_running() {
        return Err("abort the running job before disconnecting".into());
    }
    if let Some(mut device) = state.device.lock().await.take() {
        let label = device.info().label.clone();
        device.disconnect().await.map_err(err)?;
        log::log(&app, LogLevel::Info, &format!("disconnected from {label}"));
    }
    *lock(&state.session) = None;
    let _ = app.emit("device://session", None::<Session>);
    Ok(())
}

/// Starts a job on the connected device. Progress arrives as device events;
/// the result as `device://job-finished`.
#[tauri::command]
pub async fn start_job(
    app: AppHandle,
    state: State<'_, DeviceManager>,
    job: CutJob,
) -> Result<(), String> {
    if state.session().is_none() {
        return Err(err(DeviceError::NotConnected));
    }
    let control = {
        let mut slot = lock(&state.job);
        if slot.is_some() {
            return Err("a job is already running".into());
        }
        let (handle, control) = job_control();
        *slot = Some(handle);
        control
    };
    log::log(
        &app,
        LogLevel::Info,
        &format!(
            "starting job: {} pass(es), material {}",
            job.passes.len(),
            job.material.name
        ),
    );
    tauri::async_runtime::spawn(async move {
        let mgr = app.state::<DeviceManager>();
        let result = {
            let mut device = mgr.device.lock().await;
            match device.as_mut() {
                Some(d) => d.run_job(&job, control).await,
                None => Err(DeviceError::NotConnected),
            }
        };
        *lock(&mgr.job) = None;
        let finished = match result {
            Ok(report) => JobFinished::Done { report },
            Err(DeviceError::Aborted) => JobFinished::Aborted,
            Err(e) => JobFinished::Failed {
                message: e.to_string(),
            },
        };
        let summary = match &finished {
            JobFinished::Done { report } => (
                LogLevel::Info,
                format!(
                    "job done: {} pass(es), {:.1} in in {:.0} s",
                    report.passes, report.path_length, report.elapsed_secs
                ),
            ),
            JobFinished::Aborted => (LogLevel::Info, "job aborted".to_owned()),
            JobFinished::Failed { message } => (LogLevel::Error, format!("job failed: {message}")),
        };
        log::log(&app, summary.0, &summary.1);
        let _ = app.emit("device://job-finished", finished);
    });
    Ok(())
}

/// Confirms the prompt the running job is waiting on.
#[tauri::command]
pub async fn confirm_prompt(app: AppHandle, state: State<'_, DeviceManager>) -> Result<(), String> {
    match lock(&state.job).as_ref() {
        Some(h) => {
            log::log(&app, LogLevel::Info, "prompt confirmed");
            h.confirm();
            Ok(())
        }
        None => Err("no job is running".into()),
    }
}

/// Asks the running job to stop.
#[tauri::command]
pub async fn abort_job(app: AppHandle, state: State<'_, DeviceManager>) -> Result<(), String> {
    if let Some(h) = lock(&state.job).as_ref() {
        log::log(&app, LogLevel::Info, "abort requested");
        h.abort();
    }
    Ok(())
}

/// Logs job stage changes. Per-path progress is debug-level detail.
fn log_stage(app: &AppHandle, stage: &JobStage) {
    let level = match stage {
        JobStage::Running { .. } => LogLevel::Debug,
        _ => LogLevel::Info,
    };
    let text = serde_json::to_string(stage).unwrap_or_default();
    log::log(app, level, &format!("stage: {text}"));
}
