//! The host side: a plugin executable as an [`latticecut_device::Driver`].

use std::collections::HashMap;
use std::fmt;
use std::path::PathBuf;
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use latticecut_device::{
    Capabilities, ConnectionState, CutJob, Device, DeviceError, DeviceEvent, DeviceInfo,
    DeviceStatus, Driver, JobControl, JobReport, ParamSpec, ParamValues, Result,
};
use serde::de::DeserializeOwned;
use serde::Serialize;
use serde_json::Value;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, Command};
use tokio::sync::{broadcast, mpsc, oneshot};

use crate::manifest::InstalledPlugin;
use crate::serve::PluginArgs;
use crate::wire::{self, Message};
use crate::PROTOCOL_VERSION;

/// How long a plugin has to answer `hello` after starting.
const HELLO_TIMEOUT: Duration = Duration::from_secs(10);

/// Events kept for a device the host has not registered yet.
const MAX_ORPHAN_EVENTS: usize = 1024;

/// Receives each line a plugin writes to stderr, with the plugin's id.
pub type StderrSink = Arc<dyn Fn(&str, &str) + Send + Sync>;

/// How the host starts plugins.
#[derive(Clone, Default)]
pub struct PluginOptions {
    /// Passed as `--log-dir`.
    pub log_dir: Option<PathBuf>,
    /// Each plugin gets `<config_root>/<plugin id>` as `--config-dir`.
    pub config_root: Option<PathBuf>,
    /// Where plugin stderr goes; printed to this process's stderr if unset.
    pub stderr: Option<StderrSink>,
}

impl fmt::Debug for PluginOptions {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PluginOptions")
            .field("log_dir", &self.log_dir)
            .field("config_root", &self.config_root)
            .finish_non_exhaustive()
    }
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// Where a device's events go on the host.
#[derive(Clone)]
struct Sink {
    events: broadcast::Sender<DeviceEvent>,
    status: Arc<Mutex<DeviceStatus>>,
}

impl Sink {
    fn deliver(&self, event: DeviceEvent) {
        if let DeviceEvent::Status(s) = &event {
            *lock(&self.status) = s.clone();
        }
        let _ = self.events.send(event);
    }
}

type Reply = std::result::Result<Value, DeviceError>;

/// State shared between a link and its reader task.
#[derive(Default)]
struct Shared {
    alive: AtomicBool,
    pending: Mutex<HashMap<u64, oneshot::Sender<Reply>>>,
    devices: Mutex<HashMap<u64, Sink>>,
    orphans: Mutex<HashMap<u64, Vec<DeviceEvent>>>,
}

impl Shared {
    fn dispatch(&self, msg: Message) {
        match (msg.id, msg.method.as_deref()) {
            (Some(id), None) => {
                let Some(tx) = lock(&self.pending).remove(&id) else {
                    return;
                };
                let reply = match msg.error {
                    Some(e) => Err(e.into()),
                    None => Ok(msg.result.unwrap_or(Value::Null)),
                };
                let _ = tx.send(reply);
            }
            (None, Some(wire::EVENT)) => {
                let Some(Ok(p)) = msg.params.map(serde_json::from_value::<wire::EventParams>)
                else {
                    return;
                };
                let sink = lock(&self.devices).get(&p.device).cloned();
                match sink {
                    Some(sink) => sink.deliver(p.event),
                    None => {
                        let mut orphans = lock(&self.orphans);
                        let queue = orphans.entry(p.device).or_default();
                        if queue.len() < MAX_ORPHAN_EVENTS {
                            queue.push(p.event);
                        }
                    }
                }
            }
            _ => {} // The host answers no requests.
        }
    }

