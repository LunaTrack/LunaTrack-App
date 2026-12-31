//! ETVR LEAP: one eye at a time, seven (x, y) points out, all in 0..1.
//!
//! Points 0 and 3 are the eye's corners, 1 and 2 sit on the upper lid, 4 and 5 on the
//! lower one, and point 6 is the pupil. The lid value is the eye aspect ratio: the
//! lids' opening over the eye's width, so it doesn't change with how big the eye is
//! in the crop. Calibration sets where it counts as closed and open. Gaze is the
//! pupil's place in the image, on -1..1 with positive x to the right and positive y
//! up for a picture that shows the eye as someone facing the user sees it.
//! Calibration sets its center and range.
//!
//! A quality gate drops a frame's gaze when the points don't look like an eye; the
//! lid still goes through, since a closing eye is exactly when the pupil goes away.

use std::collections::VecDeque;

use calib::RawFrame;

use crate::adapter::{
    Adapter, CameraValues, EyeLandmarks, Input, check_input, check_len, check_output, set_finite,
};
use crate::axes::{AXES, AxisDef, AxisSource};
use crate::frames::CameraRole;
use crate::preprocess::Resizer;
use crate::runtime::{ModelSession, RuntimeError};

const WHAT: &str = "an ETVR LEAP model";

/// What the metadata of a released LunaTrack-LEAP model gives as its name.
const RELEASE_NAME: &str = "LunaTrack-LEAP";

/// The model's input side.
const SIDE: usize = 112;

/// Seven points of two values each.
const OUTPUTS: usize = 14;

/// How far outside the crop a point may sit before the frame's gaze is dropped.
const POINT_MARGIN: f32 = 0.1;

/// How far the eye's width may stray from its recent median, as a share of it.
const WIDTH_TOLERANCE: f32 = 0.25;

/// How many recent widths the median looks at, about 1 to 3 s of frames.
const WIDTH_HISTORY: usize = 90;

/// How many widths the median needs before the width check counts.
const MIN_WIDTH_HISTORY: usize = 15;

/// How much the eye outline is grown around its middle before the pupil must be
/// inside it, so a pupil on the lid's edge still counts.
const OUTLINE_GROWTH: f32 = 1.5;

/// The axes of one eye, found once.
#[derive(Clone, Copy)]
struct EyeAxes {
    role: CameraRole,
    x: &'static AxisDef,
    y: &'static AxisDef,
    lid: &'static AxisDef,
}

/// Runs LEAP on each eye with a new frame.
pub struct LeapAdapter {
    resizer: Resizer,
    input: Vec<f32>,
    eyes: Vec<EyeAxes>,

    /// One gate per eye, in the order of `eyes`.
    gates: Vec<Gate>,
}

/// The version of LunaTrack-LEAP that a file is. `None` for a LEAP model from elsewhere,
/// and for one of ours that was never released.
pub(crate) fn release_version(session: &ModelSession) -> Result<Option<String>, RuntimeError> {
    if session.metadata("name")?.as_deref() != Some(RELEASE_NAME) {
        return Ok(None);
    }

    session.metadata("version")
}

/// The eye aspect ratio: the mean of the two lid openings over the eye's width.
/// About 0.3 for an open eye and near 0 for a closed one.
pub fn eye_aspect_ratio(points: &EyeLandmarks) -> f32 {
    let distance = |a: [f32; 2], b: [f32; 2]| (a[0] - b[0]).hypot(a[1] - b[1]);
    let opening = (distance(points[1], points[5]) + distance(points[2], points[4])) / 2.0;

    opening / distance(points[0], points[3])
}

/// Decides whether a frame's points are good enough to take its gaze from.
#[derive(Debug, Clone, Default)]
pub struct Gate {
    /// The eye's recent widths, newest last.
    widths: VecDeque<f32>,
}

impl Gate {
    /// Checks one frame's points and remembers its width. True means the gaze can be
    /// used: every point is near the crop, the eye is about as wide as lately, and
    /// the pupil is inside the eye's outline.
    pub fn accepts(&mut self, points: &EyeLandmarks) -> bool {
        let inside = points
            .iter()
            .flatten()
            .all(|&value| (-POINT_MARGIN..=1.0 + POINT_MARGIN).contains(&value));

        if !inside {
            return false;
        }

        let width = (points[0][0] - points[3][0]).hypot(points[0][1] - points[3][1]);
        let usual = self.median_width();

        // Every width counts toward the median, refused or not, so a camera that
        // moved for good is accepted again once the median catches up.
        self.widths.push_back(width);
        if self.widths.len() > WIDTH_HISTORY {
            self.widths.pop_front();
        }

        if let Some(usual) = usual
            && (width / usual - 1.0).abs() > WIDTH_TOLERANCE
        {
            return false;
        }

        pupil_in_outline(points)
    }

    /// The median of the recent widths, once there are enough of them.
    fn median_width(&self) -> Option<f32> {
        if self.widths.len() < MIN_WIDTH_HISTORY {
            return None;
        }

        let mut widths: Vec<f32> = self.widths.iter().copied().collect();
        widths.sort_by(f32::total_cmp);

        Some(widths[widths.len() / 2])
    }
}

