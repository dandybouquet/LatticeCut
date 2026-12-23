//! The plugin side: serves a [`Driver`] over stdin and stdout.

use std::collections::HashMap;
use std::io;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use latticecut_device::{job_control, Device, DeviceError, Driver, JobHandle};
use serde::de::DeserializeOwned;
use serde::Serialize;
use serde_json::Value;
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncWrite, AsyncWriteExt, BufReader};
use tokio::sync::broadcast::error::RecvError;
use tokio::sync::mpsc;

use crate::wire::{self, Message, RpcError};
use crate::PROTOCOL_VERSION;

/// Arguments the host passes to a plugin executable.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PluginArgs {
    /// `--log-dir`: where the driver may write logs (e.g. a wire log).
    pub log_dir: Option<PathBuf>,
    /// `--config-dir`: the plugin's own settings folder, for user overrides.
    pub config_dir: Option<PathBuf>,
}

impl PluginArgs {
    /// Parses the arguments after the program name. Unknown arguments are
    /// ignored, so a plugin can take its own.
    pub fn parse(args: impl IntoIterator<Item = String>) -> Self {
        let mut out = Self::default();
        let mut args = args.into_iter();
        while let Some(arg) = args.next() {
            match arg.as_str() {
                "--log-dir" => out.log_dir = args.next().map(PathBuf::from),
                "--config-dir" => out.config_dir = args.next().map(PathBuf::from),
                _ => {}
            }
        }
        out
    }

    /// Parses this process's arguments.
    pub fn from_env() -> Self {
        Self::parse(std::env::args().skip(1))
    }

    /// The arguments as passed on the command line.
    pub fn to_args(&self) -> Vec<String> {
        let mut out = Vec::new();
        if let Some(d) = &self.log_dir {
            out.extend(["--log-dir".to_owned(), d.display().to_string()]);
        }
        if let Some(d) = &self.config_dir {
            out.extend(["--config-dir".to_owned(), d.display().to_string()]);
        }
        out
    }
}

/// Serves `driver` over this process's stdin and stdout until the host
/// closes stdin. Call it from the plugin's `main`, inside a tokio runtime.
/// Nothing else may write to stdout; use stderr for diagnostics (the host
/// logs it).
///
/// # Errors
///
/// An I/O error reading stdin.
pub async fn serve(driver: impl Driver + 'static) -> io::Result<()> {
    serve_with(driver, tokio::io::stdin(), tokio::io::stdout()).await
}

