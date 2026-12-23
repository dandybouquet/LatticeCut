//! A simulated cutting device.
//!
//! Implements the `latticecut-device` traits without hardware, so the app and the
//! job flow can be developed and tested end to end. It appears as
//! "Simulator" in the device picker.
//!
//! The simulated machine has two tool slots, needs material loaded and
//! measured, waits for a start confirmation, moves at a fixed speed, and
//! records every path it runs in a [`TraceEntry`] list. It can report its
//! position and progress, or (like simpler machines) only whether it is busy.

use std::time::Duration;

use async_trait::async_trait;
use latticecut_device::{
    mean_edge, Alignment, AlignmentResult, Capabilities, ConnectionState, CutJob, Device,
    DeviceError, DeviceEvent, DeviceInfo, DeviceStatus, Driver, JobControl, JobReport, JobStage,
    LogEntry, LogLevel, MarkResult, MaterialState, MotionState, ParamKind, ParamSpec, ParamValues,
    Point, Prompt, Result, Size, ToolKind, ToolSlot,
};
use tokio::sync::broadcast;
use tokio::time::Instant;

/// Driver id of the simulator.
pub const DRIVER_ID: &str = "sim";

/// Progress events are sent at most this often (as a fraction of the job).
const PROGRESS_STEP: f64 = 0.01;

/// Motion is simulated in sleeps of at least this long; the reported position
/// updates once per sleep.
const MIN_SLEEP: Duration = Duration::from_millis(50);

/// Connection parameter: what the simulated machine reports.
pub const PARAM_FEEDBACK: &str = "feedback";
/// Connection parameter: how fast it runs.
pub const PARAM_SPEED: &str = "speed";

const FEEDBACK_FULL: &str = "Position and progress";
const FEEDBACK_BUSY: &str = "Busy only";
const SPEED_REAL: &str = "Real time";
const SPEED_FAST: &str = "10× faster";

/// Timing, feedback and fault settings for the simulator.
#[derive(Debug, Clone, PartialEq)]
pub struct SimConfig {
    /// Tool-down speed, inches per second.
    pub speed: f64,
    /// Tool-up travel speed, inches per second.
    pub travel_speed: f64,
    /// Time to load or unload the material.
    pub load_time: Duration,
    /// Time to measure the material.
    pub measure_time: Duration,
    /// Whether the tool position is reported while working.
    pub reports_position: bool,
    /// Whether job progress is reported; without it, only busy/idle.
    pub reports_progress: bool,
    /// Fail with a simulated fault when this pass starts.
    pub fail_on_pass: Option<usize>,
    /// How far the print is from where the job expects it, inches: the
    /// alignment scans find every line shifted by this much.
    pub print_offset: Point,
}

impl Default for SimConfig {
    fn default() -> Self {
        Self {
            speed: 4.0,
            travel_speed: 10.0,
            load_time: Duration::from_secs(2),
            measure_time: Duration::from_secs(3),
            reports_position: true,
            reports_progress: true,
            fail_on_pass: None,
            print_offset: Point::new(0.02, -0.01),
        }
    }
}

impl SimConfig {
    /// Applies the connect-form choices to a copy of this config.
    fn with_params(&self, params: &ParamValues) -> SimConfig {
        let mut c = self.clone();
        if params.get(PARAM_FEEDBACK).map(String::as_str) == Some(FEEDBACK_BUSY) {
            c.reports_position = false;
            c.reports_progress = false;
        }
        if params.get(PARAM_SPEED).map(String::as_str) == Some(SPEED_FAST) {
            c.speed *= 10.0;
            c.travel_speed *= 10.0;
            c.load_time /= 10;
            c.measure_time /= 10;
        }
        c
    }
}

/// One path the simulator ran.
#[derive(Debug, Clone, PartialEq)]
pub struct TraceEntry {
    /// Index of the pass the path belongs to.
    pub pass: usize,
    /// Tool used.
    pub tool: ToolKind,
    /// Force used, in grams-force.
    pub force: f64,
    /// Points visited, in order.
    pub path: Vec<Point>,
}

/// Driver that offers a single simulated device.
#[derive(Debug, Clone, Default)]
pub struct SimDriver {
    config: SimConfig,
}

impl SimDriver {
    /// Creates a driver whose devices use `config` (adjusted by the connect
    /// form's choices).
    pub fn new(config: SimConfig) -> Self {
        Self { config }
    }
}

#[async_trait]
impl Driver for SimDriver {
    fn id(&self) -> &str {
        DRIVER_ID
    }

