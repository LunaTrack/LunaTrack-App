//! Calibrations guided in the headset: the gaze's, and the eyelids'.
//!
//! Each one starts a calibration job and a show on the VR thread at the same
//! moment of the calibration service's clock, so the job's capture windows and
//! the ring that closes in the headset line up.
//!
//! - **Recenter** (the gaze's Fast recenter button while SteamVR is connected): a dot
//!   straight ahead over the scene, whose large ring closes onto it in a second; the
//!   center is the median of the next second.
//! - **Precise recenter**: on the backdrop, the centre dot and the four half-way
//!   corners of the grid, each held like a calibration dot. The center moves by the
//!   mean miss over them; the fit and the curves stay. About 12 s.
//! - **Auto** (the gaze's Auto calibrate): after a 10 s countdown under what to do,
//!   one sequence on the backdrop, applied at its end: a recenter, a look-around following a dot that spirals out to the
//!   gaze full scale and back, the 17 dots, and a check: five dots at random places,
//!   where the finished calibration's miss is measured. [`show_check`] then shows the
//!   result in the headset. No recenter follows the dots: they have just measured
//!   straight ahead, and a short recenter there only adds noise.
//!
//! A recenter puts each eye's gaze where that eye looks at the dot straight ahead,
//! not at 0: at 2 m an eye a few centimeters off the head's middle turns a little
//! toward it, and the dots are fitted to those angles too.
//! - **Eyelid** (the eyelids' Auto calibrate while SteamVR is connected): the eyelid
//!   job, with its countdown as an intro that lists the steps, then a dot straight
//!   ahead on the backdrop with the step under it. Looking at the dot keeps the gaze
//!   ahead while the open level is taken (looking down at a monitor lowers the lid),
//!   and the backdrop is the same for everyone. The app's beeps still mark the steps.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use calib::jobs::{
    EYELID_CLOSED_SEC, EYELID_OPEN_SEC, EYELID_PREPARE_SEC, EYELID_WIDE_SEC,
    RECENTER_SAMPLE_WINDOW_SEC,
};
use calib::{DotWindow, Job, JobKind, RunContext};
use serde::Deserialize;
use tracking::adapter::ModelKind;
use vr::sequence::{Look, Sequence, Sweep, Timing};
use vr::{Angles, DISTANCE_M, geometry};

use crate::calibration::CalibrationService;
use crate::steamvr::{Caption, Intro, Show, VrService};

/// The gaze item the gaze's VR calibrations work on.
const GAZE: &str = "gaze";

/// The eyelid item the eyelid's VR calibration works on.
const EYELID: &str = "eyelid";

/// What the headset says before the eyelid steps, and under the dot in each.
const EYELID_INTRO_TITLE: &str = "EYELID CALIBRATION";
const EYELID_INTRO: [&str; 4] = [
    "LOOK AT THE DOT WITH RELAXED EYES",
    "FIRST BEEP: CLOSE YOUR EYES",
    "SECOND BEEP: OPEN THEM WIDE",
    "LAST BEEP: DONE",
];
const EYELID_CAPTIONS: [&str; 3] = ["KEEP YOUR EYES OPEN", "CLOSE YOUR EYES", "OPEN THEM WIDE"];

/// A recenter from the Fast recenter button: the ring closes for a second, then the
/// second the recenter takes its median over.
const BUTTON_RECENTER_SEC: f64 = 2.0;

/// The precise recenter's dots, from the middle: the centre and the grid's four
/// half-way corners. Five dots steady the offset more than one, and staying inside
/// the grid keeps them where every fit is sure.
const PRECISE_RECENTER_DOTS: [(f32, f32); 5] = [
    (0.0, 0.0),
    (-12.5, 9.0),
    (12.5, 9.0),
    (12.5, -9.0),
    (-12.5, -9.0),
];

/// A recenter inside the automatic sequence.
const SEQUENCE_RECENTER_SEC: f64 = 2.0;

/// The ring a recenter starts with: large, so it reads as closing in on the dot.
const RECENTER_RING_DEG: f32 = 40.0;

/// How long after the click the automatic sequence begins: the headset counts it
/// down under [`AUTO_INTRO`].
const AUTO_LEAD_IN_SEC: f64 = 10.0;

/// What the headset says before the automatic sequence, in capitals, which is what
/// its pixel font draws.
const AUTO_INTRO_TITLE: &str = "AUTO CALIBRATION";
const AUTO_INTRO: [&str; 3] = [
    "KEEP YOUR HEAD STILL",
    "FOLLOW THE DOT WITH YOUR EYES ONLY",
    "BLINK WHILE THE DOT MOVES",
];

/// The check: how many dots, how far out they may go (degrees of yaw and pitch),
/// and how close two may be.
const CHECK_DOTS: usize = 5;
const CHECK_REACH_DEG: (f32, f32) = (22.0, 16.0);
const CHECK_SPACING_DEG: f32 = 8.0;

/// Which VR calibration to run.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum VrCalibration {
    Recenter,
    PreciseRecenter,
    Auto,
    Eyelid,
}

