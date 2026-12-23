//! The simulator as a driver plugin: a reference plugin, and the one the
//! plugin protocol is tested with.
//!
//! `--exit-after <seconds>` makes the process quit on its own, to test how
//! the app copes with a plugin that dies.

use std::time::Duration;

use latticecut_sim::{SimConfig, SimDriver};

#[tokio::main(flavor = "current_thread")]
async fn main() -> std::io::Result<()> {
    let args: Vec<String> = std::env::args().collect();
    let exit_after = args
        .iter()
        .position(|a| a == "--exit-after")
        .and_then(|i| args.get(i + 1))
        .and_then(|s| s.parse::<f64>().ok());
    if let Some(secs) = exit_after {
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_secs_f64(secs));
            std::process::exit(3);
        });
    }
    latticecut_plugin::serve(SimDriver::new(SimConfig::default())).await
}