    /// The plugin's output ended: fail what is waiting and mark every
    /// device as failed.
    fn stopped(&self, plugin: &str) {
        let message = format!("driver plugin {plugin} stopped");
        {
            let mut pending = lock(&self.pending);
            self.alive.store(false, Ordering::SeqCst);
            for (_, tx) in pending.drain() {
                let _ = tx.send(Err(DeviceError::Device(message.clone())));
            }
        }
        let sinks: Vec<Sink> = lock(&self.devices).drain().map(|(_, s)| s).collect();
        for sink in sinks {
            let mut status = lock(&sink.status).clone();
            status.connection = ConnectionState::Error;
            status.error = Some(message.clone());
            sink.deliver(DeviceEvent::Status(status));
        }
    }
}

/// A running plugin process.
struct Link {
    plugin: String,
    out: mpsc::UnboundedSender<String>,
    shared: Arc<Shared>,
    next_id: AtomicU64,
    /// Killed when the link is dropped.
    _child: Child,
}

impl Link {
    /// Starts the plugin and says hello.
    async fn spawn(
        plugin: &InstalledPlugin,
        options: &PluginOptions,
    ) -> Result<(Arc<Self>, wire::Hello)> {
        let id = plugin.manifest.id.clone();
        let fail = |what: &str, e: &dyn fmt::Display| {
            DeviceError::Device(format!("driver plugin {id}: {what}: {e}"))
        };
        if plugin.manifest.protocol != PROTOCOL_VERSION {
            return Err(DeviceError::Unsupported(format!(
                "driver plugin {id} speaks protocol {}, LatticeCut speaks {PROTOCOL_VERSION}",
                plugin.manifest.protocol
            )));
        }
        let args = PluginArgs {
            log_dir: options.log_dir.clone(),
            config_dir: options.config_root.as_ref().map(|r| r.join(&id)),
        };
        let exe = plugin.executable();
        let mut command = Command::new(&exe);
        command
            .args(&plugin.manifest.args)
            .args(args.to_args())
            .current_dir(&plugin.dir)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        #[cfg(windows)]
        {
            // No console window for the plugin.
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            command.creation_flags(CREATE_NO_WINDOW);
        }
        let mut child = command
            .spawn()
            .map_err(|e| fail(&format!("couldn't start {}", exe.display()), &e))?;
        let (Some(mut stdin), Some(stdout), Some(stderr)) =
            (child.stdin.take(), child.stdout.take(), child.stderr.take())
        else {
            return Err(fail("couldn't start", &"no pipes"));
        };

        let (out, mut outgoing) = mpsc::unbounded_channel::<String>();
        tokio::spawn(async move {
            while let Some(mut line) = outgoing.recv().await {
                line.push('\n');
                if stdin.write_all(line.as_bytes()).await.is_err() || stdin.flush().await.is_err() {
                    break;
                }
            }
        });

        let shared = Arc::new(Shared::default());
        shared.alive.store(true, Ordering::SeqCst);
        let reader = shared.clone();
        let name = id.clone();
        tokio::spawn(async move {
            let mut lines = BufReader::new(stdout).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                match serde_json::from_str::<Message>(&line) {
                    Ok(msg) => reader.dispatch(msg),
                    Err(e) => eprintln!("driver plugin {name}: bad message: {e}"),
                }
            }
            reader.stopped(&name);
        });

