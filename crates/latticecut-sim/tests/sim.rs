//! End-to-end job runs against the simulated device.

use std::time::Duration;

use latticecut_device::{
    job_control, Alignment, AlignmentMark, CutJob, Device, DeviceError, DeviceEvent,
    DriverRegistry, JobHandle, JobStage, Material, MaterialState, ParamValues, Pass, Point, Prompt,
    Rect, ScanLine, Size, ToolKind,
};
use latticecut_sim::{SimConfig, SimDriver};
use tokio::sync::broadcast;
use tokio::task::JoinHandle;

fn square(x: f64, y: f64, s: f64) -> Vec<Point> {
    vec![
        Point::new(x, y),
        Point::new(x + s, y),
        Point::new(x + s, y + s),
        Point::new(x, y + s),
        Point::new(x, y),
    ]
}

fn job(passes: Vec<Pass>) -> CutJob {
    CutJob {
        name: "Mat 1".into(),
        material: Material {
            key: "cardstock".into(),
            name: "Cardstock".into(),
            force: 150.0,
        },
        mat_size: Size::new(12.0, 12.0),
        paper_area: Rect::new(0.0, 0.0, 12.0, 12.0),
        passes,
        alignment: None,
    }
}

/// The default (1 in, 1/16 in line) top-left alignment mark and its scans,
/// as `latticecut_core::alignment` lays them out.
fn top_left_mark() -> AlignmentMark {
    let line = |a: (f64, f64), b: (f64, f64)| ScanLine {
        start: Point::new(a.0, a.1),
        end: Point::new(b.0, b.1),
    };
    AlignmentMark {
        name: "Top left".into(),
        expected: Point::new(0.5, 0.5),
        x_scans: vec![
            line((0.25, 1.0), (0.75, 1.0)),
            line((0.75, 1.0), (0.25, 1.0)),
        ],
        y_scans: vec![
            line((1.0, 0.25), (1.0, 0.75)),
            line((1.0, 0.75), (1.0, 0.25)),
        ],
    }
}

fn pass(tool: ToolKind, paths: Vec<Vec<Point>>) -> Pass {
    Pass {
        tool,
        force: None,
        paths,
    }
}

async fn connect(config: SimConfig) -> Box<dyn Device> {
    let mut registry = DriverRegistry::new();
    registry.register(SimDriver::new(config));
    let (devices, errors) = registry.discover().await;
    assert!(errors.is_empty());
    assert_eq!(devices.len(), 1);
    registry
        .connect(&devices[0], &ParamValues::new())
        .await
        .unwrap()
}

/// Confirms every prompt and records every stage until the job ends.
fn auto_confirm(
    mut events: broadcast::Receiver<DeviceEvent>,
    handle: JobHandle,
) -> JoinHandle<Vec<JobStage>> {
    tokio::spawn(async move {
        let mut stages = Vec::new();
        while let Ok(event) = events.recv().await {
            let DeviceEvent::Stage(stage) = event else {
                continue;
            };
            if matches!(stage, JobStage::Waiting { .. }) {
                handle.confirm();
            }
            let end = matches!(
                stage,
                JobStage::Done | JobStage::Aborted | JobStage::Failed { .. }
            );
            stages.push(stage);
            if end {
                break;
            }
        }
        stages
    })
}

fn prompts(stages: &[JobStage]) -> Vec<Prompt> {
    stages
        .iter()
        .filter_map(|s| match s {
            JobStage::Waiting { prompt } => Some(prompt.clone()),
            _ => None,
        })
        .collect()
}

#[tokio::test(start_paused = true)]
async fn print_alignment_finds_the_offset_print() {
    let config = SimConfig {
        print_offset: Point::new(0.03, -0.02),
        ..SimConfig::default()
    };
    let mut device = connect(config).await;
    let (handle, control) = job_control();
    let watcher = auto_confirm(device.subscribe(), handle.clone());
    let mut job = job(vec![pass(ToolKind::Blade, vec![square(3.0, 3.0, 1.0)])]);
    job.alignment = Some(Alignment {
        marks: vec![top_left_mark()],
        offset: Point::new(0.0, 0.0),
    });
    let report = device.run_job(&job, control).await.unwrap();
    let stages = watcher.await.unwrap();

    let start = stages
        .iter()
        .position(|s| {
            matches!(
                s,
                JobStage::Waiting {
                    prompt: Prompt::PressStart
                }
            )
        })
        .unwrap();
    let aligning = stages
        .iter()
        .position(|s| *s == JobStage::Aligning { mark: 0, marks: 1 })
        .expect("an aligning stage");
    let running = stages
        .iter()
        .position(|s| matches!(s, JobStage::Running { .. }))
        .unwrap();
    assert!(start < aligning && aligning < running);

    let result = report.alignment.expect("an alignment result");
    assert_eq!(result.marks.len(), 1);
    assert!((result.error.x - 0.03).abs() < 1e-9, "{result:?}");
    assert!((result.error.y + 0.02).abs() < 1e-9, "{result:?}");
}

