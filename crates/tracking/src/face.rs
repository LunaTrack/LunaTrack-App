//! The Babble face model: one gray camera frame in, 45 expression values out.

use calib::RawFrame;

use crate::adapter::{
    Adapter, CameraValues, Input, check_input, check_len, check_output, set_finite,
};
use crate::axes::{AXES, AxisSource, FACE_OUTPUTS, FaceValue};
use crate::cheek::CheekModel;
use crate::frames::{CameraRole, Pixels};
use crate::preprocess::Resizer;
use crate::runtime::{ModelSession, RuntimeError, SessionOptions};

const WHAT: &str = "a Babble face model";

/// The input sides Babble has released the model with. Any other size is some other
/// model, whose values would mean something else.
const SIDES: [usize; 2] = [224, 240];

/// Turns frames into one face model's input and runs it.
pub(crate) struct FaceInput {
    resizer: Resizer,
    input: Vec<f32>,
}

impl FaceInput {
    /// Fails if the session doesn't have this type's shape.
    pub(crate) fn new(session: &ModelSession) -> Result<Self, RuntimeError> {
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

    /// Returns the model's outputs for a frame.
    pub(crate) fn run(
        &mut self,
        session: &mut ModelSession,
        pixels: &Pixels,
    ) -> Result<Vec<f32>, RuntimeError> {
        self.resizer.resize(pixels, 1.0 / 255.0, &mut self.input);

        let side = self.resizer.side();
        let outputs = session.run(&[1, 1, side, side], &self.input)?;
        check_len(&outputs, FACE_OUTPUTS)?;

        Ok(outputs)
    }
}

/// Runs the face model, and a second one for the cheeks if there is one.
pub struct FaceAdapter {
    input: FaceInput,
    cheek: Option<CheekModel>,

    /// Why the cheek model isn't in use, until it is reported.
    cheek_error: Option<String>,
}

impl FaceAdapter {
    /// Fails if the session doesn't have this type's shape.
    pub fn new(session: &ModelSession) -> Result<Self, RuntimeError> {
        Ok(Self {
            input: FaceInput::new(session)?,
            cheek: None,
            cheek_error: None,
        })
    }

    /// Adds a second face model for one-sided cheek puffs. One that can't be opened
    /// is reported and left out, since the rest of the face doesn't depend on it.
    pub fn with_cheek_model(mut self, model: &[u8], options: SessionOptions) -> Self {
        match CheekModel::open(model, options) {
            Ok(cheek) => self.cheek = Some(cheek),
            Err(error) => self.cheek_error = Some(error.to_string()),
        }

        self
    }

    /// Fills in the puffed cheek from the second model. Returns whether that model
    /// ran, or `None` without one.
    fn fill_cheek(
        &mut self,
        session: &mut ModelSession,
        pixels: &Pixels,
        outputs: &mut [f32],
    ) -> Option<bool> {
        let cheek = self.cheek.as_mut()?;
        let filled = cheek.fill(pixels, outputs);

        // The slot shows one run time per frame, which covers both models.
        session.add_run_time(cheek.take_run_time());

        match filled {
            Ok(ran) => Some(ran),
            Err(error) => {
                self.cheek = None;
                self.cheek_error = Some(error.to_string());

                None
            }
        }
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

        let mut values = self.input.run(session, pixels)?;
        let cheek_ran = self.fill_cheek(session, pixels, &mut values);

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

        out.push(CameraValues {
            cheek_ran,
            ..CameraValues::new(CameraRole::Face, frame)
        });

        Ok(())
    }

    fn take_cheek_error(&mut self) -> Option<String> {
        self.cheek_error.take()
    }
}
