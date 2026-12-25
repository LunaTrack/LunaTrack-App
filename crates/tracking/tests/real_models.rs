//! Real model files, run on a noise frame. Each test is skipped unless
//! `LUNATRACK_MODEL_DIR` names the folders that hold the files.

use std::env;
use std::ops::RangeInclusive;
use std::path::{Path, PathBuf};

use tracking::adapter::{CameraValues, Input, ModelKind, create, provided};
use tracking::frames::{FRAME_PIXELS, Pixels};
use tracking::runtime::{self, ModelSession, Provider, RuntimeError, SessionOptions};

const CPU: SessionOptions = SessionOptions {
    provider: Provider::Cpu,
    cpu_threads: 1,
};

/// Points the runtime at its DLLs, as the other test files do.
fn init() {
    if let Some(dir) = option_env!("TRACKING_RUNTIME_DIR") {
        runtime::set_library_dir(dir);
    }
}

/// The folders named by `LUNATRACK_MODEL_DIR`, or `None` when it's unset.
fn model_dirs() -> Option<Vec<PathBuf>> {
    let list = env::var_os("LUNATRACK_MODEL_DIR")?;

    Some(env::split_paths(&list).collect())
}

/// The file called `name` in one of the folders, if any.
fn find(dirs: &[PathBuf], name: &str) -> Option<PathBuf> {
    dirs.iter()
        .map(|dir| dir.join(name))
        .find(|path| path.is_file())
}

/// Every `<prefix>*.onnx` directly in the folders, sorted.
fn find_all(dirs: &[PathBuf], prefix: &str) -> Vec<PathBuf> {
    let mut found = Vec::new();

    for dir in dirs {
        let Ok(entries) = std::fs::read_dir(dir) else {
            continue;
        };

        for entry in entries.flatten() {
            let name = entry.file_name();
            let name = name.to_string_lossy();

            if name.starts_with(prefix) && name.ends_with(".onnx") {
                found.push(entry.path());
            }
        }
    }

    found.sort();
    found
}

/// A deterministic mid-gray noise frame.
fn noise(seed: usize) -> Box<Pixels> {
    let pixels: Vec<u8> = (0..FRAME_PIXELS)
        .map(|i| ((i * 37 + seed * 101) % 200 + 20) as u8)
        .collect();

    pixels.into_boxed_slice().try_into().unwrap()
}

/// Opens a model file and runs it once: the face camera for the face model, both
/// eyes for the eye models.
fn run_model(kind: ModelKind, path: &Path) -> Result<Vec<CameraValues>, RuntimeError> {
    let bytes = std::fs::read(path).unwrap_or_else(|error| panic!("{}: {error}", path.display()));
    let mut session = ModelSession::from_memory(&bytes, CPU)?;
    let mut adapter = create(kind, &session)?;

    let left = noise(0);
    let right = noise(1);
    let input = match kind {
        ModelKind::BabbleFace => Input {
            frames: [None, None, Some(&*left)],
            updated: [false, false, true],
        },
        _ => Input {
            frames: [Some(&*left), Some(&*right), None],
            updated: [true, true, false],
        },
    };

    let mut out = Vec::new();
    adapter.run(&mut session, &input, &mut out)?;

    Ok(out)
}

/// Checks each reported frame has the values its model type provides for that
/// camera, and that each value is finite and in range. Prints every value.
fn check_values(kind: ModelKind, out: &[CameraValues]) -> (f32, f32) {
    let expected = provided(kind);
    let mut min = f32::INFINITY;
    let mut max = f32::NEG_INFINITY;

    for CameraValues { role, frame, .. } in out {
        // A value the model returns as NaN is left out, so the count would fall short.
        let count = expected.iter().filter(|(_, found)| found == role).count();
        assert_eq!(frame.len(), count, "{role:?}: value count");

        for (key, value) in frame.iter() {
            assert!(value.is_finite(), "{role:?} {key:?} is {value}");

            // NEXT's eyelid, brow and squeeze have no curves in some files, so their
            // raw values can be larger than 1. The brow is then doubled around its
            // rest (`2v - 1`), which doubles its bounds too.
            let next = kind == ModelKind::EtvrNext;
            let range: RangeInclusive<f32> = match key.item.as_str() {
                "brow" if next => -5.0..=511.0,
                "eyelid" | "squeeze" if next => -2.0..=256.0,
                _ => -2.0..=2.0,
            };

            assert!(
                range.contains(&value),
                "{role:?} {key:?} is {value}, outside {range:?}"
            );
            println!(
                "{role:?} {}/{}/{} = {value:.4}",
                key.item, key.side, key.axis
            );

            min = min.min(value);
            max = max.max(value);
        }
    }

    (min, max)
}