/// [`serve`] over any pair of streams.
///
/// # Errors
///
/// An I/O error reading `input`.
pub async fn serve_with<R, W>(driver: impl Driver + 'static, input: R, output: W) -> io::Result<()>
where
    R: AsyncRead + Unpin + Send + 'static,
    W: AsyncWrite + Unpin + Send + 'static,
{
    let (out, mut outgoing) = mpsc::unbounded_channel::<Message>();
    tokio::spawn(async move {
        let mut output = output;
        while let Some(msg) = outgoing.recv().await {
            let mut line = msg.to_line();
            line.push('\n');
            if output.write_all(line.as_bytes()).await.is_err() || output.flush().await.is_err() {
                break;
            }
        }
    });
    let server = Arc::new(Server {
        driver: Arc::new(driver),
        devices: Mutex::default(),
        jobs: Mutex::default(),
        next_device: AtomicU64::new(1),
        out,
    });
    let mut lines = BufReader::new(input).lines();
    while let Some(line) = lines.next_line().await? {
        if line.trim().is_empty() {
            continue;
        }
        match serde_json::from_str::<Message>(&line) {
            Ok(msg) => server.dispatch(msg),
            Err(e) => eprintln!("plugin: ignoring a bad message: {e}"),
        }
    }
    // The host is gone: stop jobs and close devices so ports are released.
    server.shutdown().await;
    Ok(())
}

type Shared = Arc<tokio::sync::Mutex<Box<dyn Device>>>;

struct Server {
    driver: Arc<dyn Driver>,
    devices: Mutex<HashMap<u64, Shared>>,
    jobs: Mutex<HashMap<u64, JobHandle>>,
    next_device: AtomicU64,
    out: mpsc::UnboundedSender<Message>,
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn params<T: DeserializeOwned>(params: Option<Value>) -> Result<T, RpcError> {
    serde_json::from_value(params.unwrap_or(Value::Null))
        .map_err(|e| RpcError::new(wire::INVALID_PARAMS, e.to_string()))
}

fn value(v: impl Serialize) -> Result<Value, RpcError> {
    serde_json::to_value(v).map_err(|e| RpcError::from(DeviceError::Device(e.to_string())))
}

impl Server {
    /// Handles one message. Notifications and the start of a job are
    /// handled at once, in order, so an abort sent right after `run_job`
    /// finds the job; everything else runs on its own task.
    fn dispatch(self: &Arc<Self>, msg: Message) {
        let Some(method) = msg.method else {
            return; // A response: the host sends no requests we'd answer to.
        };
        let Some(id) = msg.id else {
            self.notification(&method, msg.params);
            return;
        };
        if method == wire::RUN_JOB {
            self.run_job(id, msg.params);
            return;
        }
        let server = self.clone();
        tokio::spawn(async move {
            if method == wire::CONNECT {
                server.connect(id, msg.params).await;
                return;
            }
            let outcome = server.request(&method, msg.params).await;
            server.reply(id, outcome);
        });
    }

    /// Connects a device, replies, then forwards its events. The reply is
    /// queued before any event so the host knows the device first.
    async fn connect(&self, id: u64, p: Option<Value>) {
        let connected = async {
            let p: wire::ConnectParams = params(p)?;
            let device = self.driver.connect(&p.info, &p.params).await?;
            Ok::<_, RpcError>(device)
        };
        let device = match connected.await {
            Ok(d) => d,
            Err(e) => return self.reply(id, Err(e)),
        };
        let handle = self.next_device.fetch_add(1, Ordering::Relaxed);
        let reply = value(wire::Connected {
            device: handle,
            info: device.info().clone(),
            capabilities: device.capabilities(),
            status: device.status(),
        });
        let mut events = device.subscribe();
        lock(&self.devices).insert(handle, Arc::new(tokio::sync::Mutex::new(device)));
        self.reply(id, reply);
        let out = self.out.clone();
        tokio::spawn(async move {
            loop {
                match events.recv().await {
                    Ok(event) => {
                        let params = wire::EventParams {
                            device: handle,
                            event,
                        };
                        let Ok(params) = serde_json::to_value(params) else {
                            continue;
                        };
                        if out
                            .send(Message::notification(wire::EVENT, params))
                            .is_err()
                        {
                            break;
                        }
                    }
                    Err(RecvError::Lagged(_)) => continue,
                    Err(RecvError::Closed) => break,
                }
            }
        });
    }

    fn reply(&self, id: u64, outcome: Result<Value, RpcError>) {
        let _ = self.out.send(Message::response(id, outcome));
    }

    fn device(&self, id: u64) -> Result<Shared, RpcError> {
        lock(&self.devices)
            .get(&id)
            .cloned()
            .ok_or_else(|| DeviceError::NotConnected.into())
    }

    fn notification(self: &Arc<Self>, method: &str, p: Option<Value>) {
        let Ok(wire::DeviceRef { device }) = params(p) else {
            return;
        };
        match method {
            wire::CONFIRM => {
                if let Some(h) = lock(&self.jobs).get(&device) {
                    h.confirm();
                }
            }
            wire::ABORT => {
                if let Some(h) = lock(&self.jobs).get(&device) {
                    h.abort();
                }
            }
            wire::RELEASE => {
                if let Some(h) = lock(&self.jobs).get(&device) {
                    h.abort();
                }
                if let Some(d) = lock(&self.devices).remove(&device) {
                    tokio::spawn(async move {
                        let _ = d.lock().await.disconnect().await;
                    });
                }
            }
            _ => {}
        }
    }

    fn run_job(self: &Arc<Self>, id: u64, p: Option<Value>) {
        let started = params::<wire::JobParams>(p).and_then(|p| {
            let device = self.device(p.device)?;
            let mut jobs = lock(&self.jobs);
            if jobs.contains_key(&p.device) {
                return Err(DeviceError::Device("a job is already running".into()).into());
            }
            let (handle, control) = job_control();
            jobs.insert(p.device, handle);
            Ok((p, device, control))
        });
        let (p, device, control) = match started {
            Ok(s) => s,
            Err(e) => return self.reply(id, Err(e)),
        };
        let server = self.clone();
        tokio::spawn(async move {
            let result = device.lock().await.run_job(&p.job, control).await;
            lock(&server.jobs).remove(&p.device);
            server.reply(id, result.map_err(RpcError::from).and_then(value));
        });
    }

    async fn request(self: &Arc<Self>, method: &str, p: Option<Value>) -> Result<Value, RpcError> {
        match method {
            wire::HELLO => {
                let hello: wire::HelloParams = params(p)?;
                if hello.protocol != PROTOCOL_VERSION {
                    return Err(DeviceError::Unsupported(format!(
                        "plugin protocol {PROTOCOL_VERSION}, host speaks {}",
                        hello.protocol
                    ))
                    .into());
                }
                value(wire::Hello {
                    protocol: PROTOCOL_VERSION,
                    id: self.driver.id().to_owned(),
                    display_name: self.driver.display_name().to_owned(),
                    connection_params: self.driver.connection_params(),
                })
            }
            wire::DISCOVER => value(self.driver.discover().await?),
            wire::DISCONNECT => {
                let wire::DeviceRef { device } = params(p)?;
                let shared = lock(&self.devices).remove(&device);
                let Some(shared) = shared else {
                    return Ok(Value::Null);
                };
                shared.lock().await.disconnect().await?;
                Ok(Value::Null)
            }
            wire::DIAGNOSTICS => {
                let wire::DeviceRef { device } = params(p)?;
                let shared = self.device(device)?;
                // A running job holds the device; there are no fresh
                // diagnostics until it ends.
                let diagnostics = shared.try_lock().ok().and_then(|d| d.diagnostics());
                value(diagnostics)
            }
            _ => Err(RpcError::new(
                wire::METHOD_NOT_FOUND,
                format!("unknown method {method}"),
            )),
        }
    }

    async fn shutdown(&self) {
        for handle in lock(&self.jobs).values() {
            handle.abort();
        }
        let devices: Vec<Shared> = lock(&self.devices).drain().map(|(_, d)| d).collect();
        for device in devices {
            let close = async move {
                let _ = device.lock().await.disconnect().await;
            };
            let _ = tokio::time::timeout(Duration::from_secs(5), close).await;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn args_round_trip() {
        let args = PluginArgs {
            log_dir: Some("logs".into()),
            config_dir: Some("cfg dir".into()),
        };
        let parsed = PluginArgs::parse(["--verbose".to_owned()].into_iter().chain(args.to_args()));
        assert_eq!(parsed, args);
        assert_eq!(PluginArgs::parse(Vec::new()), PluginArgs::default());
    }
}