    fn display_name(&self) -> &str {
        "Simulator"
    }

    async fn discover(&self) -> Result<Vec<DeviceInfo>> {
        Ok(vec![DeviceInfo {
            driver: DRIVER_ID.into(),
            id: "sim-0".into(),
            label: "Simulated cutter".into(),
        }])
    }

    fn connection_params(&self) -> Vec<ParamSpec> {
        vec![
            ParamSpec {
                key: PARAM_FEEDBACK.into(),
                label: "Feedback".into(),
                kind: ParamKind::Choice {
                    options: vec![FEEDBACK_FULL.into(), FEEDBACK_BUSY.into()],
                },
                required: false,
                help: Some(
                    "\"Busy only\" behaves like a machine that can't report position or progress."
                        .into(),
                ),
                shown_when: None,
            },
            ParamSpec {
                key: PARAM_SPEED.into(),
                label: "Speed".into(),
                kind: ParamKind::Choice {
                    options: vec![SPEED_REAL.into(), SPEED_FAST.into()],
                },
                required: false,
                help: None,
                shown_when: None,
            },
        ]
    }

    async fn connect(&self, info: &DeviceInfo, params: &ParamValues) -> Result<Box<dyn Device>> {
        if info.driver != DRIVER_ID {
            return Err(DeviceError::UnknownDriver(info.driver.clone()));
        }
        Ok(Box::new(SimDevice::new(
            info.clone(),
            self.config.with_params(params),
        )))
    }
}

/// A connected simulated device.
#[derive(Debug)]
pub struct SimDevice {
    info: DeviceInfo,
    config: SimConfig,
    status: DeviceStatus,
    events: broadcast::Sender<DeviceEvent>,
    /// Tool loaded in each slot of [`SimDevice::capabilities`].
    loaded: Vec<Option<ToolKind>>,
    head: Point,
    trace: Vec<TraceEntry>,
}

/// Where the job is, for progress reporting.
struct Progress {
    total: f64,
    done: f64,
    reported: f64,
    pass: usize,
    passes: usize,
    path: usize,
}

impl SimDevice {
    /// Creates a connected device. Slot 1 starts with a pen, slot 2 with a
    /// blade.
    pub fn new(info: DeviceInfo, config: SimConfig) -> Self {
        let (events, _) = broadcast::channel(1024);
        let head = Point::new(0.0, 0.0);
        Self {
            info,
            status: DeviceStatus {
                connection: ConnectionState::Connected,
                position: config.reports_position.then_some(head),
                ..DeviceStatus::default()
            },
            config,
            events,
            loaded: vec![Some(ToolKind::Pen), Some(ToolKind::Blade)],
            head,
            trace: Vec::new(),
        }
    }

    /// Paths run by the last job, in order.
    pub fn trace(&self) -> &[TraceEntry] {
        &self.trace
    }

    fn emit(&self, event: DeviceEvent) {
        // No subscribers is fine.
        let _ = self.events.send(event);
    }

    fn stage(&self, stage: JobStage) {
        self.emit(DeviceEvent::Stage(stage));
    }

    fn log(&self, level: LogLevel, message: impl Into<String>) {
        self.emit(DeviceEvent::Log(LogEntry {
            level,
            message: message.into(),
        }));
    }

    fn update(&mut self, change: impl FnOnce(&mut DeviceStatus)) {
        change(&mut self.status);
        self.emit(DeviceEvent::Status(self.status.clone()));
    }

    /// Moves the head, reporting the new position if this device does.
    fn move_head(&mut self, to: Point) {
        self.head = to;
        if self.config.reports_position {
            self.update(|s| s.position = Some(to));
        }
    }

    async fn ask(&self, control: &mut JobControl, prompt: Prompt) -> Result<()> {
        control.clear_pending();
        self.stage(JobStage::Waiting { prompt });
        control.confirmed().await
    }

    /// Makes sure `tool` is in a slot, prompting for a change if not.
    async fn ensure_tool(&mut self, control: &mut JobControl, tool: ToolKind) -> Result<()> {
        if self.loaded.contains(&Some(tool)) {
            return Ok(());
        }
        let caps = self.capabilities();
        let slot = caps
            .slot_for(tool)
            .ok_or_else(|| DeviceError::Unsupported(format!("{tool:?} tool")))?;
        let prompt = Prompt::ChangeTool {
            slot: caps.tool_slots[slot].name.clone(),
            tool,
        };
        self.ask(control, prompt).await?;
        self.loaded[slot] = Some(tool);
        Ok(())
    }

