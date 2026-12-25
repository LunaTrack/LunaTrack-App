//! Cheek puffs from a second face model, run only while they may be needed.
//!
//! Babble's 240 px face model reads a puff of both cheeks, but not of one: that comes
//! out as the mouth pulled to the other side. The 224 px model before it does read one
//! cheek. Running both on every frame would double the work, so the first model's own
//! mistake decides: the second runs only while the mouth looks pulled to one side. At
//! rest and in speech that is almost never.

use std::time::Duration;

use crate::face::FaceInput;
use crate::frames::Pixels;
use crate::runtime::{ModelSession, Provider, RuntimeError, SessionOptions};

/// Outputs of the face model this file reads or changes. `axes.rs` has the whole table.
const CHEEK_LEFT: usize = 0;
const CHEEK_RIGHT: usize = 1;
const MOUTH_LEFT: usize = 12;
const MOUTH_RIGHT: usize = 13;

/// How far the mouth must look pulled to one side. A one-sided puff reads 0.6 to 0.8
/// here, and 95 % of speech stays under 0.1.
const PULL: f32 = 0.25;

/// Frames the second model stays in use after the last pulled one, about 0.3 s, so a
/// value near the limit doesn't switch it on and off.
const HOLD_FRAMES: u32 = 9;

/// On the CPU the second model reads only every third frame. With one thread, both
/// models together take longer than the 33 ms between two frames.
const CPU_EVERY: u32 = 3;

/// Errors in a row after which the second model is given up.
const MAX_ERRORS: u32 = 3;

/// What a frame needs from the second model.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Need {
    Nothing,

    /// The cheeks of its last run.
    Held,

    /// A run on this frame.
    Run,
}

/// Decides when the second model runs, and keeps its cheeks between runs.
#[derive(Debug)]
struct CheekGate {
    /// While open, the second model runs on every n-th frame.
    every: u32,

    /// Frames until the gate closes; 0 while it is closed.
    frames_left: u32,

    /// Frames since the gate opened.
    turn: u32,

    /// The output of the cheek that may be puffed: the one the mouth is pulled away from.
    cheek: usize,

    /// The second model's left and right cheek from its last run.
    held: [f32; 2],
}

impl CheekGate {
    fn new(every: u32) -> Self {
        Self {
            every: every.max(1),
            frames_left: 0,
            turn: 0,
            cheek: CHEEK_LEFT,
            held: [0.0; 2],
        }
    }

    /// Takes the first model's outputs of the next frame.
    fn step(&mut self, outputs: &[f32]) -> Need {
        // A NaN is over no limit, so it never opens the gate.
        let pull = outputs[MOUTH_RIGHT] - outputs[MOUTH_LEFT];

        if pull.abs() > PULL {
            // What an earlier opening left behind says nothing about this one.
            if self.frames_left == 0 {
                self.turn = 0;
                self.held = [0.0; 2];
            }

            self.cheek = if pull > 0.0 { CHEEK_LEFT } else { CHEEK_RIGHT };
            self.frames_left = HOLD_FRAMES + 1;
        }

        if self.frames_left == 0 {
            return Need::Nothing;
        }

        let need = if self.turn.is_multiple_of(self.every) {
            Need::Run
        } else {
            Need::Held
        };

        self.frames_left -= 1;
        self.turn += 1;

        need
    }

    /// Keeps the cheeks of a run of the second model.
    fn keep(&mut self, outputs: &[f32]) {
        self.held = [outputs[CHEEK_LEFT], outputs[CHEEK_RIGHT]];
    }

    /// Raises the cheek that may be puffed to what the second model saw. The other one
    /// stays as it is: the second model reads a little there too, which is wrong.
    fn fill(&self, outputs: &mut [f32]) {
        // `max` gives the other value when one is NaN.
        outputs[self.cheek] = outputs[self.cheek].max(self.held[self.cheek]);
    }
}

/// The second face model and its gate.
pub(crate) struct CheekModel {
    session: ModelSession,
    input: FaceInput,
    gate: CheekGate,
    errors_in_a_row: u32,
}

impl CheekModel {
    /// Opens a face model for its cheeks.
    pub(crate) fn open(model: &[u8], options: SessionOptions) -> Result<Self, RuntimeError> {
        let session = ModelSession::from_memory(model, options)?;
        let input = FaceInput::new(&session)?;

        let every = match options.provider {
            Provider::Cpu => CPU_EVERY,
            Provider::DirectMl => 1,
        };

        Ok(Self {
            session,
            input,
            gate: CheekGate::new(every),
            errors_in_a_row: 0,
        })
    }

    /// Fills in the puffed cheek in the first model's `outputs` of the same frame.
    /// Returns whether this model ran.
    ///
    /// One failed run changes nothing in that frame. An error comes back only once
    /// they repeat, and then the model isn't worth keeping.
    pub(crate) fn fill(
        &mut self,
        pixels: &Pixels,
        outputs: &mut [f32],
    ) -> Result<bool, RuntimeError> {
        let need = self.gate.step(outputs);

        if need == Need::Nothing {
            return Ok(false);
        }

        if need == Need::Run {
            match self.input.run(&mut self.session, pixels) {
                Ok(seen) => {
                    self.errors_in_a_row = 0;
                    self.gate.keep(&seen);
                }
                Err(error) => {
                    self.errors_in_a_row += 1;

                    return if self.errors_in_a_row < MAX_ERRORS {
                        Ok(false)
                    } else {
                        Err(error)
                    };
                }
            }
        }

        self.gate.fill(outputs);

        Ok(need == Need::Run)
    }

