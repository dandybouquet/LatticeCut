//! The plugin protocol's messages.
//!
//! One JSON-RPC 2.0 message per line, in both directions.
//!
//! Requests (host to plugin, answered with a result or an error):
//!
//! | method | params | result |
//! |---|---|---|
//! | `hello` | [`HelloParams`] | [`Hello`] |
//! | `discover` | none | `DeviceInfo[]` |
//! | `connect` | [`ConnectParams`] | [`Connected`] |
//! | `run_job` | [`JobParams`] | `JobReport` |
//! | `disconnect` | [`DeviceRef`] | null |
//! | `diagnostics` | [`DeviceRef`] | any JSON or null |
//!
//! Notifications (no reply): `confirm`, `abort` and `release` from the host
//! (params [`DeviceRef`]; `release` drops a device the host no longer holds),
//! and `event` ([`EventParams`]) from the plugin.
//!
//! A failed request's error carries the `DeviceError` in `data`.

use latticecut_device::{
    Capabilities, CutJob, DeviceError, DeviceEvent, DeviceInfo, DeviceStatus, ParamSpec,
    ParamValues,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// `hello`: checks the protocol version and asks who the plugin is.
pub const HELLO: &str = "hello";
/// `discover`: the plugin's devices.
pub const DISCOVER: &str = "discover";
/// `connect`: opens a device.
pub const CONNECT: &str = "connect";
/// `run_job`: runs a job on a connected device.
pub const RUN_JOB: &str = "run_job";
/// `disconnect`: closes a device.
pub const DISCONNECT: &str = "disconnect";
/// `diagnostics`: driver-specific details of a device.
pub const DIAGNOSTICS: &str = "diagnostics";
/// Notification: confirm the running job's prompt.
pub const CONFIRM: &str = "confirm";
/// Notification: abort the running job.
pub const ABORT: &str = "abort";
/// Notification: the host dropped the device without disconnecting.
pub const RELEASE: &str = "release";
/// Notification: a device event.
pub const EVENT: &str = "event";

/// JSON-RPC error code for a failed request (the `DeviceError` is in `data`).
pub const DEVICE_ERROR: i64 = -32000;
/// JSON-RPC error code for an unknown method.
pub const METHOD_NOT_FOUND: i64 = -32601;
/// JSON-RPC error code for bad params.
pub const INVALID_PARAMS: i64 = -32602;

/// One line on the wire: a request, a response or a notification.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Message {
    /// Always `"2.0"`.
    pub jsonrpc: String,
    /// Request id; also on the response. None for notifications.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<u64>,
    /// Method, for requests and notifications.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub method: Option<String>,
    /// Method params.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub params: Option<Value>,
    /// A successful response's value.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result: Option<Value>,
    /// A failed response's error.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<RpcError>,
}

impl Message {
    /// A request.
    pub fn request(id: u64, method: &str, params: Value) -> Self {
        Self {
            jsonrpc: "2.0".into(),
            id: Some(id),
            method: Some(method.into()),
            params: Some(params),
            ..Self::default()
        }
    }

    /// A notification.
    pub fn notification(method: &str, params: Value) -> Self {
        Self {
            jsonrpc: "2.0".into(),
            method: Some(method.into()),
            params: Some(params),
            ..Self::default()
        }
    }

    /// A response to request `id`.
    pub fn response(id: u64, outcome: std::result::Result<Value, RpcError>) -> Self {
        let (result, error) = match outcome {
            Ok(v) => (Some(v), None),
            Err(e) => (None, Some(e)),
        };
        Self {
            jsonrpc: "2.0".into(),
            id: Some(id),
            result,
            error,
            ..Self::default()
        }
    }

    /// The message as one line of JSON, without the newline.
    pub fn to_line(&self) -> String {
        // A Message holds only JSON values and strings, so this cannot fail.
        serde_json::to_string(self).unwrap_or_default()
    }
}

/// A JSON-RPC error.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RpcError {
    /// Error code.
    pub code: i64,
    /// Readable message.
    pub message: String,
    /// The device error, for [`DEVICE_ERROR`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub data: Option<DeviceError>,
}

impl RpcError {
    /// An error with no device error attached.
    pub fn new(code: i64, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
            data: None,
        }
    }
}

impl From<DeviceError> for RpcError {
    fn from(e: DeviceError) -> Self {
        Self {
            code: DEVICE_ERROR,
            message: e.to_string(),
            data: Some(e),
        }
    }
}

impl From<RpcError> for DeviceError {
    fn from(e: RpcError) -> Self {
        e.data
            .unwrap_or_else(|| DeviceError::Device(format!("plugin error: {}", e.message)))
    }
}

/// `hello` params.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HelloParams {
    /// The host's [`crate::PROTOCOL_VERSION`].
    pub protocol: u32,
}

/// `hello` result: who the plugin is.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Hello {
    /// The plugin's [`crate::PROTOCOL_VERSION`].
    pub protocol: u32,
    /// Driver id; must match the manifest.
    pub id: String,
    /// Driver display name.
    pub display_name: String,
    /// Fields of the driver's connect form.
    pub connection_params: Vec<ParamSpec>,
}

/// `connect` params.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ConnectParams {
    /// The device, from `discover`.
    pub info: DeviceInfo,
    /// Connect form values.
    pub params: ParamValues,
}

/// `connect` result.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Connected {
    /// Handle for later requests about this device.
    pub device: u64,
    /// The device this connection is for.
    pub info: DeviceInfo,
    /// What it can do.
    pub capabilities: Capabilities,
    /// Its status right after connecting.
    pub status: DeviceStatus,
}

/// Params naming a connected device.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeviceRef {
    /// Handle from [`Connected::device`].
    pub device: u64,
}

/// `run_job` params.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct JobParams {
    /// Handle from [`Connected::device`].
    pub device: u64,
    /// The job.
    pub job: CutJob,
}

/// `event` params.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EventParams {
    /// Handle from [`Connected::device`].
    pub device: u64,
    /// The event.
    pub event: DeviceEvent,
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn device_errors_round_trip() {
        for e in [
            DeviceError::Aborted,
            DeviceError::InvalidJob("no passes".into()),
        ] {
            let line = Message::response(7, Err(e.clone().into())).to_line();
            let back: Message = serde_json::from_str(&line).unwrap();
            assert_eq!(back.id, Some(7));
            assert_eq!(back.result, None);
            assert_eq!(DeviceError::from(back.error.unwrap()), e);
        }
    }

    #[test]
    fn null_results_are_sent() {
        let line = Message::response(1, Ok(Value::Null)).to_line();
        assert_eq!(line, r#"{"jsonrpc":"2.0","id":1,"result":null}"#);
    }

    #[test]
    fn requests_and_notifications_have_their_fields() {
        let line = Message::request(3, DISCOVER, Value::Null).to_line();
        assert_eq!(
            serde_json::from_str::<Value>(&line).unwrap(),
            json!({"jsonrpc": "2.0", "id": 3, "method": "discover", "params": null})
        );
        let line = Message::notification(CONFIRM, json!({"device": 1})).to_line();
        assert_eq!(
            serde_json::from_str::<Value>(&line).unwrap(),
            json!({"jsonrpc": "2.0", "method": "confirm", "params": {"device": 1}})
        );
    }
}