#[tokio::test(start_paused = true)]
async fn print_alignment_moves_the_cut_onto_the_print() {
    let config = SimConfig {
        print_offset: Point::new(0.03, -0.02),
        ..SimConfig::default()
    };
    let driver = SimDriver::new(config.clone());
    let info = latticecut_device::Driver::discover(&driver).await.unwrap()[0].clone();
    let mut device = latticecut_sim::SimDevice::new(info, config);
    let (handle, control) = job_control();
    let watcher = auto_confirm(device.subscribe(), handle.clone());
    let mut job = job(vec![pass(ToolKind::Blade, vec![square(3.0, 3.0, 1.0)])]);
    job.alignment = Some(Alignment {
        marks: vec![top_left_mark()],
        offset: Point::new(0.0, 0.0),
    });
    let report = device.run_job(&job, control).await.unwrap();
    watcher.await.unwrap();

    // One mark: the cut moves by its error.
    let first = device.trace()[0].path[0];
    assert!(
        (first.x - 3.03).abs() < 1e-9 && (first.y - 2.98).abs() < 1e-9,
        "{first:?}"
    );
    assert!(report.alignment.unwrap().applied.is_some());
}

#[tokio::test(start_paused = true)]
async fn print_alignment_fails_when_a_mark_is_missing() {
    // So far off that the scans can't reach the lines.
    let config = SimConfig {
        print_offset: Point::new(1.0, 0.0),
        ..SimConfig::default()
    };
    let mut device = connect(config).await;
    let (handle, control) = job_control();
    let watcher = auto_confirm(device.subscribe(), handle.clone());
    let mut job = job(vec![pass(ToolKind::Blade, vec![square(3.0, 3.0, 1.0)])]);
    job.alignment = Some(Alignment {
        marks: vec![top_left_mark()],
        offset: Point::new(0.0, 0.0),
    });
    let err = device.run_job(&job, control).await.unwrap_err();
    assert!(
        err.to_string().contains("Top left mark was not found"),
        "{err}"
    );
    watcher.await.unwrap();
}

#[tokio::test(start_paused = true)]
async fn runs_a_full_job() {
    let mut device = connect(SimConfig::default()).await;
    let (handle, control) = job_control();
    let watcher = auto_confirm(device.subscribe(), handle.clone());

    let job = job(vec![pass(
        ToolKind::Blade,
        vec![square(1.0, 1.0, 1.0), square(3.0, 3.0, 2.0)],
    )]);
    let report = device.run_job(&job, control).await.unwrap();
    let stages = watcher.await.unwrap();

    assert_eq!(report.passes, 1);
    assert!((report.path_length - 12.0).abs() < 1e-9);
    // 12 in at 4 in/s plus travel and load/measure/unload time.
    assert!(report.elapsed_secs > 3.0 + 2.0 + 3.0 + 2.0);

    assert_eq!(
        prompts(&stages),
        [
            Prompt::LoadMaterial,
            Prompt::PressStart,
            Prompt::UnloadMaterial
        ]
    );
    assert_eq!(stages.first(), Some(&JobStage::Preparing));
    assert!(stages.contains(&JobStage::Measuring));
    assert!(stages.contains(&JobStage::Unloading));
    assert_eq!(stages.last(), Some(&JobStage::Done));

    let progress: Vec<f64> = stages
        .iter()
        .filter_map(|s| match s {
            JobStage::Running { progress, .. } => *progress,
            _ => None,
        })
        .collect();
    assert!(progress.windows(2).all(|w| w[0] <= w[1]));
    assert_eq!(progress.last(), Some(&1.0));

    let status = device.status();
    assert_eq!(status.material, MaterialState::Empty);
    assert_eq!(status.progress, None);
}

