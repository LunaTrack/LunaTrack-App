//! Each adapter run directly on the fixture graphs, without the worker threads.

use std::path::PathBuf;

use calib::{
    AxisKey, Calibration, Engine, FilterMode, FilterSettings, FilterTuning, Layout, RawFrame,
};
use tracking::adapter::{CameraValues, Input, ModelKind, create, provided};
use tracking::axes::{AXES, AxisSource, FaceValue};
use tracking::frames::{CameraRole, FRAME_PIXELS, Pixels};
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

/// A frame where every pixel has the same value.
fn uniform(value: u8) -> Box<Pixels> {
    vec![value; FRAME_PIXELS]
        .into_boxed_slice()
        .try_into()
        .unwrap()
}

/// A frame where pixel `i` is `i * 5`, wrapping past 255.
fn ramp() -> Box<Pixels> {
    let pixels: Vec<u8> = (0..FRAME_PIXELS).map(|i| (i * 5) as u8).collect();

    pixels.into_boxed_slice().try_into().unwrap()
}

/// A LEAP frame whose resized row 0 holds `outputs`, so output `i` is `outputs[i]`.
/// The resize averages each 2 x 2 block, so setting a whole block sets one pixel.
fn leap_frame(outputs: [u8; 14]) -> Box<Pixels> {
    let mut pixels = uniform(0);

    for (x, value) in outputs.into_iter().enumerate() {
        for (row, col) in [(0, 0), (0, 1), (1, 0), (1, 1)] {
            pixels[row * 224 + 2 * x + col] = value;
        }
    }

    pixels
}

/// An input with only the face camera, new.
fn face_input(frame: &Pixels) -> Input<'_> {
    Input {
        frames: [None, None, Some(frame)],
        updated: [false, false, true],
    }
}

/// An input with the two eyes, each with its own frame and updated flag.
fn eye_input<'a>(
    left: Option<&'a Pixels>,
    right: Option<&'a Pixels>,
    updated: [bool; 2],
) -> Input<'a> {
    Input {
        frames: [left, right, None],
        updated: [updated[0], updated[1], false],
    }
}

/// Opens a fixture, runs its adapter once and returns what it reported.
fn run(kind: ModelKind, name: &str, input: &Input<'_>) -> Vec<CameraValues> {
    let mut session = ModelSession::from_memory(&fixture(name), CPU).unwrap();
    let mut adapter = create(kind, &session).unwrap();
    let mut out = Vec::new();

    adapter.run(&mut session, input, &mut out).unwrap();

    out
}

/// One camera's frame from a run.
fn frame_of(values: &[CameraValues], role: CameraRole) -> Option<&RawFrame> {
    values
        .iter()
        .find(|found| found.role == role)
        .map(|found| &found.frame)
}

/// One value of a run, if it was reported.
fn value(
    values: &[CameraValues],
    role: CameraRole,
    item: &str,
    side: &str,
    axis: &str,
) -> Option<f32> {
    frame_of(values, role)?.get(&AxisKey::new(item, side, axis))
}

/// Asserts a value was reported and is within `tolerance` of `expected`.
fn assert_close(actual: Option<f32>, expected: f32, tolerance: f32, what: &str) {
    let actual = actual.unwrap_or_else(|| panic!("{what} was not reported"));

    assert!(
        (actual - expected).abs() <= tolerance,
        "{what}: got {actual}, expected {expected}"
    );
}

// Each face row reads its own output, or the difference of two outputs, so the
// registry and the adapter agree on every row.
#[test]
fn every_face_row_maps_to_its_output() {
    let frame = ramp();
    let values = run(ModelKind::BabbleFace, "face", &face_input(&frame));
    let face = frame_of(&values, CameraRole::Face).expect("face values");

    let mut face_rows = 0;
    for def in AXES {
        let AxisSource::Face(source) = def.source else {
            continue;
        };

        // Pixel i is i * 5, and output i is that pixel divided by 255.
        let expected = match source {
            FaceValue::Output(index) => (index * 5) as f32 / 255.0,
            FaceValue::Difference { positive, negative } => {
                (positive as f32 - negative as f32) * 5.0 / 255.0
            }
        };

        let key = AxisKey::new(def.item, def.side, def.axis);
        let actual = face
            .get(&key)
            .unwrap_or_else(|| panic!("{key:?} was not reported"));

        assert!(
            (actual - expected).abs() < 1e-4,
            "{key:?}: {actual} vs {expected}"
        );
        face_rows += 1;
    }

    // Nothing beyond the face rows is reported.
    assert_eq!(face.len(), face_rows);
}

