// The vectors file is copied from the HDL repo's `testdata/`: refresh it when the firmware changes.

//! The frame-rate planner against the firmware's own test vectors.

use serde::Deserialize;
use sim::timing::{ReadoutMode, TimingCamera, TimingInputs, fps_max_x100, plan_timing};

/// The vectors file: two clocks and the cases.
#[derive(Deserialize)]
struct Vectors {
    pclk_standard_hz: u32,
    pclk_turbo_hz: u32,
    cases: Vec<Case>,
}

/// One case: inputs, then the expected outputs. The window position and the
/// other fields the simulator has no use for are ignored.
#[derive(Deserialize)]
struct Case {
    turbo: u32,
    roi_scale: i32,
    fps_target: i32,
    fps_unlock: i32,
    hblank: i32,
    vblank: i32,
    hb_margin: u32,
    mode: u32,
    short_pulses: u32,
    hb: u32,
    vb: u32,
    row_pclks_x2: u32,
    frame_rows: u32,
    fps_x100: u32,
    fps_max_x100: u32,
}

#[test]
fn every_vector_case_matches() {
    // Property: every output field of every firmware vector is reproduced.
    let vectors: Vectors =
        serde_json::from_str(include_str!("data/camera_timing_vectors.json")).unwrap();
    assert!(!vectors.cases.is_empty());

    for (index, case) in vectors.cases.iter().enumerate() {
        let camera = TimingCamera {
            roi_scale: case.roi_scale,
            fps_target: case.fps_target,
            fps_unlock: case.fps_unlock,
            hblank: case.hblank,
            vblank: case.vblank,
        };
        let turbo = case.turbo != 0;
        let inputs = TimingInputs {
            turbo,
            pclk_hz: if turbo {
                vectors.pclk_turbo_hz
            } else {
                vectors.pclk_standard_hz
            },
            pclk_standard_hz: vectors.pclk_standard_hz,
            hb_margin: case.hb_margin,
        };

        let plan = plan_timing(&camera, &inputs);
        let label = format!("case {index}");

        let mode = match plan.mode {
            ReadoutMode::Full => 0,
            ReadoutMode::Window => 1,
            ReadoutMode::WindowSkip => 2,
        };
        assert_eq!(mode, case.mode, "{label} mode");
        assert_eq!(
            u32::from(plan.short_pulses),
            case.short_pulses,
            "{label} short_pulses"
        );
        assert_eq!(plan.hb, case.hb, "{label} hb");
        assert_eq!(plan.vb, case.vb, "{label} vb");
        assert_eq!(plan.row_pclks_x2, case.row_pclks_x2, "{label} row_pclks_x2");
        assert_eq!(plan.frame_rows, case.frame_rows, "{label} frame_rows");
        assert_eq!(plan.fps_x100, case.fps_x100, "{label} fps_x100");
        assert_eq!(
            fps_max_x100(&camera, vectors.pclk_turbo_hz, case.hb_margin),
            case.fps_max_x100,
            "{label} fps_max_x100"
        );
    }
}