#[tokio::test(start_paused = true)]
async fn prompts_for_missing_tool() {
    let mut device = connect(SimConfig::default()).await;
    let (handle, control) = job_control();
    let watcher = auto_confirm(device.subscribe(), handle.clone());

    let job = job(vec![
        pass(ToolKind::Scorer, vec![square(1.0, 1.0, 1.0)]),
        pass(ToolKind::Blade, vec![square(1.0, 1.0, 1.0)]),
    ]);
    device.run_job(&job, control).await.unwrap();
    let stages = watcher.await.unwrap();

    // Slot 1 holds a pen, so the scorer goes there; slot 2 keeps its blade.
    assert_eq!(
        prompts(&stages),
        [
            Prompt::LoadMaterial,
            Prompt::PressStart,
            Prompt::ChangeTool {
                slot: "Slot 1".into(),
                tool: ToolKind::Scorer
            },
            Prompt::UnloadMaterial,
        ]
    );
}

#[tokio::test(start_paused = true)]
async fn records_trace_in_order() {
    let config = SimConfig::default();
    let driver = SimDriver::new(config.clone());
    let info = latticecut_device::Driver::discover(&driver).await.unwrap()[0].clone();
    let mut device = latticecut_sim::SimDevice::new(info, config);
    let (handle, control) = job_control();
    let watcher = auto_confirm(device.subscribe(), handle.clone());

    let a = square(1.0, 1.0, 1.0);
    let b = square(5.0, 5.0, 1.0);
    let mut job = job(vec![
        pass(ToolKind::Pen, vec![a.clone()]),
        pass(ToolKind::Blade, vec![b.clone()]),
    ]);
    job.passes[0].force = Some(40.0);
    device.run_job(&job, control).await.unwrap();
    watcher.await.unwrap();

    let trace = device.trace();
    assert_eq!(trace.len(), 2);
    assert_eq!((trace[0].tool, trace[0].force), (ToolKind::Pen, 40.0));
    assert_eq!(trace[0].path, a);
    assert_eq!((trace[1].tool, trace[1].force), (ToolKind::Blade, 150.0));
    assert_eq!(trace[1].path, b);
}

#[tokio::test(start_paused = true)]
async fn abort_while_cutting() {
    let mut device = connect(SimConfig::default()).await;
    let (handle, control) = job_control();
    let mut events = device.subscribe();

    let aborter = tokio::spawn(async move {
        let mut stages = Vec::new();
        while let Ok(event) = events.recv().await {
            let DeviceEvent::Stage(stage) = event else {
                continue;
            };
            match &stage {
                JobStage::Waiting { .. } => handle.confirm(),
                JobStage::Running {
                    progress: Some(p), ..
                } if *p > 0.0 => {
                    handle.abort();
                }
                _ => {}
            }
            let end = matches!(stage, JobStage::Aborted);
            stages.push(stage);
            if end {
                break;
            }
        }
        stages
    });

    let job = job(vec![pass(ToolKind::Blade, vec![square(1.0, 1.0, 10.0)])]);
    let result = device.run_job(&job, control).await;
    let stages = aborter.await.unwrap();

    assert_eq!(result, Err(DeviceError::Aborted));
    assert_eq!(stages.last(), Some(&JobStage::Aborted));
    assert!(!prompts(&stages).contains(&Prompt::UnloadMaterial));
    assert_eq!(device.status().material, MaterialState::Loaded);
}

#[tokio::test(start_paused = true)]
async fn abort_while_waiting_for_load() {
    let mut device = connect(SimConfig::default()).await;
    let (handle, control) = job_control();
    let job = job(vec![pass(ToolKind::Blade, vec![square(1.0, 1.0, 1.0)])]);

    let aborter = tokio::spawn(async move {
        tokio::time::sleep(Duration::from_secs(60)).await;
        handle.abort();
    });
    let result = device.run_job(&job, control).await;
    aborter.await.unwrap();

    assert_eq!(result, Err(DeviceError::Aborted));
    assert_eq!(device.status().material, MaterialState::Empty);
}

#[tokio::test(start_paused = true)]
async fn simulated_fault_fails_job() {
    let mut device = connect(SimConfig {
        fail_on_pass: Some(1),
        ..SimConfig::default()
    })
    .await;
    let (handle, control) = job_control();
    let watcher = auto_confirm(device.subscribe(), handle.clone());

    let job = job(vec![
        pass(ToolKind::Blade, vec![square(1.0, 1.0, 1.0)]),
        pass(ToolKind::Blade, vec![square(3.0, 3.0, 1.0)]),
    ]);
    let result = device.run_job(&job, control).await;
    let stages = watcher.await.unwrap();

    assert!(matches!(result, Err(DeviceError::Device(_))));
    assert!(matches!(stages.last(), Some(JobStage::Failed { .. })));
    assert!(device.status().error.is_some());
}