// The newer face model reads 240 x 240, so the frame is enlarged to that before it runs.
#[test]
fn face_240_model_gets_an_enlarged_frame() {
    let frame = ramp();
    let values = run(ModelKind::BabbleFace, "face_240", &face_input(&frame));
    let face = frame_of(&values, CameraRole::Face).expect("face values");

    // The ramp rises by 5 a pixel, so an enlarged pixel is 5 times its place in the frame.
    let output = |index: usize| {
        let position = ((index as f32 + 0.5) * 224.0 / 240.0 - 0.5).max(0.0);

        position * 5.0 / 255.0
    };

    let mut face_rows = 0;
    for def in AXES {
        let AxisSource::Face(source) = def.source else {
            continue;
        };

        let expected = match source {
            FaceValue::Output(index) => output(index),
            FaceValue::Difference { positive, negative } => output(positive) - output(negative),
        };

        assert_close(
            face.get(&AxisKey::new(def.item, def.side, def.axis)),
            expected,
            1e-4,
            def.item,
        );
        face_rows += 1;
    }

    assert_eq!(face.len(), face_rows);
}

// Another input size means another model, even with the right number of outputs.
#[test]
fn face_model_of_another_size_is_refused() {
    let session = ModelSession::from_memory(&fixture("face_wrong_side"), CPU).unwrap();

    let Err(RuntimeError::Unsupported(message)) = create(ModelKind::BabbleFace, &session) else {
        panic!("a 256 x 256 face model was accepted");
    };

    assert!(message.contains("256 x 256"), "{message}");
}

// A face camera with no new frame gives no values, so the engine keeps the old ones.
#[test]
fn face_without_new_frame_reports_nothing() {
    let frame = uniform(255);
    let input = Input {
        frames: [None, None, Some(&*frame)],
        updated: [false; 3],
    };

    assert!(run(ModelKind::BabbleFace, "face", &input).is_empty());
}

// A NaN output is left out, and a difference that uses it is left out too. Other
// values stay, so one bad output doesn't stop the rest.
#[test]
fn face_nan_outputs_are_left_out() {
    // Output i is pixel_i / pixel_i: NaN for a zero pixel, 1 otherwise.
    let mut frame = uniform(255);
    frame[0] = 0;

    let values = run(ModelKind::BabbleFace, "face_nan", &face_input(&frame));
    let face = frame_of(&values, CameraRole::Face).expect("face values");

    for def in AXES {
        let AxisSource::Face(source) = def.source else {
            continue;
        };

        let key = AxisKey::new(def.item, def.side, def.axis);

        match source {
            // Output 0 is NaN, and no difference in the registry uses it.
            FaceValue::Output(0) => assert!(face.get(&key).is_none(), "{key:?} should be absent"),
            FaceValue::Output(_) => {
                assert_close(face.get(&key), 1.0, 1e-6, &format!("{key:?}"));
            }
            // A difference of two 1s is 0.
            FaceValue::Difference { .. } => {
                assert_close(face.get(&key), 0.0, 1e-6, &format!("{key:?}"));
            }
        }
    }
}

/// LEAP outputs of an open eye: corners at (0.2, 0.4) and (0.8, 0.4), the lids 0.4
/// apart, and the pupil at `pupil` (as 0..255 steps, 51 being 0.2).
fn leap_eye(pupil: [u8; 2]) -> Box<Pixels> {
    leap_frame([
        51, 102, // point 0, a corner: (0.2, 0.4)
        102, 51, // point 1, upper lid: (0.4, 0.2)
        153, 51, // point 2, upper lid: (0.6, 0.2)
        204, 102, // point 3, a corner: (0.8, 0.4)
        153, 153, // point 4, lower lid: (0.6, 0.6)
        102, 153, // point 5, lower lid: (0.4, 0.6)
        pupil[0], pupil[1], // point 6, the pupil
    ])
}