        let sink = options.stderr.clone();
        let name = id.clone();
        tokio::spawn(async move {
            let mut lines = BufReader::new(stderr).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                match &sink {
                    Some(sink) => sink(&name, &line),
                    None => eprintln!("[{name}] {line}"),
                }
            }
        });

        let link = Arc::new(Self {
            plugin: id.clone(),
            out,
            shared,
            next_id: AtomicU64::new(1),
            _child: child,
        });
        let hello = wire::HelloParams {
            protocol: PROTOCOL_VERSION,
        };
        let hello: wire::Hello = tokio::time::timeout(HELLO_TIMEOUT, link.call(wire::HELLO, hello))
            .await
            .map_err(|_| fail("no answer", &"timed out"))??;
        if hello.protocol != PROTOCOL_VERSION {
            return Err(DeviceError::Unsupported(format!(
                "driver plugin {id} speaks protocol {}, LatticeCut speaks {PROTOCOL_VERSION}",
                hello.protocol
            )));
        }
        if hello.id != id {
            return Err(fail("wrong driver", &format!("{} is not {id}", hello.id)));
        }
        Ok((link, hello))
    }

    fn alive(&self) -> bool {
        self.shared.alive.load(Ordering::SeqCst)
    }

    async fn call<T: DeserializeOwned>(&self, method: &str, params: impl Serialize) -> Result<T> {
        let params =
            serde_json::to_value(params).map_err(|e| DeviceError::Device(e.to_string()))?;
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let (tx, rx) = oneshot::channel();
        {
            let mut pending = lock(&self.shared.pending);
            if !self.alive() {
                return Err(self.not_running());
            }
            pending.insert(id, tx);
        }
        if self
            .out
            .send(Message::request(id, method, params).to_line())
            .is_err()
        {
            lock(&self.shared.pending).remove(&id);
            return Err(self.not_running());
        }
        let value = rx.await.map_err(|_| self.not_running())??;
        serde_json::from_value(value).map_err(|e| {
            DeviceError::Device(format!(
                "driver plugin {}: bad {method} reply: {e}",
                self.plugin
            ))
        })
    }

    fn notify(&self, method: &str, device: u64) {
        let msg = Message::notification(method, serde_json::json!({ "device": device }));
        let _ = self.out.send(msg.to_line());
    }

    fn not_running(&self) -> DeviceError {
        DeviceError::Device(format!("driver plugin {} is not running", self.plugin))
    }

    /// Starts routing `device`'s events, including any that arrived first.
    fn register(&self, device: u64, status: DeviceStatus) -> Sink {
        let (events, _) = broadcast::channel(256);
        let sink = Sink {
            events,
            status: Arc::new(Mutex::new(status)),
        };
        let mut devices = lock(&self.shared.devices);
        for event in lock(&self.shared.orphans)
            .remove(&device)
            .unwrap_or_default()
        {
            sink.deliver(event);
        }
        devices.insert(device, sink.clone());
        sink
    }

    fn unregister(&self, device: u64) {
        lock(&self.shared.devices).remove(&device);
    }
}

/// A driver plugin, registered with the app like a built-in driver.
///
/// The plugin process starts on [`PluginDriver::launch`] or the first
/// request, and is started again if it has stopped.
pub struct PluginDriver {
    plugin: InstalledPlugin,
    options: PluginOptions,
    link: tokio::sync::Mutex<Option<Arc<Link>>>,
    params: Mutex<Vec<ParamSpec>>,
}

impl fmt::Debug for PluginDriver {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PluginDriver")
            .field("plugin", &self.plugin)
            .finish_non_exhaustive()
    }
}

impl PluginDriver {
    /// A driver for `plugin`; nothing is started yet.
    pub fn new(plugin: InstalledPlugin, options: PluginOptions) -> Self {
        Self {
            plugin,
            options,
            link: tokio::sync::Mutex::new(None),
            params: Mutex::new(Vec::new()),
        }
    }

    /// The plugin this driver runs.
    pub fn plugin(&self) -> &InstalledPlugin {
        &self.plugin
    }

    /// Starts the plugin if it isn't running, and learns its connect form.
    ///
    /// # Errors
    ///
    /// If the plugin can't be started or doesn't answer correctly.
    pub async fn launch(&self) -> Result<()> {
        self.link().await.map(|_| ())
    }

    async fn link(&self) -> Result<Arc<Link>> {
        let mut slot = self.link.lock().await;
        if let Some(link) = slot.as_ref().filter(|l| l.alive()) {
            return Ok(link.clone());
        }
        let (link, hello) = Link::spawn(&self.plugin, &self.options).await?;
        *lock(&self.params) = hello.connection_params;
        *slot = Some(link.clone());
        Ok(link)
    }
}

#[async_trait]
impl Driver for PluginDriver {
    fn id(&self) -> &str {
        &self.plugin.manifest.id
    }

    fn display_name(&self) -> &str {
        &self.plugin.manifest.display_name
    }