/// Whether the pupil (point 6) is inside the outline of points 0 to 5, grown by
/// [`OUTLINE_GROWTH`] around its middle.
fn pupil_in_outline(points: &EyeLandmarks) -> bool {
    let outline = &points[..6];
    let middle = outline.iter().fold([0.0, 0.0], |sum, p| {
        [sum[0] + p[0] / 6.0, sum[1] + p[1] / 6.0]
    });
    let grown: Vec<[f32; 2]> = outline
        .iter()
        .map(|p| {
            [
                middle[0] + (p[0] - middle[0]) * OUTLINE_GROWTH,
                middle[1] + (p[1] - middle[1]) * OUTLINE_GROWTH,
            ]
        })
        .collect();
    let [x, y] = points[6];

    // Ray casting: a point is inside when a ray from it crosses the edges an odd
    // number of times.
    let mut inside = false;
    for (i, a) in grown.iter().enumerate() {
        let b = grown[(i + 1) % grown.len()];

        if (a[1] > y) != (b[1] > y) && x < a[0] + (y - a[1]) / (b[1] - a[1]) * (b[0] - a[0]) {
            inside = !inside;
        }
    }

    inside
}

/// The registry row of a LEAP axis.
fn row(item: &str, side: &str, axis: &str) -> Option<&'static AxisDef> {
    AXES.iter().find(|def| {
        def.item == item
            && def.side == side
            && def.axis == axis
            && matches!(def.source, AxisSource::Eye { leap: true, .. })
    })
}

impl LeapAdapter {
    /// Fails if the session doesn't have this type's shape.
    pub fn new(session: &ModelSession) -> Result<Self, RuntimeError> {
        check_input(session, WHAT, 1, Some(SIDE as i64))?;
        check_output(session, WHAT, OUTPUTS as i64)?;

        let eye = |role, side| {
            Some(EyeAxes {
                role,
                x: row("gaze", side, "x")?,
                y: row("gaze", side, "y")?,
                lid: row("eyelid", side, "openness")?,
            })
        };

        // A test holds the registry to these rows, so this always finds both.
        let eyes = [
            eye(CameraRole::LeftEye, "left"),
            eye(CameraRole::RightEye, "right"),
        ]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>();

        Ok(Self {
            resizer: Resizer::new(SIDE),
            input: vec![0.0; SIDE * SIDE],
            gates: vec![Gate::default(); eyes.len()],
            eyes,
        })
    }
}

impl Adapter for LeapAdapter {
    fn run(
        &mut self,
        session: &mut ModelSession,
        input: &Input<'_>,
        out: &mut Vec<CameraValues>,
    ) -> Result<(), RuntimeError> {
        for (eye, gate) in self.eyes.iter().zip(&mut self.gates) {
            let Some(pixels) = input.new_frame(eye.role) else {
                continue;
            };

            self.resizer.resize(pixels, 1.0 / 255.0, &mut self.input);

            let values = session.run(&[1, 1, SIDE, SIDE], &self.input)?;
            check_len(&values, OUTPUTS)?;

            let landmarks: EyeLandmarks =
                std::array::from_fn(|index| [values[index * 2], values[index * 2 + 1]]);
            let finite = landmarks.iter().flatten().all(|value| value.is_finite());

            // A frame with a NaN point gives nothing at all; `set_finite` would drop
            // its values one by one anyway.
            let accepted = finite && gate.accepts(&landmarks);

            let mut frame = RawFrame::new();
            if accepted {
                // In that picture the pupil moves left when the user looks right and up
                // when they look up, so both axes are turned around to give positive
                // right and up.
                let [pupil_x, pupil_y] = landmarks[6];

                set_finite(&mut frame, eye.x, 1.0 - pupil_x * 2.0);
                set_finite(&mut frame, eye.y, 1.0 - pupil_y * 2.0);
            }
            if finite {
                set_finite(&mut frame, eye.lid, eye_aspect_ratio(&landmarks));
            }

            out.push(CameraValues {
                role: eye.role,
                frame,
                landmarks: finite.then_some(landmarks),
                gaze_refused: finite && !accepted,
                cheek_ran: None,
            });
        }

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An open eye of the given width, centered, with the pupil in the middle.
    fn eye(width: f32) -> EyeLandmarks {
        let half = width / 2.0;

        [
            [0.5 - half, 0.5],
            [0.5 - half / 3.0, 0.4],
            [0.5 + half / 3.0, 0.4],
            [0.5 + half, 0.5],
            [0.5 + half / 3.0, 0.6],
            [0.5 - half / 3.0, 0.6],
            [0.5, 0.5],
        ]
    }

    // A sudden change of the eye's width is refused, and a lasting one is accepted
    // again once the median has moved.
    #[test]
    fn width_jumps_are_refused_until_they_last() {
        let mut gate = Gate::default();

        for _ in 0..MIN_WIDTH_HISTORY {
            assert!(gate.accepts(&eye(0.6)));
        }
        assert!(!gate.accepts(&eye(0.9)));

        let accepted = (0..WIDTH_HISTORY)
            .filter(|_| gate.accepts(&eye(0.9)))
            .count();
        assert!(accepted > WIDTH_HISTORY / 2, "{accepted}");
        assert!(gate.accepts(&eye(0.9)));
    }

    // Points far outside the crop are refused, a little outside is fine.
    #[test]
    fn points_must_stay_near_the_crop() {
        let mut gate = Gate::default();
        let mut points = eye(0.6);

        points[0][0] = -0.05;
        assert!(gate.accepts(&points));

        points[0][0] = -0.3;
        assert!(!gate.accepts(&points));
    }

    // A closed eye has no room for the pupil, so its gaze is refused.
    #[test]
    fn a_closed_eye_refuses_the_gaze() {
        let mut gate = Gate::default();
        let mut points = eye(0.6);

        for index in [1, 2, 4, 5] {
            points[index][1] = 0.5;
        }
        points[6][1] = 0.6;

        assert!(!gate.accepts(&points));
        assert!(eye_aspect_ratio(&points) < 1e-6);
    }
}