// LEAP turns its seven points into gaze and lid. Points are (x, y) pairs in the
// outputs, and the values are chosen so the expected results are exact.
#[test]
fn leap_points_become_gaze_and_lid() {
    let frame = leap_eye([102, 102]);

    let values = run(
        ModelKind::EtvrLeap,
        "leap",
        &eye_input(Some(&*frame), None, [true, false]),
    );

    // Gaze is 1 - 2 * pupil, so the pupil at (0.4, 0.4) reads as (0.2, 0.2). The lid
    // is the eye aspect ratio: openings of 0.4 over a width of 0.6.
    let tolerance = 1e-3;
    assert_close(
        value(&values, CameraRole::LeftEye, "gaze", "left", "x"),
        0.2,
        tolerance,
        "gaze x",
    );
    assert_close(
        value(&values, CameraRole::LeftEye, "gaze", "left", "y"),
        0.2,
        tolerance,
        "gaze y",
    );
    assert_close(
        value(&values, CameraRole::LeftEye, "eyelid", "left", "openness"),
        0.4 / 0.6,
        tolerance,
        "lid",
    );
    assert!(!values[0].gaze_refused);

    // The points themselves go to the previews as they came.
    let landmarks = values[0].landmarks.expect("LEAP gives its points");
    let expected = [
        [0.2, 0.4],
        [0.4, 0.2],
        [0.6, 0.2],
        [0.8, 0.4],
        [0.6, 0.6],
        [0.4, 0.6],
        [0.4, 0.4],
    ];
    for (index, (found, wanted)) in landmarks.iter().zip(expected).enumerate() {
        assert_close(
            Some(found[0]),
            wanted[0],
            tolerance,
            &format!("point {index} x"),
        );
        assert_close(
            Some(found[1]),
            wanted[1],
            tolerance,
            &format!("point {index} y"),
        );
    }
}

// A pupil outside the eye's outline is not a gaze: the frame keeps its lid and its
// points, and says the gate dropped the gaze.
#[test]
fn leap_gate_drops_a_pupil_off_the_eye() {
    let frame = leap_eye([255, 255]);

    let values = run(
        ModelKind::EtvrLeap,
        "leap",
        &eye_input(Some(&*frame), None, [true, false]),
    );

    assert!(values[0].gaze_refused);
    assert_eq!(
        value(&values, CameraRole::LeftEye, "gaze", "left", "x"),
        None
    );
    assert_close(
        value(&values, CameraRole::LeftEye, "eyelid", "left", "openness"),
        0.4 / 0.6,
        1e-3,
        "lid",
    );
    assert!(values[0].landmarks.is_some());
}

// Each updated eye gets its own run and its own values, and a stale eye is skipped.
#[test]
fn leap_runs_once_per_updated_eye() {
    let left = leap_eye([102, 102]);
    let right = leap_eye([153, 102]);

    let both = run(
        ModelKind::EtvrLeap,
        "leap",
        &eye_input(Some(&*left), Some(&*right), [true, true]),
    );
    let roles: Vec<CameraRole> = both.iter().map(|found| found.role).collect();
    assert_eq!(roles, [CameraRole::LeftEye, CameraRole::RightEye]);
    assert_close(
        value(&both, CameraRole::RightEye, "gaze", "right", "x"),
        -0.2,
        1e-3,
        "right gaze x",
    );

    let only_left = run(
        ModelKind::EtvrLeap,
        "leap",
        &eye_input(Some(&*left), Some(&*right), [true, false]),
    );
    assert_eq!(only_left.len(), 1);
    assert_eq!(only_left[0].role, CameraRole::LeftEye);
}