    /// Sends a running stage: with progress and path if this device reports
    /// them, else just "running".
    fn report_running(&mut self, p: &mut Progress, force: bool) {
        if !self.config.reports_progress {
            if force {
                self.stage(JobStage::Running {
                    pass: p.pass,
                    passes: p.passes,
                    progress: None,
                    path: None,
                });
            }
            return;
        }
        let progress = if p.total > 0.0 { p.done / p.total } else { 1.0 };
        if !force && progress - p.reported < PROGRESS_STEP {
            return;
        }
        p.reported = progress;
        self.update(|s| s.progress = Some(progress));
        self.stage(JobStage::Running {
            pass: p.pass,
            passes: p.passes,
            progress: Some(progress),
            path: Some(p.path),
        });
    }

    async fn execute(&mut self, job: &CutJob, control: &mut JobControl) -> Result<JobReport> {
        let started = Instant::now();
        self.stage(JobStage::Preparing);

        self.ask(control, Prompt::LoadMaterial).await?;
        self.update(|s| s.material = MaterialState::Loading);
        control.sleep(self.config.load_time).await?;
        self.stage(JobStage::Measuring);
        self.update(|s| s.material = MaterialState::Measuring);
        control.sleep(self.config.measure_time).await?;
        self.update(|s| s.material = MaterialState::Loaded);

        self.ask(control, Prompt::PressStart).await?;

        let mut alignment = match &job.alignment {
            Some(a) => Some(self.align(a, control).await?),
            None => None,
        };
        // Cut where the print actually is.
        let corrected;
        let job = match alignment.as_mut() {
            Some(result) => {
                let offset = job
                    .alignment
                    .as_ref()
                    .map_or(Point::new(0.0, 0.0), |a| a.offset);
                let correction = result.correction().then_shift(offset);
                result.applied = Some(correction);
                corrected = job.corrected(correction);
                &corrected
            }
            None => job,
        };

        let mut p = Progress {
            total: job.length(),
            done: 0.0,
            reported: 0.0,
            pass: 0,
            passes: job.passes.len(),
            path: 0,
        };
        let reports_progress = self.config.reports_progress;
        self.update(|s| {
            s.motion = MotionState::Busy;
            s.progress = reports_progress.then_some(0.0);
        });
        self.report_running(&mut p, true);
        for (index, pass) in job.passes.iter().enumerate() {
            if self.config.fail_on_pass == Some(index) {
                return Err(DeviceError::Device(format!(
                    "simulated fault at pass {index}"
                )));
            }
            self.ensure_tool(control, pass.tool).await?;
            p.pass = index;
            let force = job.force_for(pass);
            self.update(|s| s.tool = Some(pass.tool));
            self.log(
                LogLevel::Info,
                format!("pass {index}: {:?} at {force} gf", pass.tool),
            );
            for path in &pass.paths {
                self.report_running(&mut p, true);
                // Travel to the start of the path, tool up.
                control
                    .sleep(travel_time(self.head, path[0], &self.config))
                    .await?;
                self.move_head(path[0]);
                let mut pending = Duration::ZERO;
                for seg in path.windows(2) {
                    let len = seg[0].distance(seg[1]);
                    pending += Duration::from_secs_f64(len / self.config.speed);
                    p.done += len;
                    if pending >= MIN_SLEEP {
                        control.sleep(std::mem::take(&mut pending)).await?;
                        self.move_head(seg[1]);
                        self.report_running(&mut p, false);
                    }
                }
                control.sleep(pending).await?;
                self.move_head(*path.last().expect("validated: >= 2 points"));
                self.trace.push(TraceEntry {
                    pass: index,
                    tool: pass.tool,
                    force,
                    path: path.clone(),
                });
                p.path += 1;
            }
        }
        p.path = p.path.saturating_sub(1);
        p.done = p.total;
        self.report_running(&mut p, true);
        self.update(|s| s.motion = MotionState::Idle);

        self.ask(control, Prompt::UnloadMaterial).await?;
        self.stage(JobStage::Unloading);
        self.update(|s| s.material = MaterialState::Unloading);
        control.sleep(self.config.load_time).await?;
        self.move_head(Point::new(0.0, 0.0));
        self.update(|s| {
            s.material = MaterialState::Empty;
            s.progress = None;
        });

        Ok(JobReport {
            passes: job.passes.len(),
            path_length: p.total,
            elapsed_secs: started.elapsed().as_secs_f64(),
            alignment,
        })
    }

