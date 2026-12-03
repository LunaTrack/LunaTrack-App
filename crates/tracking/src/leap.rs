//! ETVR LEAP: one eye at a time, seven (x, y) points out, all in 0..1.
//!
//! Points 1 to 4 sit on the lids and point 6 is the pupil. The lid value is a raw
//! distance, about 0 to 0.4, which is why it needs calibrating. Gaze is the pupil's
//! place in the image, on -1..1 with positive x to the right and positive y up for
//! a picture that shows the eye as someone facing the user sees it. Calibration sets
//! its center and range.

use calib::RawFrame;

use crate::adapter::{
    Adapter, CameraValues, EyeLandmarks, Input, check_input, check_len, check_output, set_finite,
};
use crate::axes::{AXES, AxisDef, AxisSource};
use crate::frames::CameraRole;
use crate::preprocess::Resizer;
use crate::runtime::{ModelSession, RuntimeError};

const WHAT: &str = "an ETVR LEAP model";

/// The model's input side.
const SIDE: usize = 112;

/// Seven points of two values each.
const OUTPUTS: usize = 14;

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
        .collect();

        Ok(Self {
            resizer: Resizer::new(SIDE),
            input: vec![0.0; SIDE * SIDE],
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
        for eye in &self.eyes {
            let Some(pixels) = input.new_frame(eye.role) else {
                continue;
            };

            self.resizer.resize(pixels, 1.0 / 255.0, &mut self.input);

            let values = session.run(&[1, 1, SIDE, SIDE], &self.input)?;
            check_len(&values, OUTPUTS)?;

            let point = |index: usize| (values[index * 2], values[index * 2 + 1]);
            let distance = |a: (f32, f32), b: (f32, f32)| (a.0 - b.0).hypot(a.1 - b.1);

            let (pupil_x, pupil_y) = point(6);
            let lid = (distance(point(1), point(3)) + distance(point(2), point(4))) / 2.0;

            let mut frame = RawFrame::new();
            // In that picture the pupil moves left when the user looks right and up
            // when they look up, so both axes are turned around to give positive right
            // and up.
            set_finite(&mut frame, eye.x, 1.0 - pupil_x * 2.0);
            set_finite(&mut frame, eye.y, 1.0 - pupil_y * 2.0);
            set_finite(&mut frame, eye.lid, lid);

            let landmarks: EyeLandmarks = std::array::from_fn(|index| {
                let (x, y) = point(index);

                [x, y]
            });
            let finite = landmarks.iter().flatten().all(|value| value.is_finite());

            out.push(CameraValues {
                role: eye.role,
                frame,
                landmarks: finite.then_some(landmarks),
            });
        }

        Ok(())
    }
}
