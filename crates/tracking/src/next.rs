//! ETVR NEXT: both eyes in one run.
//!
//! The input is six planes of raw 0..255 values: left eye RGB, then right eye RGB.
//! Our cameras are gray, so each eye's frame fills its three planes. The cameras
//! aren't synchronized and a waiting pair would rarely match, so a run takes the
//! other eye's latest frame. A missing eye is an all-black frame.
//!
//! Only the axes of eyes with a new frame are reported, each with that frame's time.
//! The other eye's values would come from a frame already reported, and repeating it
//! under a new time would make the filters see a change that didn't happen.
//!
//! The file's metadata names the outputs and can carry a curve per expression.

use calib::RawFrame;
use serde::Deserialize;

use crate::adapter::{Adapter, CameraValues, Input, check_input, check_len, check_output};
use crate::axes::{AXES, AxisDef, AxisSource};
use crate::frames::CameraRole;
use crate::preprocess::Resizer;
use crate::runtime::{ModelSession, RuntimeError};

const WHAT: &str = "an ETVR NEXT model";

/// Output values a NEXT file must have.
const OUTPUTS: usize = 12;

/// The planes of one input.
const PLANES: usize = 6;

/// A piecewise-linear map from a raw output to 0..1. The curve holds its end values
/// outside its points.
#[derive(Debug, Clone, PartialEq)]
pub struct Curve {
    points: Vec<(f32, f32)>,
}

impl Curve {
    /// Builds a curve from a file's points. A file is untrusted, so anything that
    /// can't be a function of x gives `None`, which leaves the value as it is.
    pub fn new(points: &[[f32; 2]]) -> Option<Self> {
        let mut points: Vec<(f32, f32)> = points.iter().map(|point| (point[0], point[1])).collect();

        points.sort_by(|a, b| a.0.total_cmp(&b.0));

        let usable = points.len() >= 2
            && points
                .iter()
                .all(|point| point.0.is_finite() && point.1.is_finite())
            && points.windows(2).all(|pair| pair[0].0 < pair[1].0);

        usable.then_some(Self { points })
    }

    /// The curve's value at `x`.
    pub fn eval(&self, x: f32) -> f32 {
        let upper = self.points.partition_point(|point| point.0 < x);

        match (upper.checked_sub(1), self.points.get(upper)) {
            (Some(below), Some(&(x1, y1))) => {
                let (x0, y0) = self.points[below];

                y0 + (y1 - y0) * (x - x0) / (x1 - x0)
            }
            (None, Some(&(_, y1))) => y1,
            (_, None) => self.points.last().map_or(x, |point| point.1),
        }
    }
}

/// The part of the `expression_range` metadata we read.
#[derive(Debug, Default, Deserialize)]
struct ExpressionRange {
    #[serde(default)]
    curves: Curves,
}

#[derive(Debug, Default, Deserialize)]
struct Curves {
    eyebrow: Option<Vec<[f32; 2]>>,
    eyelid: Option<Vec<[f32; 2]>>,
    squeeze: Option<Vec<[f32; 2]>>,
}

/// One registry row and where its value is.
struct Output {
    def: &'static AxisDef,
    role: CameraRole,
    index: usize,
    curve: Option<Curve>,
}

/// Runs NEXT when either eye has a new frame.
pub struct NextAdapter {
    side: usize,
    resizer: Resizer,
    input: Vec<f32>,
    plane: Vec<f32>,
    outputs: Vec<Output>,
}

