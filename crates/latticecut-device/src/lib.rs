//! Machine-agnostic device layer.
//!
//! The app builds a [`CutJob`] (ordered passes of polylines in inches) and
//! hands it to a [`Device`]. Everything machine-specific — tool slots, force
//! conversion, blade compensation, wire encoding and the step-by-step flow —
//! lives behind the [`Driver`] and [`Device`] traits, implemented by driver
//! plugins (see `latticecut-plugin`) and by `latticecut-sim`.
//!
//! While a job runs, the device reports progress as [`DeviceEvent`]s and asks
//! the user for actions with [`Prompt`]s; the UI answers through a
//! [`JobHandle`].

mod control;
mod device;
mod error;
mod job;
mod registry;
mod status;

pub use control::{job_control, JobControl, JobHandle};
pub use device::{
    check_params, Capabilities, Device, DeviceInfo, Driver, ParamCondition, ParamKind, ParamSpec,
    ParamValues, ToolSlot,
};
pub use error::{DeviceError, Result};
pub use job::{
    mean_edge, Alignment, AlignmentMark, AlignmentResult, Correction, CutJob, MarkResult, Material,
    Pass, Point, Rect, ScanLine, Size, ToolKind,
};
pub use registry::{DriverRegistry, DISCOVER_TIMEOUT};
pub use status::{
    ConnectionState, DeviceEvent, DeviceStatus, Indicator, IndicatorState, JobReport, JobStage,
    LogEntry, LogLevel, MaterialState, MotionState, Prompt,
};