#[tokio::test(start_paused = true)]
async fn rejects_invalid_job_before_starting() {
    let mut device = connect(SimConfig::default()).await;
    let mut events = device.subscribe();
    let (_handle, control) = job_control();

    let job = job(vec![pass(ToolKind::Blade, vec![square(11.0, 1.0, 2.0)])]);
    let result = device.run_job(&job, control).await;

    assert!(matches!(result, Err(DeviceError::InvalidJob(_))));
    assert!(events.try_recv().is_err(), "no events for a rejected job");
}

#[tokio::test]
async fn registry_rejects_unknown_driver() {
    let mut registry = DriverRegistry::new();
    registry.register(SimDriver::default());
    let info = latticecut_device::DeviceInfo {
        driver: "nope".into(),
        id: "x".into(),
        label: "x".into(),
    };
    let err = registry
        .connect(&info, &ParamValues::new())
        .await
        .err()
        .unwrap();
    assert_eq!(err, DeviceError::UnknownDriver("nope".into()));
}

/// Runs a job with every prompt confirmed, collecting all events.
async fn run_collecting(device: &mut Box<dyn Device>, job: &CutJob) -> Vec<DeviceEvent> {
    let (handle, control) = job_control();
    let mut events = device.subscribe();
    let collector = tokio::spawn(async move {
        let mut out = Vec::new();
        while let Ok(event) = events.recv().await {
            if let DeviceEvent::Stage(JobStage::Waiting { .. }) = &event {
                handle.confirm();
            }
            let end = matches!(event, DeviceEvent::Stage(JobStage::Done));
            out.push(event);
            if end {
                break;
            }
        }
        out
    });
    device.run_job(job, control).await.unwrap();
    collector.await.unwrap()
}

#[tokio::test(start_paused = true)]
async fn reports_position_and_path_progress() {
    let mut device = connect(SimConfig::default()).await;
    let caps = device.capabilities();
    assert!(caps.reports_position && caps.reports_progress);

    let job = job(vec![pass(
        ToolKind::Blade,
        vec![square(1.0, 1.0, 1.0), square(5.0, 5.0, 2.0)],
    )]);
    let events = run_collecting(&mut device, &job).await;

    let positions: Vec<Point> = events
        .iter()
        .filter_map(|e| match e {
            DeviceEvent::Status(s) => s.position,
            _ => None,
        })
        .collect();
    assert!(positions.len() > 10, "position updates while moving");
    assert!(positions.contains(&Point::new(1.0, 1.0)));
    assert!(positions.contains(&Point::new(7.0, 7.0)));
    assert_eq!(
        positions.last(),
        Some(&Point::new(0.0, 0.0)),
        "parks after unload"
    );

    let paths: Vec<usize> = events
        .iter()
        .filter_map(|e| match e {
            DeviceEvent::Stage(JobStage::Running { path, .. }) => *path,
            _ => None,
        })
        .collect();
    assert!(paths.windows(2).all(|w| w[0] <= w[1]));
    assert_eq!((paths.first(), paths.last()), (Some(&0), Some(&1)));
}

#[tokio::test(start_paused = true)]
async fn busy_only_feedback_reports_no_position_or_progress() {
    let mut registry = DriverRegistry::new();
    registry.register(SimDriver::default());
    let info = registry.discover().await.0.remove(0);
    let params: ParamValues = [(
        latticecut_sim::PARAM_FEEDBACK.to_owned(),
        "Busy only".to_owned(),
    )]
    .into_iter()
    .collect();
    let mut device = registry.connect(&info, &params).await.unwrap();
    let caps = device.capabilities();
    assert!(!caps.reports_position && !caps.reports_progress);

    let job = job(vec![pass(ToolKind::Blade, vec![square(1.0, 1.0, 3.0)])]);
    let events = run_collecting(&mut device, &job).await;

    let mut running = 0;
    for e in &events {
        match e {
            DeviceEvent::Status(s) => {
                assert_eq!(s.position, None);
                assert_eq!(s.progress, None);
            }
            DeviceEvent::Stage(JobStage::Running { progress, path, .. }) => {
                running += 1;
                assert_eq!((progress, path), (&None, &None));
            }
            _ => {}
        }
    }
    assert!(running >= 1, "still says it is running");
    assert!(events.iter().any(|e| matches!(
        e,
        DeviceEvent::Status(s) if s.motion == latticecut_device::MotionState::Busy
    )));
}