/// Starts `kind`: its job on the gaze item and its show in the headset. `model` is
/// the eye model in use, which the gaze run record names.
pub async fn start(
    calibration: &CalibrationService,
    vr: &VrService,
    kind: VrCalibration,
    model: Option<ModelKind>,
) -> Result<(), String> {
    let status = vr.status();
    if !status.connected {
        return Err("connect SteamVR first".to_owned());
    }

    let settings = calibration.calibration();
    let full_scale = settings.eye.gaze_full_scale_deg;
    let now = calibration.now();

    let (show, t0, backdrop, intro, captions) = match kind {
        VrCalibration::Eyelid => {
            calibration.start_job_with(EYELID, JobKind::Eyelid, |item, base, calibration| {
                Job::start(JobKind::Eyelid, item, base, &calibration.global, now).map(Job::in_vr)
            })?;

            // The job's countdown is the intro; the dot holds through the three steps.
            let steps = [EYELID_OPEN_SEC, EYELID_CLOSED_SEC, EYELID_WIDE_SEC];
            let show = hold_show(steps.iter().sum());
            let captions = steps
                .iter()
                .scan(0.0, |from, &seconds| {
                    let at = *from;
                    *from += seconds;

                    Some(at as f32)
                })
                .zip(EYELID_CAPTIONS)
                .map(|(from_s, text)| Caption {
                    from_s,
                    text: text.to_owned(),
                })
                .collect();
            let intro = Intro {
                title: EYELID_INTRO_TITLE.to_owned(),
                lines: EYELID_INTRO.map(str::to_owned).to_vec(),
            };

            (show, now + EYELID_PREPARE_SEC, true, Some(intro), captions)
        }
        VrCalibration::Recenter => {
            // Without eye positions the eyes look at 0, as on the desktop, and there
            // is no run record.
            let straight = status.eyes.map(|eyes| straight_ahead(eyes, full_scale));
            let context = RunContext {
                started_unix_ms: Some(unix_ms()),
                model: model.and_then(model_name),
                eye_positions: status.eyes,
            };

            calibration.start_job_with(GAZE, JobKind::Recenter, |item, base, _| {
                let job = Job::start_recenter(item, base, BUTTON_RECENTER_SEC, now)?;
                let job = match straight {
                    Some(targets) => job.with_straight_ahead(targets, full_scale),
                    None => job,
                };

                Ok(job.with_run_context(context).in_vr())
            })?;

            let show = recenter_show(Angles::default(), BUTTON_RECENTER_SEC);

            (show, now, false, None, Vec::new())
        }
        VrCalibration::PreciseRecenter => {
            let eyes = status
                .eyes
                .ok_or("SteamVR hasn't reported the eye positions")?;
            let points = PRECISE_RECENTER_DOTS
                .iter()
                .map(|&(yaw, pitch)| Angles::new(yaw, pitch))
                .collect();

            // The same choreography and backdrop as the calibration's dots, so the eye
            // is read as it was when the fit was made. The first dot's move and ring
            // are the lead-in.
            let dots = Sequence::new(
                points,
                Angles::default(),
                Timing::default(),
                Look::default(),
            );
            let windows = dot_windows(&dots, eyes, full_scale, now);
            let context = RunContext {
                started_unix_ms: Some(unix_ms()),
                model: model.and_then(model_name),
                eye_positions: Some(eyes),
            };

            calibration.start_job_with(GAZE, JobKind::PreciseRecenter, |item, base, _| {
                Job::start_precise_recenter(item, base, windows, full_scale, now)
                    .map(|job| job.with_run_context(context).in_vr())
            })?;

            (Show::Dots(dots), now, true, None, Vec::new())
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

            // The check starts where the dots leave off.
            let last = *grid.points().last().unwrap_or(&Angles::default());
            let check = Sequence::new(
                check_points(seed()),
                last,
                Timing::default(),
                Look::default(),
            );
            let check_windows = dot_windows(&check, eyes, full_scale, t3);
            let straight = straight_ahead(eyes, full_scale);

            calibration.start_job_with(GAZE, JobKind::GazeAuto, |item, base, calibration| {
                let steps = vec![
                    Job::start_recenter(item, base, SEQUENCE_RECENTER_SEC, t0)?
                        .with_straight_ahead(straight, full_scale),
                    Job::start(JobKind::LookAround, item, base, &calibration.global, t1)?,
                    Job::start_dots(item, base, windows, full_scale, t2)?,
                    Job::start_check(item, base, check_windows, full_scale, t3)?,
                ];

                let context = RunContext {
                    started_unix_ms: Some(unix_ms()),
                    model: model.and_then(model_name),
                    eye_positions: Some(eyes),
                };

                Job::start_sequence(JobKind::GazeAuto, steps)
                    .map(|job| job.with_run_context(context).in_vr())
            })?;

            // Reaching the full scale on both axes makes the look-around's ±1 the
            // same angle the dots use.
            let sweep = Sweep::new(Angles::new(full_scale, full_scale), look_around_sec as f32);
            let offset = |t: f64| (t - t0) as f32;
            let show = Show::Chain(vec![
                (0.0, recenter_show(Angles::default(), SEQUENCE_RECENTER_SEC)),
                (offset(t1), Show::Sweep(sweep)),
                (offset(t2), Show::Dots(grid)),
                (offset(t3), Show::Dots(check)),
            ]);

            let intro = Intro {
                title: AUTO_INTRO_TITLE.to_owned(),
                lines: AUTO_INTRO.map(str::to_owned).to_vec(),
            };

            (show, t0, true, Some(intro), Vec::new())
        }
    };

    let start = calibration.epoch() + Duration::from_secs_f64(t0.max(0.0));

    if let Err(error) = vr.play(show, start, backdrop, intro, captions).await {
        calibration.cancel_job();

        return Err(error);
    }

    Ok(())
}