// Every face model, of either input size, runs on a noise frame and every value it
// reports is finite and in range.
#[test]
fn babble_face_models_run() {
    init();

    let Some(dirs) = model_dirs() else {
        eprintln!("skipped: LUNATRACK_MODEL_DIR is not set");
        return;
    };

    let files = find_all(&dirs, "faceModel");
    assert!(
        !files.is_empty(),
        "no faceModel*.onnx is in LUNATRACK_MODEL_DIR"
    );

    for path in &files {
        println!("{}", path.display());

        let out = run_model(ModelKind::BabbleFace, path)
            .unwrap_or_else(|error| panic!("{} refused: {error}", path.display()));
        let (min, max) = check_values(ModelKind::BabbleFace, &out);

        println!("{}: min {min:.4}, max {max:.4}", path.display());
    }
}

// The LEAP model runs on both eyes and every value it reports is finite and in range.
#[test]
fn pfld_leap_model_runs() {
    init();

    let Some(dirs) = model_dirs() else {
        eprintln!("skipped: LUNATRACK_MODEL_DIR is not set");
        return;
    };

    let path = find(&dirs, "pfld-sim.onnx")
        .unwrap_or_else(|| panic!("pfld-sim.onnx is not in LUNATRACK_MODEL_DIR"));
    println!("pfld-sim.onnx: {}", path.display());

    let out = run_model(ModelKind::EtvrLeap, &path)
        .unwrap_or_else(|error| panic!("pfld-sim.onnx refused: {error}"));
    let (min, max) = check_values(ModelKind::EtvrLeap, &out);

    println!("pfld-sim.onnx: min {min:.4}, max {max:.4}");
}

/// Whether a file is a Git LFS pointer rather than the model itself.
fn is_lfs_pointer(path: &Path) -> bool {
    let Ok(bytes) = std::fs::read(path) else {
        return false;
    };

    bytes.len() < 1024 && bytes.starts_with(b"version https://git-lfs")
}

// Every NEXT model that loads runs on both eyes with finite, in-range values. Files
// refused for needing several frames per eye are listed and skipped, and so are
// Git LFS pointers. Any other refusal fails the test once every file has run.
#[test]
fn next_models_run() {
    init();

    let Some(dirs) = model_dirs() else {
        eprintln!("skipped: LUNATRACK_MODEL_DIR is not set");
        return;
    };

    let files = find_all(&dirs, "NEXT");
    assert!(!files.is_empty(), "no NEXT*.onnx is in LUNATRACK_MODEL_DIR");

    let mut loaded = 0;
    let mut failures = Vec::new();

    for path in &files {
        if is_lfs_pointer(path) {
            println!(
                "skipped {}: a Git LFS pointer, not the model",
                path.display()
            );
            continue;
        }

        match run_model(ModelKind::EtvrNext, path) {
            Ok(out) => {
                loaded += 1;
                println!("{}", path.display());

                let (min, max) = check_values(ModelKind::EtvrNext, &out);
                println!("{}: min {min:.4}, max {max:.4}", path.display());
            }
            Err(RuntimeError::Unsupported(message)) if message.contains("frames per eye") => {
                println!("refused {}: {message}", path.display());
            }
            Err(error) => failures.push(format!("{}: {error}", path.display())),
        }
    }

    assert!(
        failures.is_empty(),
        "NEXT files refused:\n{}",
        failures.join("\n")
    );
    assert!(
        loaded > 0,
        "no NEXT model loaded out of {} files",
        files.len()
    );
}
