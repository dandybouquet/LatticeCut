use std::collections::BTreeMap;

use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use tokio::sync::broadcast;
use ts_rs::TS;

use crate::{
    CutJob, DeviceError, DeviceEvent, DeviceStatus, JobControl, JobReport, Result, Size, ToolKind,
};

/// A device found by a driver, ready to connect to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct DeviceInfo {
    /// Id of the driver that found the device.
    pub driver: String,
    /// Driver-specific device id, e.g. a port path.
    pub id: String,
    /// Human-readable name for the device picker.
    pub label: String,
}

/// A tool holder on the device.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ToolSlot {
    /// Name shown to the user, e.g. in a tool-change prompt.
    pub name: String,
    /// Tool kinds this slot can hold.
    pub kinds: Vec<ToolKind>,
}

/// What a device can do. The app uses this to validate jobs and to offer
/// sensible choices in the UI.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Capabilities {
    /// Mat sizes the device accepts; empty means any size.
    pub mat_sizes: Vec<Size>,
    /// Tool holders, in the device's own order.
    pub tool_slots: Vec<ToolSlot>,
    /// Accepted force range in grams-force, if the device limits it.
    pub force_range: Option<(f64, f64)>,
    /// Whether the user has to load material into the device before a job.
    pub loads_material: bool,
    /// Whether the device has a physical start button. Without one, start
    /// prompts are confirmed from the UI.
    pub has_start_button: bool,
    /// Whether [`crate::DeviceStatus::position`] is reported while working.
    #[serde(default)]
    pub reports_position: bool,
    /// Whether job progress is reported. Without it, a running job only
    /// reports that it is running.
    #[serde(default)]
    pub reports_progress: bool,
    /// Whether the device has a sensor that can find printed edges, for
    /// print alignment ([`crate::CutJob::alignment`]).
    #[serde(default)]
    pub scans: bool,
}

impl Capabilities {
    /// Whether any slot can hold `tool`.
    pub fn supports(&self, tool: ToolKind) -> bool {
        self.slot_for(tool).is_some()
    }

    /// Index of the first slot that can hold `tool`.
    pub fn slot_for(&self, tool: ToolKind) -> Option<usize> {
        self.tool_slots.iter().position(|s| s.kinds.contains(&tool))
    }
}

/// How a connection parameter is entered.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ParamKind {
    /// Free text.
    Text,
    /// Text that must not be shown or logged, e.g. a key.
    Secret,
    /// A path to a file.
    File,
    /// One of a fixed set of options.
    Choice {
        /// Allowed values.
        options: Vec<String>,
    },
}

/// One field of a driver's connect form.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ParamSpec {
    /// Key in [`ParamValues`].
    pub key: String,
    /// Field label.
    pub label: String,
    /// Input type.
    pub kind: ParamKind,
    /// Whether the field must be filled in.
    pub required: bool,
    /// Optional help text.
    pub help: Option<String>,
    /// Show (and require) the field only when another field has a value,
    /// e.g. a key only when encryption is on. Always shown when `None`.
    #[serde(default)]
    pub shown_when: Option<ParamCondition>,
}

/// A condition on another field of the connect form.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ParamCondition {
    /// The other field's [`ParamSpec::key`].
    pub key: String,
    /// The value it must have.
    pub value: String,
}

impl ParamSpec {
    /// Whether the field applies, given the form's values.
    pub fn shown(&self, values: &ParamValues) -> bool {
        self.shown_when
            .as_ref()
            .is_none_or(|c| values.get(&c.key) == Some(&c.value))
    }
}

/// Values for a driver's connect form, keyed by [`ParamSpec::key`].
pub type ParamValues = BTreeMap<String, String>;

/// Checks that every required parameter that is shown has a non-empty value.
///
/// # Errors
///
/// [`DeviceError::MissingParam`] naming the first missing parameter.
pub fn check_params(specs: &[ParamSpec], values: &ParamValues) -> Result<()> {
    for spec in specs.iter().filter(|s| s.required && s.shown(values)) {
        if values.get(&spec.key).is_none_or(|v| v.trim().is_empty()) {
            return Err(DeviceError::MissingParam(spec.key.clone()));
        }
    }
    Ok(())
}

/// A family of machines. Registered with the app at startup.
#[async_trait]
pub trait Driver: Send + Sync {
    /// Stable id, used in [`DeviceInfo::driver`] and in settings.
    fn id(&self) -> &str;

    /// Name shown in the device picker.
    fn display_name(&self) -> &str;

    /// Looks for devices this driver can talk to.
    async fn discover(&self) -> Result<Vec<DeviceInfo>>;

    /// Fields of this driver's connect form.
    fn connection_params(&self) -> Vec<ParamSpec>;

    /// Connects to a device found by [`Driver::discover`].
    async fn connect(&self, info: &DeviceInfo, params: &ParamValues) -> Result<Box<dyn Device>>;
}

/// A connected machine.
///
/// Subscribe to events before calling [`Device::run_job`]: while a job runs,
/// the device is borrowed mutably, and the UI follows it through events and
/// controls it through the [`crate::JobHandle`] paired with the job's
/// [`JobControl`].
#[async_trait]
pub trait Device: Send {
    /// The device this connection is for.
    fn info(&self) -> &DeviceInfo;

    /// What the device can do.
    fn capabilities(&self) -> Capabilities;

    /// Current status.
    fn status(&self) -> DeviceStatus;

    /// Receives status, stage and log events.
    fn subscribe(&self) -> broadcast::Receiver<DeviceEvent>;

    /// Runs one job (one mat) from loading the material to unloading it.
    ///
    /// # Errors
    ///
    /// [`DeviceError::Aborted`] if the user aborts, or any error from
    /// validation or the device.
    async fn run_job(&mut self, job: &CutJob, control: JobControl) -> Result<JobReport>;

    /// Closes the connection.
    async fn disconnect(&mut self) -> Result<()>;

    /// Driver-specific diagnostics for an optional details panel.
    fn diagnostics(&self) -> Option<serde_json::Value> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spec(key: &str, required: bool) -> ParamSpec {
        ParamSpec {
            key: key.into(),
            label: key.into(),
            kind: ParamKind::Secret,
            required,
            help: None,
            shown_when: None,
        }
    }

    #[test]
    fn check_params_requires_non_empty_values() {
        let specs = [spec("key", true), spec("port", false)];
        let mut values = ParamValues::new();
        assert_eq!(
            check_params(&specs, &values),
            Err(DeviceError::MissingParam("key".into()))
        );
        values.insert("key".into(), "  ".into());
        assert!(check_params(&specs, &values).is_err());
        values.insert("key".into(), "abc".into());
        assert_eq!(check_params(&specs, &values), Ok(()));
    }

    #[test]
    fn hidden_params_are_not_required() {
        let mut key = spec("key", true);
        key.shown_when = Some(ParamCondition {
            key: "mode".into(),
            value: "Encrypted".into(),
        });
        let specs = [spec("mode", false), key];
        let mut values = ParamValues::new();
        values.insert("mode".into(), "None".into());
        assert!(!specs[1].shown(&values));
        assert_eq!(check_params(&specs, &values), Ok(()));
        values.insert("mode".into(), "Encrypted".into());
        assert!(specs[1].shown(&values));
        assert!(check_params(&specs, &values).is_err());
    }

    #[test]
    fn param_kind_serializes_tagged() {
        let kind = ParamKind::Choice {
            options: vec!["a".into()],
        };
        assert_eq!(
            serde_json::to_value(&kind).unwrap(),
            serde_json::json!({"type": "choice", "options": ["a"]})
        );
    }
}