// Each model type provides the right axes, so a slot reports only what its model
// can actually produce.
#[test]
fn provided_axes_match_each_model() {
    let leap = provided(ModelKind::EtvrLeap);
    assert_eq!(leap.len(), 6);

    // LEAP has no brow or squeeze, only gaze and lid.
    for (key, role) in &leap {
        assert!(key.item == "gaze" || key.item == "eyelid", "{key:?}");

        let expected = if key.side == "left" {
            CameraRole::LeftEye
        } else {
            CameraRole::RightEye
        };
        assert_eq!(*role, expected, "{key:?}");
    }

    assert_eq!(provided(ModelKind::EtvrNext).len(), 10);

    let face_rows = AXES
        .iter()
        .filter(|def| matches!(def.source, AxisSource::Face(_)))
        .count();
    let face = provided(ModelKind::BabbleFace);
    assert_eq!(face.len(), face_rows);
    assert!(face.iter().all(|(_, role)| *role == CameraRole::Face));
}

// NEXT reads its planes in the documented order, and applies each output's curve.
#[test]
fn next_reads_channels_and_curves_in_order() {
    let left = uniform(150);
    let right = uniform(50);

    let values = run(
        ModelKind::EtvrNext,
        "next_stereo",
        &eye_input(Some(&*left), Some(&*right), [true, true]),
    );

    let tolerance = 0.02;

    // Brow curve [100, 200] maps 150 to 0.5, the rest, which the signed brow puts at 0.
    // Squeeze maps 50 to 50/255.
    assert_close(
        value(&values, CameraRole::LeftEye, "brow", "left", "level"),
        0.0,
        tolerance,
        "left brow",
    );
    assert_close(
        value(&values, CameraRole::LeftEye, "squeeze", "left", "amount"),
        50.0 / 255.0,
        tolerance,
        "left squeeze",
    );
    // The lid is scaled down by its eye's squeeze, so a squint reads as more closed.
    let squeeze_left =
        value(&values, CameraRole::LeftEye, "squeeze", "left", "amount").expect("left squeeze");
    assert_close(
        value(&values, CameraRole::LeftEye, "eyelid", "left", "openness"),
        150.0 * (1.0 - squeeze_left),
        tolerance,
        "left lid",
    );
    assert_close(
        value(&values, CameraRole::LeftEye, "gaze", "left", "x"),
        150.0,
        tolerance,
        "left gaze x",
    );

    // Below the brow curve's first point, so fully lowered: -1 on the signed brow.
    assert_close(
        value(&values, CameraRole::RightEye, "brow", "right", "level"),
        -1.0,
        tolerance,
        "right brow",
    );
    assert_close(
        value(&values, CameraRole::RightEye, "squeeze", "right", "amount"),
        50.0 / 255.0,
        tolerance,
        "right squeeze",
    );
    let squeeze_right =
        value(&values, CameraRole::RightEye, "squeeze", "right", "amount").expect("right squeeze");
    assert_close(
        value(&values, CameraRole::RightEye, "eyelid", "right", "openness"),
        50.0 * (1.0 - squeeze_right),
        tolerance,
        "right lid",
    );
    assert_close(
        value(&values, CameraRole::RightEye, "gaze", "right", "x"),
        50.0,
        tolerance,
        "right gaze x",
    );
}

// Only an eye with a new frame is reported. The other eye's frame still feeds the run.
#[test]
fn next_reports_only_updated_eyes() {
    let left = uniform(150);
    let right = uniform(50);

    let values = run(
        ModelKind::EtvrNext,
        "next_stereo",
        &eye_input(Some(&*left), Some(&*right), [true, false]),
    );

    assert_eq!(values.len(), 1);
    assert_eq!(values[0].role, CameraRole::LeftEye);
    assert!(values[0].landmarks.is_none(), "NEXT places no points");

    // Squeeze of the left eye reads plane 3, which is the right frame's, as the fixture defines.
    assert_close(
        value(&values, CameraRole::LeftEye, "squeeze", "left", "amount"),
        50.0 / 255.0,
        0.02,
        "left squeeze from the right frame",
    );
}

