//! A model must not pull another file of this PC in as its weights.
//!
//! This has its own test binary because it changes the working directory, which
//! is shared by the whole process.

use std::path::PathBuf;

use tracking::model_check::ModelCheckError;
use tracking::runtime::{self, ModelSession, Provider, RuntimeError, SessionOptions};

// With the named file really there, relative to the working directory, which is
// where ONNX Runtime looks when a model comes from memory. Refusing only because
// the file is missing would prove nothing. Each fixture hides the reference in a
// different place.
#[test]
fn refused_even_when_the_file_exists() {
    if let Some(dir) = option_env!("TRACKING_RUNTIME_DIR") {
        runtime::set_library_dir(dir);
    }

    let fixtures = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    let dir = std::env::temp_dir().join(format!("tracking-test-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("fixture_weights.bin"), 7.0_f32.to_le_bytes()).unwrap();
    std::env::set_current_dir(&dir).unwrap();

    let results = ["external_weights", "external_in_subgraph"].map(|name| {
        let model = std::fs::read(fixtures.join(format!("{name}.onnx"))).unwrap();

        ModelSession::from_memory(
            &model,
            SessionOptions {
                provider: Provider::Cpu,
                cpu_threads: 1,
            },
        )
    });

    // Leave the folder first, so a failed assertion doesn't keep it around.
    std::env::set_current_dir(std::env::temp_dir()).unwrap();
    std::fs::remove_dir_all(&dir).unwrap();

    for result in results {
        assert!(matches!(
            result,
            Err(RuntimeError::Refused(ModelCheckError::ExternalData))
        ));
    }
}