    async fn discover(&self) -> Result<Vec<DeviceInfo>> {
        let link = self.link().await?;
        let mut devices: Vec<DeviceInfo> = link.call(wire::DISCOVER, Value::Null).await?;
        for d in &mut devices {
            d.driver = self.plugin.manifest.id.clone();
        }
        Ok(devices)
    }

    fn connection_params(&self) -> Vec<ParamSpec> {
        lock(&self.params).clone()
    }

    async fn connect(&self, info: &DeviceInfo, params: &ParamValues) -> Result<Box<dyn Device>> {
        let link = self.link().await?;
        let request = wire::ConnectParams {
            info: info.clone(),
            params: params.clone(),
        };
        let connected: wire::Connected = link.call(wire::CONNECT, request).await?;
        let sink = link.register(connected.device, connected.status);
        let mut info = connected.info;
        info.driver = self.plugin.manifest.id.clone();
        let mut device = PluginDevice {
            link,
            device: connected.device,
            info,
            capabilities: connected.capabilities,
            sink,
            diagnostics: None,
            closed: false,
        };
        device.refresh_diagnostics().await;
        Ok(Box::new(device))
    }
}

/// A device connected through a driver plugin.
pub struct PluginDevice {
    link: Arc<Link>,
    device: u64,
    info: DeviceInfo,
    capabilities: Capabilities,
    sink: Sink,
    diagnostics: Option<Value>,
    closed: bool,
}

impl fmt::Debug for PluginDevice {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PluginDevice")
            .field("info", &self.info)
            .field("device", &self.device)
            .finish_non_exhaustive()
    }
}

impl PluginDevice {
    async fn refresh_diagnostics(&mut self) {
        let device = wire::DeviceRef {
            device: self.device,
        };
        if let Ok(d) = self.link.call(wire::DIAGNOSTICS, device).await {
            self.diagnostics = d;
        }
    }
}

#[async_trait]
impl Device for PluginDevice {
    fn info(&self) -> &DeviceInfo {
        &self.info
    }

    fn capabilities(&self) -> Capabilities {
        self.capabilities.clone()
    }

    fn status(&self) -> DeviceStatus {
        lock(&self.sink.status).clone()
    }

    fn subscribe(&self) -> broadcast::Receiver<DeviceEvent> {
        self.sink.events.subscribe()
    }

    async fn run_job(&mut self, job: &CutJob, mut control: JobControl) -> Result<JobReport> {
        if self.closed {
            return Err(DeviceError::NotConnected);
        }
        control.check()?;
        let params = wire::JobParams {
            device: self.device,
            job: job.clone(),
        };
        let link = self.link.clone();
        let run = link.call::<JobReport>(wire::RUN_JOB, params);
        tokio::pin!(run);
        let mut aborted = false;
        // Forward the user's answers to the plugin until the job ends.
        let result = loop {
            tokio::select! {
                result = &mut run => break result,
                answer = control.confirmed(), if !aborted => match answer {
                    Ok(()) => link.notify(wire::CONFIRM, self.device),
                    Err(_) => {
                        aborted = true;
                        link.notify(wire::ABORT, self.device);
                    }
                },
            }
        };
        self.refresh_diagnostics().await;
        result
    }

    async fn disconnect(&mut self) -> Result<()> {
        if self.closed {
            return Ok(());
        }
        self.closed = true;
        self.link.unregister(self.device);
        if !self.link.alive() {
            return Ok(()); // The plugin is gone, and the device with it.
        }
        let device = wire::DeviceRef {
            device: self.device,
        };
        self.link.call::<Value>(wire::DISCONNECT, device).await?;
        Ok(())
    }

    fn diagnostics(&self) -> Option<Value> {
        self.diagnostics.clone()
    }
}

impl Drop for PluginDevice {
    fn drop(&mut self) {
        if !self.closed {
            self.link.unregister(self.device);
            self.link.notify(wire::RELEASE, self.device);
        }
    }
}
