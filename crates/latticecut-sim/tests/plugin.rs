//! The simulator run as a driver plugin (`latticecut-sim-plugin`), driven
//! through `latticecut_plugin::PluginDriver` like the app drives it.

use std::path::Path;

use latticecut_device::{
    job_control, ConnectionState, CutJob, Device, DeviceError, DeviceEvent, Driver, DriverRegistry,
    JobStage, Material, MaterialState, ParamKind, ParamValues, Pass, Point, Rect, Size, ToolKind,
};
use latticecut_plugin::{find_plugins, InstalledPlugin, PluginDriver, PluginOptions};
use latticecut_sim::{SimConfig, SimDriver, PARAM_SPEED};
use tokio::sync::broadcast;

const EXE: &str = env!("CARGO_BIN_EXE_latticecut-sim-plugin");

/// Writes a plugin folder for the simulator plugin and loads it.
fn install(dir: &Path, args: &[&str], protocol: u32) -> InstalledPlugin {
    let args: Vec<String> = args.iter().map(|a| format!("'{a}'")).collect();
    std::fs::write(
        dir.join("plugin.toml"),
        format!(
            "id = 'sim'\ndisplay_name = 'Plugin simulator'\nexec = '{EXE}'\nargs = [{}]\nprotocol = {protocol}\n",
            args.join(", ")
        ),
    )
    .unwrap();
    let (mut found, errors) = find_plugins(&[dir.to_owned()]);
    assert!(errors.is_empty(), "{errors:?}");
    found.remove(0)
}

fn job() -> CutJob {
    let square = vec![
        Point::new(1.0, 1.0),
        Point::new(1.5, 1.0),
        Point::new(1.5, 1.5),
        Point::new(1.0, 1.5),
        Point::new(1.0, 1.0),
    ];
    CutJob {
        name: "Mat 1".into(),
        material: Material {
            key: "cardstock".into(),
            name: "Cardstock".into(),
            force: 150.0,
        },
        mat_size: Size::new(12.0, 12.0),
        paper_area: Rect::new(0.0, 0.0, 12.0, 12.0),
        passes: vec![Pass {
            tool: ToolKind::Blade,
            force: None,
            paths: vec![square],
        }],
        alignment: None,
    }
}

/// The simulator's fastest speed setting.
fn fast() -> ParamValues {
    let params = SimDriver::new(SimConfig::default()).connection_params();
    let spec = params.iter().find(|p| p.key == PARAM_SPEED).unwrap();
    let ParamKind::Choice { options } = &spec.kind else {
        panic!("speed is a choice");
    };
    let fastest = options.last().unwrap().clone();
    ParamValues::from([(PARAM_SPEED.to_owned(), fastest)])
}

/// Stages until the job ends, answering each prompt with `answer`.
async fn follow(mut events: broadcast::Receiver<DeviceEvent>, answer: impl Fn()) -> Vec<JobStage> {
    let mut stages = Vec::new();
    while let Ok(event) = events.recv().await {
        let DeviceEvent::Stage(stage) = event else {
            continue;
        };
        if matches!(stage, JobStage::Waiting { .. }) {
            answer();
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
}

async fn connect(plugin: InstalledPlugin) -> (PluginDriver, Box<dyn Device>) {
    let driver = PluginDriver::new(plugin, PluginOptions::default());
    driver.launch().await.unwrap();
    let devices = driver.discover().await.unwrap();
    assert_eq!(devices.len(), 1);
    assert_eq!(devices[0].driver, "sim");
    let device = driver.connect(&devices[0], &fast()).await.unwrap();
    (driver, device)
}

#[tokio::test]
async fn runs_a_job_through_the_plugin() {
    let tmp = tempfile::tempdir().unwrap();
    let plugin = install(tmp.path(), &[], latticecut_plugin::PROTOCOL_VERSION);
    let (driver, mut device) = connect(plugin).await;
    assert_eq!(driver.display_name(), "Plugin simulator");
    assert_eq!(driver.connection_params().len(), 2, "learned from hello");
    assert_eq!(device.status().connection, ConnectionState::Connected);
    assert!(device.capabilities().loads_material);

    let (handle, control) = job_control();
    let answer = handle.clone();
    let stages = tokio::spawn(follow(device.subscribe(), move || answer.confirm()));
    let report = device.run_job(&job(), control).await.unwrap();
    assert_eq!(report.passes, 1);
    assert!((report.path_length - 2.0).abs() < 1e-9);
    let stages = stages.await.unwrap();
    assert!(stages.iter().any(|s| matches!(s, JobStage::Running { .. })));
    assert_eq!(stages.last(), Some(&JobStage::Done));
    assert_eq!(device.status().material, MaterialState::Empty);
    device.disconnect().await.unwrap();
}

#[tokio::test]
async fn abort_reaches_the_plugin() {
    let tmp = tempfile::tempdir().unwrap();
    let plugin = install(tmp.path(), &[], latticecut_plugin::PROTOCOL_VERSION);
    let (_driver, mut device) = connect(plugin).await;
    let (handle, control) = job_control();
    let answer = handle.clone();
    let stages = tokio::spawn(follow(device.subscribe(), move || answer.abort()));
    let result = device.run_job(&job(), control).await;
    assert_eq!(result, Err(DeviceError::Aborted));
    assert_eq!(stages.await.unwrap().last(), Some(&JobStage::Aborted));
}

#[tokio::test]
async fn a_plugin_that_dies_fails_the_job_and_is_restarted() {
    let tmp = tempfile::tempdir().unwrap();
    let plugin = install(
        tmp.path(),
        &["--exit-after", "1.5"],
        latticecut_plugin::PROTOCOL_VERSION,
    );
    let (driver, mut device) = connect(plugin).await;
    let (handle, control) = job_control();
    // Never confirm: the job waits on the load prompt until the plugin dies.
    let _keep = handle;
    let err = device.run_job(&job(), control).await.unwrap_err();
    assert!(err.to_string().contains("stopped"), "{err}");
    assert_eq!(device.status().connection, ConnectionState::Error);
    device.disconnect().await.unwrap();
    assert_eq!(driver.discover().await.unwrap().len(), 1, "started again");
}

#[tokio::test]
async fn bad_plugins_report_errors_from_discovery() {
    let tmp = tempfile::tempdir().unwrap();
    let wrong = tmp.path().join("wrong");
    std::fs::create_dir(&wrong).unwrap();
    let plugin = install(&wrong, &[], latticecut_plugin::PROTOCOL_VERSION + 1);
    let mut missing = plugin.clone();
    missing.manifest.id = "missing".into();
    missing.manifest.exec = "no-such-plugin".into();
    missing.manifest.protocol = latticecut_plugin::PROTOCOL_VERSION;

    let mut registry = DriverRegistry::new();
    registry.register(PluginDriver::new(plugin, PluginOptions::default()));
    registry.register(PluginDriver::new(missing, PluginOptions::default()));
    let (devices, errors) = registry.discover().await;
    assert!(devices.is_empty());
    let ids: Vec<_> = errors.iter().map(|(id, _)| id.as_str()).collect();
    assert_eq!(ids, ["sim", "missing"]);
    assert!(
        errors[0].1.to_string().contains("protocol"),
        "{}",
        errors[0].1
    );
    assert!(
        errors[1].1.to_string().contains("couldn't start"),
        "{}",
        errors[1].1
    );
}