    /// Print alignment: runs every mark's scans. Each scan sees the line it
    /// crosses at its center, shifted by [`SimConfig::print_offset`], if
    /// that lies between its start and end.
    async fn align(
        &mut self,
        alignment: &Alignment,
        control: &mut JobControl,
    ) -> Result<AlignmentResult> {
        let offset = self.config.print_offset;
        let mut marks = Vec::new();
        for (index, mark) in alignment.marks.iter().enumerate() {
            self.stage(JobStage::Aligning {
                mark: index,
                marks: alignment.marks.len(),
            });
            let line = Point::new(mark.expected.x + offset.x, mark.expected.y + offset.y);
            let mut edges = [Vec::new(), Vec::new()];
            for (axis, scans) in [&mark.x_scans, &mark.y_scans].into_iter().enumerate() {
                for scan in scans {
                    control
                        .sleep(travel_time(self.head, scan.start, &self.config))
                        .await?;
                    self.move_head(scan.start);
                    let (a, b, target) = if axis == 0 {
                        (scan.start.x, scan.end.x, line.x)
                    } else {
                        (scan.start.y, scan.end.y, line.y)
                    };
                    let hit = (a.min(b)..=a.max(b)).contains(&target);
                    let stop = if !hit {
                        scan.end
                    } else if axis == 0 {
                        Point::new(target, scan.start.y)
                    } else {
                        Point::new(scan.start.x, target)
                    };
                    control
                        .sleep(Duration::from_secs_f64(
                            scan.start.distance(stop) / self.config.speed,
                        ))
                        .await?;
                    self.move_head(stop);
                    edges[axis].push(hit.then_some(target));
                }
            }
            let found = Point::new(
                mean_edge(&mark.name, "x", &edges[0])?,
                mean_edge(&mark.name, "y", &edges[1])?,
            );
            marks.push(MarkResult {
                name: mark.name.clone(),
                expected: mark.expected,
                found,
            });
        }
        let result = AlignmentResult::new(marks);
        self.log(
            LogLevel::Info,
            format!(
                "print alignment: off by {:+.4}, {:+.4} in",
                result.error.x, result.error.y
            ),
        );
        Ok(result)
    }
}

fn travel_time(from: Point, to: Point, config: &SimConfig) -> Duration {
    Duration::from_secs_f64(from.distance(to) / config.travel_speed)
}

#[async_trait]
impl Device for SimDevice {
    fn info(&self) -> &DeviceInfo {
        &self.info
    }

    fn capabilities(&self) -> Capabilities {
        Capabilities {
            mat_sizes: vec![Size::new(12.0, 12.0), Size::new(12.0, 24.0)],
            tool_slots: vec![
                ToolSlot {
                    name: "Slot 1".into(),
                    kinds: vec![ToolKind::Pen, ToolKind::Scorer],
                },
                ToolSlot {
                    name: "Slot 2".into(),
                    kinds: vec![ToolKind::Blade, ToolKind::Scorer],
                },
            ],
            force_range: Some((10.0, 1500.0)),
            loads_material: true,
            has_start_button: false,
            reports_position: self.config.reports_position,
            reports_progress: self.config.reports_progress,
            scans: true,
        }
    }

    fn status(&self) -> DeviceStatus {
        self.status.clone()
    }

    fn subscribe(&self) -> broadcast::Receiver<DeviceEvent> {
        self.events.subscribe()
    }

    async fn run_job(&mut self, job: &CutJob, mut control: JobControl) -> Result<JobReport> {
        if self.status.connection != ConnectionState::Connected {
            return Err(DeviceError::NotConnected);
        }
        job.validate(&self.capabilities())?;
        self.trace.clear();
        self.update(|s| s.error = None);

        let result = self.execute(job, &mut control).await;
        match &result {
            Ok(_) => self.stage(JobStage::Done),
            Err(DeviceError::Aborted) => {
                self.log(LogLevel::Warn, "job aborted");
                self.stage(JobStage::Aborted);
            }
            Err(e) => {
                let message = e.to_string();
                self.log(LogLevel::Error, &message);
                self.update(|s| s.error = Some(message.clone()));
                self.stage(JobStage::Failed { message });
            }
        }
        self.update(|s| {
            s.motion = MotionState::Idle;
            s.progress = None;
        });
        result
    }

    async fn disconnect(&mut self) -> Result<()> {
        self.update(|s| *s = DeviceStatus::default());
        Ok(())
    }

    fn diagnostics(&self) -> Option<serde_json::Value> {
        Some(serde_json::json!({
            "head": [self.head.x, self.head.y],
            "loaded": self.loaded,
            "trace_paths": self.trace.len(),
        }))
    }
}