    /// Returns the time spent inside ONNX Runtime since the last call.
    pub(crate) fn take_run_time(&mut self) -> Duration {
        self.session.take_run_time()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::axes::{AXES, AxisSource, FACE_OUTPUTS, FaceValue};

    /// Outputs of the first model with the mouth pulled to one side.
    fn outputs(mouth_left: f32, mouth_right: f32) -> Vec<f32> {
        let mut outputs = vec![0.0; FACE_OUTPUTS];
        outputs[MOUTH_LEFT] = mouth_left;
        outputs[MOUTH_RIGHT] = mouth_right;

        outputs
    }

    /// Outputs of the second model with these cheeks.
    fn cheeks(left: f32, right: f32) -> Vec<f32> {
        let mut outputs = vec![0.0; FACE_OUTPUTS];
        outputs[CHEEK_LEFT] = left;
        outputs[CHEEK_RIGHT] = right;

        outputs
    }

    // The indices here are the ones the axis table sends out under these names.
    #[test]
    fn indices_match_the_axis_table() {
        let source = |item: &str, side: &str| {
            AXES.iter()
                .find(|def| def.item == item && def.side == side)
                .map(|def| def.source)
        };

        assert_eq!(
            source("cheek_puff", "left"),
            Some(AxisSource::Face(FaceValue::Output(CHEEK_LEFT)))
        );
        assert_eq!(
            source("cheek_puff", "right"),
            Some(AxisSource::Face(FaceValue::Output(CHEEK_RIGHT)))
        );
        assert_eq!(
            source("mouth_x", "center"),
            Some(AxisSource::Face(FaceValue::Difference {
                positive: MOUTH_RIGHT,
                negative: MOUTH_LEFT,
            }))
        );
    }

    // A mouth near its middle, or a NaN, never asks for the second model.
    #[test]
    fn a_centred_mouth_needs_nothing() {
        let mut gate = CheekGate::new(1);

        for frame in [
            outputs(0.0, 0.0),
            outputs(0.8, 0.8),
            outputs(0.0, PULL),
            outputs(f32::NAN, 0.9),
        ] {
            assert_eq!(gate.step(&frame), Need::Nothing);
        }
    }

    // The gate opens on the pulled frame itself, stays open for the hold, then closes.
    #[test]
    fn the_gate_holds_and_closes() {
        let mut gate = CheekGate::new(1);

        assert_eq!(gate.step(&outputs(0.0, 0.7)), Need::Run);
        for _ in 0..HOLD_FRAMES {
            assert_eq!(gate.step(&outputs(0.0, 0.0)), Need::Run);
        }

        assert_eq!(gate.step(&outputs(0.0, 0.0)), Need::Nothing);
    }

    // With `every` 3, one frame runs and two use its cheeks.
    #[test]
    fn a_slower_pace_holds_the_cheeks_between_runs() {
        let mut gate = CheekGate::new(3);
        let pulled = outputs(0.0, 0.7);

        let needs: Vec<Need> = (0..6).map(|_| gate.step(&pulled)).collect();

        assert_eq!(
            needs,
            [
                Need::Run,
                Need::Held,
                Need::Held,
                Need::Run,
                Need::Held,
                Need::Held
            ]
        );
    }

    // Only the cheek away from the mouth is filled in, whichever side that is.
    #[test]
    fn only_the_far_cheek_is_filled() {
        let mut gate = CheekGate::new(1);

        let mut right = outputs(0.0, 0.7);
        gate.step(&right);
        gate.keep(&cheeks(0.8, 0.3));
        gate.fill(&mut right);
        assert_eq!((right[CHEEK_LEFT], right[CHEEK_RIGHT]), (0.8, 0.0));

        let mut left = outputs(0.7, 0.0);
        gate.step(&left);
        gate.keep(&cheeks(0.3, 0.8));
        gate.fill(&mut left);
        assert_eq!((left[CHEEK_LEFT], left[CHEEK_RIGHT]), (0.0, 0.8));
    }

    // The first model's own value stays when it is higher, or when the second one is NaN.
    #[test]
    fn filling_never_lowers_a_cheek() {
        let mut gate = CheekGate::new(1);
        let mut frame = outputs(0.0, 0.7);
        frame[CHEEK_LEFT] = 0.9;

        gate.step(&frame);

        gate.keep(&cheeks(0.5, 0.0));
        gate.fill(&mut frame);
        assert_eq!(frame[CHEEK_LEFT], 0.9);

        gate.keep(&cheeks(f32::NAN, 0.0));
        gate.fill(&mut frame);
        assert_eq!(frame[CHEEK_LEFT], 0.9);
    }

    // Cheeks of an earlier opening don't come back when the gate opens again.
    #[test]
    fn a_new_opening_starts_empty() {
        let mut gate = CheekGate::new(3);

        gate.step(&outputs(0.0, 0.7));
        gate.keep(&cheeks(0.8, 0.0));
        while gate.step(&outputs(0.0, 0.0)) != Need::Nothing {}

        let mut frame = outputs(0.0, 0.7);
        assert_eq!(gate.step(&frame), Need::Run);

        // As if that run had failed: nothing was kept, so nothing is filled in.
        gate.fill(&mut frame);
        assert_eq!(frame[CHEEK_LEFT], 0.0);
    }
}
