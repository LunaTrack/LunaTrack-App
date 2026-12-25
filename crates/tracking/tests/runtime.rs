//! Opening and running sessions, with our own fixture graphs only.

use std::path::PathBuf;

use tracking::runtime::{self, ModelSession, Provider, RuntimeError, SessionOptions};

const CPU: SessionOptions = SessionOptions {
    provider: Provider::Cpu,
    cpu_threads: 1,
};

fn fixture(name: &str) -> Vec<u8> {
    // Cargo runs tests from its own folders, so the DLLs aren't beside them.
    if let Some(dir) = option_env!("TRACKING_RUNTIME_DIR") {
        runtime::set_library_dir(dir);
    }

    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(format!("{name}.onnx"));

    std::fs::read(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()))
}

/// A ramp, so each pixel of the input has its own value.
fn ramp(len: usize) -> Vec<f32> {
    (0..len).map(|i| i as f32).collect()
}

// Each fixture's outputs are its first input pixels, so this proves the tensor
// reaches the model in row-major order and the outputs come back in order.
#[test]
fn cpu_runs_every_model_shape() {
    for (name, shape, outputs) in [
        ("face", [1, 1, 224, 224], 45),
        ("face_240", [1, 1, 240, 240], 45),
        ("leap", [1, 1, 112, 112], 14),
        ("next", [1, 6, 64, 64], 12),
    ] {
        let mut session = ModelSession::from_memory(&fixture(name), CPU).unwrap();

        let values = session
            .run(&shape, &ramp(shape.iter().product::<usize>()))
            .unwrap();

        assert_eq!(values, ramp(outputs), "{name}");
    }
}

// The import check reads the declared shape, so it has to come back as written.
#[test]
fn input_reports_the_declared_shape() {
    let session = ModelSession::from_memory(&fixture("next"), CPU).unwrap();

    assert_eq!(session.input().unwrap().shape, [1, 6, 64, 64]);
}

// NEXT carries its output names and range curves in the file's metadata.
#[test]
fn metadata_is_readable() {
    let session = ModelSession::from_memory(&fixture("next"), CPU).unwrap();

    assert_eq!(
        session.metadata("preprocess").unwrap().as_deref(),
        Some("rgb-raw-0-255")
    );
    assert_eq!(session.metadata("no_such_key").unwrap(), None);
}

// Custom operators would mean running code from outside ONNX Runtime.
#[test]
fn custom_operators_are_refused() {
    assert!(ModelSession::from_memory(&fixture("custom_operator"), CPU).is_err());
}

// A wrong buffer must come back as an error, since a panic aborts the app.
#[test]
fn wrong_input_size_is_an_error() {
    let mut session = ModelSession::from_memory(&fixture("leap"), CPU).unwrap();

    let result = session.run(&[1, 1, 112, 112], &[0.0; 3]);

    assert!(matches!(
        result,
        Err(RuntimeError::InputSize { got: 3, .. })
    ));
}

// DirectML gives the same answer as the CPU. A PC without a DirectX 12 GPU can't
// open the session at all, and that isn't what this test checks.
#[cfg(windows)]
#[test]
fn directml_matches_cpu_when_available() {
    let options = SessionOptions {
        provider: Provider::DirectMl,
        cpu_threads: 1,
    };

    let mut session = match ModelSession::from_memory(&fixture("leap"), options) {
        Ok(session) => session,
        Err(error) => {
            eprintln!("skipped, no DirectML here: {error}");
            return;
        }
    };

    let values = session.run(&[1, 1, 112, 112], &ramp(112 * 112)).unwrap();

    assert_eq!(values, ramp(14));
}