/// Shows the last check's result in the headset, for each eye that has one.
pub async fn show_check(calibration: &CalibrationService, vr: &VrService) -> Result<(), String> {
    let settings = calibration.calibration();
    let sides = settings.items.get(GAZE).map(|item| &item.sides);
    let checks = ["left", "right"].map(|side| {
        sides
            .and_then(|sides| sides.get(side))
            .and_then(|side| side.gaze_check.clone())
    });

    if checks.iter().all(Option::is_none) {
        return Err("no check to show".to_owned());
    }

    vr.show_check(checks, settings.eye.gaze_full_scale_deg)
        .await
}

/// A seed for the check's dots, different each run.
/// Now, in milliseconds since the Unix epoch.
fn unix_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_millis() as u64)
}

/// `model` as the tracking settings spell it.
fn model_name(model: ModelKind) -> Option<String> {
    serde_json::to_value(model)
        .ok()
        .and_then(|value| value.as_str().map(str::to_owned))
}

fn seed() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(1, |since| since.as_nanos() as u64)
}

/// [`CHECK_DOTS`] places for the check, inside [`CHECK_REACH_DEG`] and at least
/// [`CHECK_SPACING_DEG`] apart, drawn from `seed`. Each lands in its own part of the
/// view, so the check covers the middle and the edges alike.
pub fn check_points(seed: u64) -> Vec<Angles> {
    // xorshift64*: plenty for picking places, and needs no dependency.
    let mut state = seed | 1;
    let mut next = move || {
        state ^= state >> 12;
        state ^= state << 25;
        state ^= state >> 27;

        (state.wrapping_mul(0x2545_f491_4f6c_dd1d) >> 40) as f32 / (1u64 << 24) as f32
    };

    let (reach_x, reach_y) = CHECK_REACH_DEG;
    let mut points: Vec<Angles> = Vec::with_capacity(CHECK_DOTS);

    // A few hundred tries is far more than five spaced dots in this area take; a
    // dot that still finds no room goes in anyway.
    for _ in 0..CHECK_DOTS {
        let mut candidate = Angles::default();

        for _ in 0..200 {
            candidate = Angles::new(
                (next() * 2.0 - 1.0) * reach_x,
                (next() * 2.0 - 1.0) * reach_y,
            );

            let spaced = points.iter().all(|point| {
                (point.yaw_deg - candidate.yaw_deg).hypot(point.pitch_deg - candidate.pitch_deg)
                    >= CHECK_SPACING_DEG
            });
            if spaced {
                break;
            }
        }

        points.push(candidate);
    }

    points
}

/// A dot straight ahead, held for `seconds`, with its ring closed around it.
fn hold_show(seconds: f64) -> Show {
    let timing = Timing {
        move_s: 0.0,
        close_s: 0.0,
        capture_s: seconds as f32,
        ..Timing::default()
    };

    Show::Dots(Sequence::new(
        vec![Angles::default()],
        Angles::default(),
        timing,
        Look::default(),
    ))
}

/// A recenter's show: the dot glides from `from` to straight ahead while a large
/// ring closes onto it, and holds there for the window the median reads at the end.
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

/// Where each eye looks, in output units, at a dot straight ahead of the head.
fn straight_ahead(eyes: [[f32; 3]; 2], full_scale: f32) -> [[f32; 2]; 2] {
    let point = geometry::point(Angles::default(), DISTANCE_M);

    eyes.map(|eye| {
        let angles = geometry::angles_from(eye, point);

        [angles.yaw_deg / full_scale, angles.pitch_deg / full_scale]
    })
}

/// The capture window of each dot of `grid` (any dot sequence) started at service time `t0`, with
/// where each eye has to look, in output units.
///
/// An eye sits a few centimeters off the head's middle, so at 2 m it sees a dot
/// a little to the side of where the head does; each eye gets its own angles.
fn dot_windows(grid: &Sequence, eyes: [[f32; 3]; 2], full_scale: f32, t0: f64) -> Vec<DotWindow> {
    let timing = grid.timing;
    let step = f64::from(timing.step_s());
    let settle = f64::from(timing.move_s + timing.close_s);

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