impl NextAdapter {
    /// Fails if the session doesn't have this type's shape and metadata.
    pub fn new(session: &ModelSession) -> Result<Self, RuntimeError> {
        let side = check_input(session, WHAT, PLANES as i64, None)?;
        check_output(session, WHAT, OUTPUTS as i64)?;

        let refuse =
            |reason: String| RuntimeError::Unsupported(format!("this file isn't {WHAT}: {reason}"));

        // Normalized input would need other values, and would quietly give wrong results.
        let preprocess = session.metadata("preprocess")?;
        if preprocess.as_deref() != Some("rgb-raw-0-255") {
            return Err(refuse(format!("its input format is {preprocess:?}")));
        }

        // More than one frame per eye needs a history this app doesn't keep.
        if let Some(frames) = session.metadata("temporal_frames")?
            && frames.trim() != "1"
        {
            return Err(refuse(format!("it needs {frames} frames per eye")));
        }

        let names = session
            .metadata("outputs")?
            .ok_or_else(|| refuse("it doesn't name its outputs".to_owned()))?;
        let names: Vec<&str> = names.split(',').map(str::trim).collect();

        // Bad curves leave the values as they are, so calibration can still fix the range.
        let curves = session
            .metadata("expression_range")?
            .and_then(|text| serde_json::from_str::<ExpressionRange>(&text).ok())
            .unwrap_or_default()
            .curves;
        let curve_of = |name: &str| {
            let points = match name.rsplit_once('_')?.0 {
                "eyebrow" => curves.eyebrow.as_ref(),
                "eyelid" => curves.eyelid.as_ref(),
                "squeeze" => curves.squeeze.as_ref(),
                _ => None,
            };

            Curve::new(points?)
        };

        let mut outputs = Vec::new();
        for def in AXES {
            let AxisSource::Eye { next, .. } = def.source else {
                continue;
            };

            let index = names
                .iter()
                .position(|name| *name == next)
                .filter(|index| *index < OUTPUTS)
                .ok_or_else(|| refuse(format!("it has no output named {next}")))?;

            outputs.push(Output {
                def,
                role: crate::adapter::camera_of(def),
                index,
                curve: curve_of(next),
            });
        }

        Ok(Self {
            side,
            resizer: Resizer::new(side),
            input: vec![0.0; PLANES * side * side],
            plane: vec![0.0; side * side],
            outputs,
        })
    }

    /// Fills one eye's three planes from its frame, or with black.
    fn fill_eye(&mut self, first_plane: usize, input: &Input<'_>, role: CameraRole) {
        let area = self.side * self.side;
        let planes = &mut self.input[first_plane * area..][..3 * area];

        match input.frames[role.index()] {
            Some(pixels) => {
                self.resizer.resize(pixels, 1.0, &mut self.plane);

                for plane in planes.chunks_exact_mut(area) {
                    plane.copy_from_slice(&self.plane);
                }
            }
            None => planes.fill(0.0),
        }
    }
}

impl Adapter for NextAdapter {
    fn run(
        &mut self,
        session: &mut ModelSession,
        input: &Input<'_>,
        out: &mut Vec<CameraValues>,
    ) -> Result<(), RuntimeError> {
        let eyes = [CameraRole::LeftEye, CameraRole::RightEye];
        let is_new = |role: CameraRole| input.new_frame(role).is_some();

        if !eyes.into_iter().any(is_new) {
            return Ok(());
        }

        self.fill_eye(0, input, CameraRole::LeftEye);
        self.fill_eye(3, input, CameraRole::RightEye);

        let values = session.run(&[1, PLANES, self.side, self.side], &self.input)?;
        check_len(&values, OUTPUTS)?;

        for role in eyes.into_iter().filter(|role| is_new(*role)) {
            let mut frame = RawFrame::new();

            // Each output after its curve, before the squeeze goes into the lid.
            let mut eye_values: Vec<(&Output, f32)> = Vec::new();

            for output in self.outputs.iter().filter(|output| output.role == role) {
                let raw = values[output.index];

                // A curve would clamp a NaN into a plausible value, so this checks first.
                if raw.is_finite() {
                    let value = output.curve.as_ref().map_or(raw, |curve| curve.eval(raw));

                    eye_values.push((output, value));
                }
            }

            let squeeze = eye_values
                .iter()
                .find(|(output, _)| output.def.item == "squeeze")
                .map(|(_, value)| *value);

            for (output, value) in eye_values {
                let value = match output.def.item {
                    "eyelid" => squeezed_lid(value, squeeze),
                    "brow" => signed_brow(value),
                    _ => value,
                };

                frame.set(output.def.item, output.def.side, output.def.axis, value);
            }

            out.push(CameraValues::new(role, frame));
        }

        Ok(())
    }
}

