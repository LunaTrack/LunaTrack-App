//! Gaze calibrations guided in the headset.
//!
//! Each one starts a calibration job and a show on the VR thread at the same
//! moment of the calibration service's clock, so the job's capture windows and
//! the ring that closes in the headset line up.
//!
//! - **Recenter** (the Recenter button while SteamVR is connected): a dot straight
//!   ahead over the scene, whose large ring closes onto it in about a second; the
//!   center is taken as it closes.
//! - **Auto** (the gaze's Auto calibrate): one sequence on the backdrop, applied
//!   at its end: a recenter, a look-around following a dot that spirals out to the
//!   gaze full scale and back, the 13 dots, and a last recenter under the new fit.

use std::time::Duration;

use calib::jobs::RECENTER_SAMPLE_WINDOW_SEC;
use calib::{DotWindow, Job, JobKind};
use serde::Deserialize;
use vr::sequence::{Look, Sequence, Sweep, Timing};
use vr::{Angles, DISTANCE_M, geometry};

use crate::calibration::CalibrationService;
use crate::steamvr::{GRID, Show, VrService};

/// The gaze item every VR calibration works on.
const GAZE: &str = "gaze";

/// A recenter from the Recenter button: quick, since the user is already looking.
const BUTTON_RECENTER_SEC: f64 = 1.0;

/// A recenter inside the automatic sequence.
const SEQUENCE_RECENTER_SEC: f64 = 2.0;

/// The ring a recenter starts with: large, so it reads as closing in on the dot.
const RECENTER_RING_DEG: f32 = 40.0;

/// How long after the click the automatic sequence begins.
const AUTO_LEAD_IN_SEC: f64 = 0.5;

/// Which VR calibration to run.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum VrCalibration {
    Recenter,
    Auto,
}

/// Starts `kind`: its job on the gaze item and its show in the headset.
pub async fn start(
    calibration: &CalibrationService,
    vr: &VrService,
    kind: VrCalibration,
) -> Result<(), String> {
    let status = vr.status();
    if !status.connected {
        return Err("connect SteamVR first".to_owned());
    }

    let settings = calibration.calibration();
    let full_scale = settings.eye.gaze_full_scale_deg;
    let now = calibration.now();

    let (show, t0, backdrop) = match kind {
        VrCalibration::Recenter => {
            calibration.start_job_with(GAZE, JobKind::Recenter, |item, base, _| {
                Job::start_recenter(item, base, BUTTON_RECENTER_SEC, now).map(Job::in_vr)
            })?;

            let show = recenter_show(Angles::default(), BUTTON_RECENTER_SEC);

            (show, now, false)
        }
        VrCalibration::Auto => {
            let eyes = status
                .eyes
                .ok_or("SteamVR hasn't reported the eye positions")?;
            let look_around_sec = f64::from(settings.global.auto_calibrate_sec);
            let grid = Show::grid();

            // Each step starts where the one before ends.
            let t0 = now + AUTO_LEAD_IN_SEC;
            let t1 = t0 + SEQUENCE_RECENTER_SEC;
            let t2 = t1 + look_around_sec;
            let t3 = t2 + f64::from(grid.duration_s());
            let windows = dot_windows(&grid, eyes, full_scale, t2);

            calibration.start_job_with(GAZE, JobKind::GazeAuto, |item, base, calibration| {
                let steps = vec![
                    Job::start_recenter(item, base, SEQUENCE_RECENTER_SEC, t0)?,
                    Job::start(JobKind::LookAround, item, base, &calibration.global, t1)?,
                    Job::start_dots(item, base, windows, full_scale, t2)?,
                    Job::start_recenter(item, base, SEQUENCE_RECENTER_SEC, t3)?,
                ];

                Job::start_sequence(JobKind::GazeAuto, steps).map(Job::in_vr)
            })?;

            // Reaching the full scale on both axes makes the look-around's ±1 the
            // same angle the dots use.
            let sweep = Sweep::new(Angles::new(full_scale, full_scale), look_around_sec as f32);
            let last = *grid.points().last().unwrap_or(&Angles::default());
            let offset = |t: f64| (t - t0) as f32;
            let show = Show::Chain(vec![
                (0.0, recenter_show(Angles::default(), SEQUENCE_RECENTER_SEC)),
                (offset(t1), Show::Sweep(sweep)),
                (offset(t2), Show::Dots(grid)),
                (offset(t3), recenter_show(last, SEQUENCE_RECENTER_SEC)),
            ]);

            (show, t0, true)
        }
    };

    let start = calibration.epoch() + Duration::from_secs_f64(t0.max(0.0));

    if let Err(error) = vr.play(show, start, backdrop).await {
        calibration.cancel_job();

        return Err(error);
    }

    Ok(())
}

/// A recenter's show: the dot glides from `from` to straight ahead while a large
/// ring closes onto it, and holds there for the averaged window at the end.
fn recenter_show(from: Angles, seconds: f64) -> Show {
    let window = RECENTER_SAMPLE_WINDOW_SEC as f32;
    let timing = Timing {
        move_s: 0.0,
        close_s: (seconds as f32 - window).max(0.0),
        capture_s: window,
        ..Timing::default()
    };
    let look = Look {
        ring_start_deg: RECENTER_RING_DEG,
        ..Look::default()
    };

    Show::Dots(Sequence::new(vec![Angles::default()], from, timing, look))
}

/// The capture window of each dot of `grid` started at service time `t0`, with
/// where each eye has to look, in output units.
///
/// An eye sits a few centimeters off the head's middle, so at 2 m it sees a dot
/// a little to the side of where the head does; each eye gets its own angles.
fn dot_windows(grid: &Sequence, eyes: [[f32; 3]; 2], full_scale: f32, t0: f64) -> Vec<DotWindow> {
    let timing = grid.timing;
    let step = f64::from(timing.step_s());
    let settle = f64::from(timing.move_s + timing.close_s);

    debug_assert_eq!(grid.points().len(), GRID.len());

    grid.points()
        .iter()
        .enumerate()
        .map(|(i, &at)| {
            let start = t0 + i as f64 * step;
            let point = geometry::point(at, DISTANCE_M);
            let targets = eyes.map(|eye| {
                let angles = geometry::angles_from(eye, point);

                [angles.yaw_deg / full_scale, angles.pitch_deg / full_scale]
            });

            DotWindow {
                from: start + settle,
                to: start + step,
                targets,
            }
        })
        .collect()
}
