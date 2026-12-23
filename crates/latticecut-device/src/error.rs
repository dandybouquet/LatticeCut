use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Errors reported by drivers and devices. Serializable so they can cross a
/// driver plugin's process boundary.
#[derive(Debug, Clone, PartialEq, Error, Serialize, Deserialize)]
#[serde(tag = "kind", content = "message", rename_all = "snake_case")]
pub enum DeviceError {
    /// The device is not connected.
    #[error("device is not connected")]
    NotConnected,
    /// The job was aborted by the user (or its [`crate::JobHandle`] was dropped).
    #[error("job aborted")]
    Aborted,
    /// The job cannot run on this device as given.
    #[error("invalid job: {0}")]
    InvalidJob(String),
    /// The device does not support a requested feature.
    #[error("unsupported: {0}")]
    Unsupported(String),
    /// A required connection parameter was not supplied.
    #[error("missing connection parameter: {0}")]
    MissingParam(String),
    /// No registered driver has this id.
    #[error("unknown driver: {0}")]
    UnknownDriver(String),
    /// Any other failure reported by the device or its link.
    #[error("device error: {0}")]
    Device(String),
}

/// Result type used throughout the device layer.
pub type Result<T> = std::result::Result<T, DeviceError>;