// A missing eye counts as black, so its values come out as black.
#[test]
fn next_missing_eye_is_black() {
    let left = uniform(150);

    let values = run(
        ModelKind::EtvrNext,
        "next_stereo",
        &eye_input(Some(&*left), None, [true, false]),
    );

    assert_eq!(values.len(), 1);
    assert_eq!(values[0].role, CameraRole::LeftEye);
    assert!(values[0].landmarks.is_none(), "NEXT places no points");
    assert_close(
        value(&values, CameraRole::LeftEye, "squeeze", "left", "amount"),
        0.0,
        1e-6,
        "left squeeze with a black right eye",
    );

    // With no squeeze from the black eye, the lid keeps its own value.
    assert_close(
        value(&values, CameraRole::LeftEye, "eyelid", "left", "openness"),
        150.0,
        0.02,
        "left lid with a black right eye",
    );
}

// With no eye updated, NEXT doesn't run and reports nothing.
#[test]
fn next_without_updates_reports_nothing() {
    let left = uniform(150);
    let right = uniform(50);

    let values = run(
        ModelKind::EtvrNext,
        "next_stereo",
        &eye_input(Some(&*left), Some(&*right), [false, false]),
    );

    assert!(values.is_empty());
}

// A model of another type is refused, so it can't run with the wrong adapter.
#[test]
fn wrong_model_files_are_refused() {
    let face = ModelSession::from_memory(&fixture("face"), CPU).unwrap();
    let leap = ModelSession::from_memory(&fixture("leap"), CPU).unwrap();

    assert!(matches!(
        create(ModelKind::EtvrLeap, &face),
        Err(RuntimeError::Unsupported(_))
    ));
    assert!(matches!(
        create(ModelKind::BabbleFace, &leap),
        Err(RuntimeError::Unsupported(_))
    ));
    assert!(matches!(
        create(ModelKind::EtvrNext, &leap),
        Err(RuntimeError::Unsupported(_))
    ));
}

// A file can hide its output size until it runs, so the length is checked on each run
// too. Indexing past a short output would panic, which ends the app.
#[test]
fn short_output_fails_the_run() {
    let mut session = ModelSession::from_memory(&fixture("leap_short_output"), CPU).unwrap();
    let mut adapter = create(ModelKind::EtvrLeap, &session).expect("the shape check passes");

    let pixels: Box<Pixels> = vec![128; FRAME_PIXELS]
        .into_boxed_slice()
        .try_into()
        .unwrap();
    let input = Input {
        frames: [Some(&*pixels), None, None],
        updated: [true, false, false],
    };
    let mut out = Vec::new();

    assert!(adapter.run(&mut session, &input, &mut out).is_err());
    assert!(out.is_empty());
}

// A resting brow lowers nothing and a fully lowered one lowers all the way, from
// NEXT's output through an uncalibrated engine to what OSC sends.
#[test]
fn next_brow_reaches_osc_as_a_lowering_amount() {
    // The brow curve [100, 200] puts the rest at 150 and fully lowered at 100 or below.
    let rest = uniform(150);
    let lowered = uniform(50);

    let values = run(
        ModelKind::EtvrNext,
        "next_stereo",
        &eye_input(Some(&*rest), Some(&*lowered), [true, true]),
    );

    let layout = Layout::embedded();
    let mut calibration = Calibration::default();
    // Unfiltered, so one tick shows the mapped value.
    calibration.global.filter_defaults = FilterSettings {
        mode: FilterMode::None,
        tuning: FilterTuning::Strength { value: 0.5 },
    };
    let calibration = calibration.resolve(&layout);
    let mut engine = Engine::new(&layout);

    for camera in &values {
        engine.ingest(&camera.frame, 0.0, &calibration);
    }
    let outputs = engine.tick(0.0, &calibration);

    let sent = |address: &str| {
        let def = AXES
            .iter()
            .find(|def| def.item == "brow" && def.osc.messages(0.0).any(|(a, _)| a == address))
            .expect("a brow row");
        let key = AxisKey::new(def.item, def.side, def.axis);
        let value = outputs.get(&key).expect("brow output").final_value;

        def.osc
            .messages(value)
            .find(|(a, _)| *a == address)
            .map(|(_, v)| v)
    };

    assert_close(sent("/LeftEyeBrow"), 0.0, 0.02, "resting brow");
    assert_close(sent("/RightEyeBrow"), 1.0, 0.02, "lowered brow");
}
