//! Calibrations guided in the headset: the gaze's, and the eyelids'.
//!
//! The recenters start a calibration job and a show on the VR thread at the same moment
//! of the calibration service's clock, so the job's capture windows and the ring that
//! closes in the headset line up. The longer calibrations go step by step: before each
//! step a card in the headset says what to do, and the step begins when the user pulls a
//! controller's trigger or confirms in the app. The VR thread follows the job
//! ([`JobGuide`]), which is the one that keeps the steps' times.
//!
//! - **Recenter** (the gaze's Fast recenter button while SteamVR is connected): a dot
//!   straight ahead over the scene, whose large ring closes onto it in a second; the
//!   center is the median of the next second.
//! - **Precise recenter**: on the backdrop, the centre dot and the four half-way
//!   corners of the grid, each held like a calibration dot. The center moves by the
//!   mean miss over them; the fit and the curves stay. About 12 s.
//! - **Auto** (the gaze's Auto calibrate): four steps on the backdrop, applied at their
//!   end: a recenter, a look-around following a dot that spirals out to the gaze full
//!   scale and back, the 17 dots, and a check: five dots at random places, where the
//!   finished calibration's miss is measured. [`show_check`] then shows the result in
//!   the headset. No recenter follows the dots: they have just measured straight ahead,
//!   and a short recenter there only adds noise.
//! - **Eyelid** (the eyelids' Auto calibrate while SteamVR is connected): the eyelid
//!   job's three steps, each with a dot straight ahead on the backdrop and the step's
//!   title under it. Looking at the dot keeps the gaze ahead while the open level is
//!   taken (looking down at a monitor lowers the lid), and the backdrop is the same for
//!   everyone. The app beeps when a step begins and when it ends, which closed eyes need.
//!
//! A recenter puts each eye's gaze where that eye looks at the dot straight ahead,
//! not at 0: at 2 m an eye a few centimeters off the head's middle turns a little
//! toward it, and the dots are fitted to those angles too.

use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use calib::jobs::{
    EYELID_CLOSED_SEC, EYELID_OPEN_SEC, EYELID_WIDE_SEC, RECENTER_SAMPLE_WINDOW_SEC,
};
use calib::{DotWindow, Job, JobKind, RunContext};
use serde::Deserialize;
use tracking::adapter::ModelKind;
use vr::sequence::{Look, Sequence, Sweep, Timing};
use vr::{Angles, DISTANCE_M, geometry};

use crate::calibration::CalibrationService;
use crate::steamvr::{Guide, GuideAt, GuideStep, Show, VrService};
use crate::vr_text::{GuideText, MAX_CARD_LINES, Text};

/// The gaze item the gaze's VR calibrations work on.
const GAZE: &str = "gaze";

/// The eyelid item the eyelid's VR calibration works on.
const EYELID: &str = "eyelid";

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

/// Starts `kind`: its job and its show in the headset. `model` is the eye model in use,
/// which the gaze run record names, and `text` what the calibrations that go step by step
/// say, a card per step.
pub async fn start(
    calibration: &CalibrationService,
    vr: &VrService,
    kind: VrCalibration,
    model: Option<ModelKind>,
    text: Option<GuideText>,
) -> Result<(), String> {
    let status = vr.status();
    if !status.connected {
        return Err("connect SteamVR first".to_owned());
    }

    let settings = calibration.calibration();
    let full_scale = settings.eye.gaze_full_scale_deg;
    let now = calibration.now();
    let context = RunContext {
        started_unix_ms: Some(unix_ms()),
        model: model.and_then(model_name),
        eye_positions: status.eyes,
    };
    let eyes = || {
        status
            .eyes
            .ok_or("SteamVR hasn't reported the eye positions")
    };

    let started = match kind {
        VrCalibration::Eyelid => {
            let seconds = [EYELID_OPEN_SEC, EYELID_CLOSED_SEC, EYELID_WIDE_SEC];
            let (steps, prompt) = guide_steps(text, seconds.map(hold_show).to_vec(), true)?;

            let job = calibration.start_job_with(
                EYELID,
                JobKind::Eyelid,
                |item, base, calibration| {
                    Job::start(JobKind::Eyelid, item, base, &calibration.global, now)
                        .map(Job::in_vr)
                },
            )?;

            vr.guide(steps, prompt, JobGuide::new(calibration, job))
                .await
        }
        VrCalibration::Recenter => {
            // Without eye positions the eyes look at 0, as on the desktop, and there
            // is no run record.
            let straight = status.eyes.map(|eyes| straight_ahead(eyes, full_scale));

            calibration.start_job_with(GAZE, JobKind::Recenter, |item, base, _| {
                let job = Job::start_recenter(item, base, BUTTON_RECENTER_SEC, now)?;
                let job = match straight {
                    Some(targets) => job.with_straight_ahead(targets, full_scale),
                    None => job,
                };

                Ok(job.with_run_context(context).in_vr())
            })?;

            vr.play(
                recenter_show(BUTTON_RECENTER_SEC),
                instant(calibration, now),
                false,
            )
            .await
        }
        VrCalibration::PreciseRecenter => {
            let points = PRECISE_RECENTER_DOTS
                .iter()
                .map(|&(yaw, pitch)| Angles::new(yaw, pitch))
                .collect();

            // The same choreography and backdrop as the calibration's dots, so the eye
            // is read as it was when the fit was made. The first dot's move and ring
            // are the lead-in.
            let dots = dots_from_middle(points);
            let windows = dot_windows(&dots, eyes()?, full_scale, now);

            calibration.start_job_with(GAZE, JobKind::PreciseRecenter, |item, base, _| {
                Job::start_precise_recenter(item, base, windows, full_scale, now)
                    .map(|job| job.with_run_context(context).in_vr())
            })?;

            vr.play(Show::Dots(dots), instant(calibration, now), true)
                .await
        }
        VrCalibration::Auto => {
            let eyes = eyes()?;
            let look_around_sec = settings.global.auto_calibrate_sec;
            let grid = Show::grid();
            let check = dots_from_middle(check_points(seed()));

            // Reaching the full scale on both axes makes the look-around's ±1 the
            // same angle the dots use.
            let sweep = Sweep::new(Angles::new(full_scale, full_scale), look_around_sec);

            // Each step's times count from its own start, which its confirmation sets.
            let windows = dot_windows(&grid, eyes, full_scale, 0.0);
            let check_windows = dot_windows(&check, eyes, full_scale, 0.0);
            let straight = straight_ahead(eyes, full_scale);

            let shows = vec![
                recenter_show(SEQUENCE_RECENTER_SEC),
                Show::Sweep(sweep),
                Show::Dots(grid),
                Show::Dots(check),
            ];
            let (steps, prompt) = guide_steps(text, shows, false)?;

            let job = calibration.start_job_with(
                GAZE,
                JobKind::GazeAuto,
                |item, base, calibration| {
                    let steps = vec![
                        Job::start_recenter(item, base, SEQUENCE_RECENTER_SEC, 0.0)?
                            .with_straight_ahead(straight, full_scale),
                        Job::start(JobKind::LookAround, item, base, &calibration.global, 0.0)?,
                        Job::start_dots(item, base, windows, full_scale, 0.0)?,
                        Job::start_check(item, base, check_windows, full_scale, 0.0)?,
                    ];

                    Job::start_sequence(JobKind::GazeAuto, steps, now)
                        .map(|job| job.with_run_context(context).in_vr())
                },
            )?;

            vr.guide(steps, prompt, JobGuide::new(calibration, job))
                .await
        }
    };

    if started.is_err() {
        calibration.cancel_job();
    }

    started
}

