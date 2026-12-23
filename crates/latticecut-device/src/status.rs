use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::{AlignmentResult, Point, ToolKind};

/// Link state.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "snake_case")]
pub enum ConnectionState {
    /// No link.
    #[default]
    Disconnected,
    /// Link is up.
    Connected,
    /// Link failed; see [`DeviceStatus::error`].
    Error,
}

/// Where the material is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "snake_case")]
pub enum MaterialState {
    /// Nothing loaded.
    #[default]
    Empty,
    /// Being fed in.
    Loading,
    /// Loaded and ready.
    Loaded,
    /// Being measured after loading.
    Measuring,
    /// Being ejected.
    Unloading,
}

/// Whether the device is moving.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "snake_case")]
pub enum MotionState {
    /// Not moving.
    #[default]
    Idle,
    /// Moving or working.
    Busy,
}

/// A snapshot of the device, shown in the app's status bar.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct DeviceStatus {
    /// Link state.
    pub connection: ConnectionState,
    /// Material state.
    pub material: MaterialState,
    /// Motion state.
    pub motion: MotionState,
    /// Tool in use, if known.
    pub tool: Option<ToolKind>,
    /// Progress of the running job, 0 to 1, if the device reports it.
    pub progress: Option<f64>,
    /// Tool position on the mat in inches, if the device reports it.
    pub position: Option<Point>,
    /// Last error, if any.
    pub error: Option<String>,
    /// Lights on the machine (e.g. button LEDs), mirrored in the UI.
    #[serde(default)]
    pub indicators: Vec<Indicator>,
}

/// A light on the machine.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Indicator {
    /// What it is, e.g. "Load".
    pub label: String,
    /// Its state.
    pub state: IndicatorState,
}

/// State of an [`Indicator`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "snake_case")]
pub enum IndicatorState {
    /// Off.
    Off,
    /// Lit.
    On,
    /// Blinking.
    Blinking,
}

/// Something the user has to do before the job can continue. Confirm it with
/// [`crate::JobHandle::confirm`], or by the device's own button where it has
/// one.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Prompt {
    /// Put the mat in and load it.
    LoadMaterial,
    /// Start the job.
    PressStart,
    /// Put `tool` into `slot`.
    ChangeTool {
        /// Slot name from [`crate::ToolSlot::name`].
        slot: String,
        /// Tool to insert.
        tool: ToolKind,
    },
    /// Unload the mat.
    UnloadMaterial,
}

/// Where a job is. The cut view's stepper is drawn from these.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(tag = "stage", rename_all = "snake_case")]
pub enum JobStage {
    /// Validating and setting up.
    Preparing,
    /// Waiting for the user.
    Waiting {
        /// What the user has to do.
        prompt: Prompt,
    },
    /// Measuring the loaded material.
    Measuring,
    /// Finding the printed alignment marks.
    Aligning {
        /// Index of the mark being scanned.
        mark: usize,
        /// Number of marks.
        marks: usize,
    },
    /// Cutting, scoring or drawing.
    Running {
        /// Index of the current pass.
        pass: usize,
        /// Number of passes.
        passes: usize,
        /// Overall progress, 0 to 1; `None` if the device can't tell.
        progress: Option<f64>,
        /// Index of the path being run, counting through all passes in
        /// order; `None` if the device can't tell.
        path: Option<usize>,
    },
    /// Ejecting the material.
    Unloading,
    /// Finished.
    Done,
    /// Stopped by the user.
    Aborted,
    /// Stopped by an error.
    Failed {
        /// What went wrong.
        message: String,
    },
}

/// Severity of a [`LogEntry`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "snake_case")]
pub enum LogLevel {
    /// Low-level detail, e.g. individual commands.
    Debug,
    /// Normal progress.
    Info,
    /// Something unexpected that did not stop the job.
    Warn,
    /// A failure.
    Error,
}

/// A free-form message from the driver.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct LogEntry {
    /// Severity.
    pub level: LogLevel,
    /// Message text.
    pub message: String,
}

/// Events a device publishes to subscribers.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(tag = "type", content = "data", rename_all = "snake_case")]
pub enum DeviceEvent {
    /// The status changed.
    Status(DeviceStatus),
    /// The job moved to a new stage.
    Stage(JobStage),
    /// A log message.
    Log(LogEntry),
}

/// Summary of a finished job.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct JobReport {
    /// Passes run.
    pub passes: usize,
    /// Tool-down length run, in inches.
    pub path_length: f64,
    /// Wall-clock time from start to unload, in seconds.
    pub elapsed_secs: f64,
    /// Where the print alignment marks were found, if the job had any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub alignment: Option<AlignmentResult>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn events_serialize_for_the_ui() {
        let event = DeviceEvent::Stage(JobStage::Waiting {
            prompt: Prompt::ChangeTool {
                slot: "B".into(),
                tool: ToolKind::Scorer,
            },
        });
        assert_eq!(
            serde_json::to_value(&event).unwrap(),
            json!({
                "type": "stage",
                "data": {
                    "stage": "waiting",
                    "prompt": {"kind": "change_tool", "slot": "B", "tool": "scorer"}
                }
            })
        );
        let event = DeviceEvent::Stage(JobStage::Done);
        assert_eq!(
            serde_json::to_value(&event).unwrap(),
            json!({"type": "stage", "data": {"stage": "done"}})
        );
    }
}
