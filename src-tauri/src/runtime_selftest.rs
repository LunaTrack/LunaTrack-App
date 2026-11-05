//! Proves an installed copy of the app can open ONNX Runtime sessions.
//!
//! Only in builds with the `runtime-selftest` feature. Windows apps have no
//! console, so the result goes to a file.

use std::fmt::Write as _;
use std::time::Duration;

use tracking::runtime::{ModelSession, Provider, SessionOptions};

/// Our own test graph: its outputs are the first 14 input pixels.
const MODEL: &[u8] = include_bytes!("../../crates/tracking/tests/fixtures/leap.onnx");

/// How long the process stays up after the report, so a script can list which
/// DLLs it really loaded.
const LINGER: Duration = Duration::from_secs(15);

/// Runs the model once and checks the answer.
fn check(provider: Provider) -> Result<(), String> {
    let options = SessionOptions {
        provider,
        cpu_threads: 1,
    };
    let mut session = ModelSession::from_memory(MODEL, options).map_err(|e| e.to_string())?;

    let input: Vec<f32> = (0..112 * 112).map(|i| i as f32).collect();
    let output = session
        .run(&[1, 1, 112, 112], &input)
        .map_err(|e| e.to_string())?;

    if output == input[..14] {
        Ok(())
    } else {
        Err(format!("wrong output: {output:?}"))
    }
}

/// Runs the self-test if the environment asks for it. Returns whether it did.
pub fn run_if_requested() -> bool {
    let Some(report_path) = std::env::var_os("LUNATRACK_RUNTIME_SELFTEST") else {
        return false;
    };

    let mut report = String::new();
    for provider in [Provider::Cpu, Provider::DirectMl] {
        let result = check(provider);
        let _ = writeln!(report, "{provider}: {result:?}");
    }

    if let Err(error) = std::fs::write(&report_path, report) {
        eprintln!("cannot write the report: {error}");
    }

    std::thread::sleep(LINGER);

    true
}
