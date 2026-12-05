//! The Babble face model: one gray camera frame in, 45 expression values out.

use calib::RawFrame;

use crate::adapter::{
    Adapter, CameraValues, Input, check_input, check_len, check_output, set_finite,
};
use crate::axes::{AXES, AxisSource, FACE_OUTPUTS, FaceValue};
use crate::frames::{CameraRole, FRAME_PIXELS, FRAME_SIDE};
use crate::preprocess::Resizer;
use crate::runtime::{ModelSession, RuntimeError};

const WHAT: &str = "a Babble face model";

/// Runs the face model.
pub struct FaceAdapter {
    resizer: Resizer,
    input: Vec<f32>,
}

impl FaceAdapter {
    /// Fails if the session doesn't have this type's shape.
    pub fn new(session: &ModelSession) -> Result<Self, RuntimeError> {
        check_input(session, WHAT, 1, Some(FRAME_SIDE as i64))?;
        check_output(session, WHAT, FACE_OUTPUTS as i64)?;

        Ok(Self {
            resizer: Resizer::new(FRAME_SIDE),
            input: vec![0.0; FRAME_PIXELS],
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

        let values = session.run(&[1, 1, FRAME_SIDE, FRAME_SIDE], &self.input)?;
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
