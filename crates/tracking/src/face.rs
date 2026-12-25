//! The Babble face model: one gray camera frame in, 45 expression values out.

use calib::RawFrame;

use crate::adapter::{
    Adapter, CameraValues, Input, check_input, check_len, check_output, set_finite,
};
use crate::axes::{AXES, AxisSource, FACE_OUTPUTS, FaceValue};
use crate::frames::CameraRole;
use crate::preprocess::Resizer;
use crate::runtime::{ModelSession, RuntimeError};

const WHAT: &str = "a Babble face model";

/// The input sides Babble has released the model with. Any other size is some other
/// model, whose values would mean something else.
const SIDES: [usize; 2] = [224, 240];

/// Runs the face model.
pub struct FaceAdapter {
    resizer: Resizer,
    input: Vec<f32>,
}

impl FaceAdapter {
    /// Fails if the session doesn't have this type's shape.
    pub fn new(session: &ModelSession) -> Result<Self, RuntimeError> {
        let side = check_input(session, WHAT, 1, None)?;
        check_output(session, WHAT, FACE_OUTPUTS as i64)?;

        if !SIDES.contains(&side) {
            return Err(RuntimeError::Unsupported(format!(
                "this file isn't {WHAT}: its input is {side} x {side}, and it needs to be one of {SIDES:?}"
            )));
        }

        Ok(Self {
            resizer: Resizer::new(side),
            input: vec![0.0; side * side],
        })
    }
}

impl Adapter for FaceAdapter {
    fn run(
        &mut self,
        session: &mut ModelSession,
        input: &Input<'_>,
        out: &mut Vec<CameraValues>,
    ) -> Result<(), RuntimeError> {
        let Some(pixels) = input.new_frame(CameraRole::Face) else {
            return Ok(());
        };

        self.resizer.resize(pixels, 1.0 / 255.0, &mut self.input);

        let side = self.resizer.side();
        let values = session.run(&[1, 1, side, side], &self.input)?;
        check_len(&values, FACE_OUTPUTS)?;

        let mut frame = RawFrame::new();
        for def in AXES {
            let AxisSource::Face(source) = def.source else {
                continue;
            };

            // A NaN in either half of a pair makes the difference NaN too.
            let value = match source {
                FaceValue::Output(index) => values[index],
                FaceValue::Difference { positive, negative } => values[positive] - values[negative],
            };

            set_finite(&mut frame, def, value);
        }

        out.push(CameraValues::new(CameraRole::Face, frame));

        Ok(())
    }
}