/// The steps of a guided show from what each says and shows, with the prompt. `caption`
/// keeps each step's title under the dot.
fn guide_steps(
    text: Option<GuideText>,
    shows: Vec<Show>,
    caption: bool,
) -> Result<(Vec<GuideStep>, Text), String> {
    let GuideText { cards, prompt } = text.ok_or("the calibration came without instructions")?;

    if cards.len() != shows.len() {
        return Err(format!(
            "{} steps came with {} instructions",
            shows.len(),
            cards.len()
        ));
    }
    if cards.iter().any(|card| card.lines.len() > MAX_CARD_LINES) {
        return Err(format!(
            "instructions can't be longer than {MAX_CARD_LINES} lines"
        ));
    }

    let steps = cards
        .into_iter()
        .zip(shows)
        .map(|(text, show)| GuideStep {
            text,
            show,
            caption,
        })
        .collect();

    Ok((steps, prompt))
}

/// A calibration job as the VR thread follows it.
struct JobGuide {
    calibration: CalibrationService,
    job: u64,
}

impl JobGuide {
    fn new(calibration: &CalibrationService, job: u64) -> Arc<Self> {
        Arc::new(Self {
            calibration: calibration.clone(),
            job,
        })
    }
}

impl Guide for JobGuide {
    fn at(&self) -> Option<GuideAt> {
        self.calibration.job_step(self.job).map(|step| GuideAt {
            index: step.index,
            started: step.started.map(|t| instant(&self.calibration, t)),
        })
    }

    fn confirm(&self) {
        self.calibration.confirm_step();
    }

    fn lost(&self) {
        self.calibration
            .fail_job(self.job, "the headset's display was interrupted");
    }
}

/// The moment of service time `t`.
fn instant(calibration: &CalibrationService, t: f64) -> Instant {
    calibration.epoch() + Duration::from_secs_f64(t.max(0.0))
}

/// Shows the last check's result in the headset, for each eye that has one, with `texts`
/// (left, right) saying how far off each eye is.
pub async fn show_check(
    calibration: &CalibrationService,
    vr: &VrService,
    texts: [Option<Text>; 2],
) -> Result<(), String> {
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

    vr.show_check(checks, texts, settings.eye.gaze_full_scale_deg)
        .await
}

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

/// A seed for the check's dots, different each run.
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

/// The calibration dots' choreography over `points`, from the middle.
fn dots_from_middle(points: Vec<Angles>) -> Sequence {
    Sequence::new(
        points,
        Angles::default(),
        Timing::default(),
        Look::default(),
    )
}

/// A recenter's show: a large ring closes onto a dot straight ahead, which then holds
/// for the window the median reads at the end.
fn recenter_show(seconds: f64) -> Show {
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

    Show::Dots(Sequence::new(
        vec![Angles::default()],
        Angles::default(),
        timing,
        look,
    ))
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