/// Openness after the squeeze. A forceful squint reads as more closed, so the
/// lid is scaled down by the squeeze. Without a finite squeeze the lid is kept.
fn squeezed_lid(lid: f32, squeeze: Option<f32>) -> f32 {
    match squeeze {
        Some(squeeze) if squeeze.is_finite() => lid * (1.0 - squeeze.clamp(0.0, 1.0)),
        _ => lid,
    }
}

/// The brow around its rest. NEXT's curve gives 0 for fully lowered, 0.5 at rest
/// and 1 for fully raised; the signed axis wants rest at 0, raised above it and
/// lowered below. A file without a curve has its rest elsewhere, which the
/// brow's recenter measures.
fn signed_brow(value: f32) -> f32 {
    value * 2.0 - 1.0
}

#[cfg(test)]
mod tests {
    use super::{Curve, signed_brow, squeezed_lid};

    // The curve's rest, ends and middle land at the signed axis' rest and ends.
    #[test]
    fn the_brow_becomes_signed_around_its_rest() {
        assert_eq!(signed_brow(0.0), -1.0);
        assert_eq!(signed_brow(0.5), 0.0);
        assert_eq!(signed_brow(1.0), 1.0);
    }

    // No squeeze, or a squeeze that isn't a number, leaves the lid alone.
    #[test]
    fn a_missing_squeeze_keeps_the_lid() {
        assert_eq!(squeezed_lid(0.7, None), 0.7);
        assert_eq!(squeezed_lid(0.7, Some(f32::NAN)), 0.7);
        assert_eq!(squeezed_lid(0.7, Some(f32::INFINITY)), 0.7);
    }

    // A squeeze scales the lid down, so a full squint closes it.
    #[test]
    fn a_squeeze_closes_the_lid() {
        assert!((squeezed_lid(0.8, Some(0.5)) - 0.4).abs() < 1e-6);
        assert_eq!(squeezed_lid(0.8, Some(1.0)), 0.0);
    }

    // Squeeze is clamped to 0..1, so an out-of-range value can't open or flip the lid.
    #[test]
    fn the_squeeze_is_clamped_to_its_range() {
        assert_eq!(squeezed_lid(0.8, Some(-0.5)), 0.8);
        assert_eq!(squeezed_lid(0.8, Some(2.0)), 0.0);
    }

    // Straight lines between the points, and the end values outside them.
    #[test]
    fn curve_interpolates_and_holds_its_ends() {
        let curve = Curve::new(&[[0.2, 0.0], [0.4, 0.5], [0.8, 1.0]]).expect("usable");

        assert!((curve.eval(0.3) - 0.25).abs() < 1e-6);
        assert!((curve.eval(0.6) - 0.75).abs() < 1e-6);
        assert_eq!(curve.eval(0.4), 0.5);
        assert_eq!(curve.eval(0.0), 0.0);
        assert_eq!(curve.eval(1.0), 1.0);
    }

    // The points' order in the file doesn't matter.
    #[test]
    fn curve_sorts_its_points() {
        let curve = Curve::new(&[[1.0, 1.0], [0.0, 0.0]]).expect("usable");

        assert_eq!(curve.eval(0.5), 0.5);
    }

    // A file can say anything, and a division by a zero step would give NaN.
    #[test]
    fn unusable_curves_are_refused() {
        assert!(Curve::new(&[[0.0, 0.0]]).is_none());
        assert!(Curve::new(&[[0.5, 0.0], [0.5, 1.0]]).is_none());
        assert!(Curve::new(&[[f32::NAN, 0.0], [0.5, 1.0]]).is_none());
    }
}
