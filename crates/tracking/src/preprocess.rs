//! Turns a camera frame into what a model reads.
//!
//! The user crops each camera in the Tracking page, and the model sees exactly
//! what that page shows, so [`apply_crop`] uses the same transform as
//! `FramePainter.paint` in `src/lib/render.ts`.

use serde::{Deserialize, Serialize};

use crate::frames::{FRAME_PIXELS, FRAME_SIDE, Pixels};

/// Side of a frame as a float, for the crop maths.
const SIDE: f32 = FRAME_SIDE as f32;

/// Half a frame: the center of the frame and of the output.
const HALF: f32 = SIDE / 2.0;

/// The part of a camera frame a model reads, in frame pixels: x right, y down, 0 to
/// [`FRAME_SIDE`]. The rectangle is turned clockwise by `angle_deg` about its center,
/// and what it covers is stretched onto the whole output, so a crop that isn't square
/// changes the picture's proportions.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Crop {
    pub center_x: f32,
    pub center_y: f32,
    pub width: f32,
    pub height: f32,
    /// Clockwise turn of the rectangle on the frame.
    pub angle_deg: f32,
}

impl Crop {
    /// The whole frame, as it is.
    pub const FULL: Self = Self {
        center_x: HALF,
        center_y: HALF,
        width: SIDE,
        height: SIDE,
        angle_deg: 0.0,
    };

    /// Whether this crop is the whole frame, which needs no resampling.
    pub fn is_full(self) -> bool {
        self == Self::FULL
    }
}

/// Draws the part of `src` that `crop` covers into `out`, stretched onto the whole
/// output.
///
/// Each output pixel center goes through the crop's own axes to find where to read
/// in the frame. Output pixels that land outside the frame get the frame's mean
/// brightness.
pub fn apply_crop(src: &Pixels, crop: Crop, out: &mut Pixels) {
    if crop.is_full() {
        out.copy_from_slice(src);

        return;
    }

    let (sin, cos) = crop.angle_deg.to_radians().sin_cos();
    let outside = frame_mean(src);

    for (oy, row) in out.as_chunks_mut::<FRAME_SIDE>().0.iter_mut().enumerate() {
        // Position on the crop's own y axis, in frame pixels from its center.
        let t = (oy as f32 + 0.5 - HALF) * (crop.height / SIDE);

        for (ox, pixel) in row.iter_mut().enumerate() {
            // Position on the crop's own x axis, in frame pixels from its center.
            let s = (ox as f32 + 0.5 - HALF) * (crop.width / SIDE);

            let source_x = crop.center_x + s * cos - t * sin;
            let source_y = crop.center_y + s * sin + t * cos;

            *pixel = if (0.0..SIDE).contains(&source_x) && (0.0..SIDE).contains(&source_y) {
                sample_bilinear(src, source_x - 0.5, source_y - 0.5)
            } else {
                outside
            };
        }
    }
}

/// The mean brightness of a frame, rounded to the nearest value.
fn frame_mean(src: &Pixels) -> u8 {
    let sum: u32 = src.iter().map(|&value| u32::from(value)).sum();
    let count = FRAME_PIXELS as u32;

    ((sum + count / 2) / count) as u8
}

/// Reads `src` at a position in pixel-index coordinates, between pixels too.
fn sample_bilinear(src: &Pixels, x: f32, y: f32) -> u8 {
    let last = FRAME_SIDE - 1;

    // Up to half a pixel past the edge counts as the edge pixel.
    let (x, y) = (x.max(0.0), y.max(0.0));
    let (x0, y0) = ((x as usize).min(last), (y as usize).min(last));
    let (x1, y1) = ((x0 + 1).min(last), (y0 + 1).min(last));
    let (wx, wy) = (x - x0 as f32, y - y0 as f32);

    let at = |x: usize, y: usize| f32::from(src[y * FRAME_SIDE + x]);

    let top = at(x0, y0) * (1.0 - wx) + at(x1, y0) * wx;
    let bottom = at(x0, y1) * (1.0 - wx) + at(x1, y1) * wx;

    (top * (1.0 - wy) + bottom * wy + 0.5) as u8
}

/// One output line's position in the source, kept so a resize computes it once.
#[derive(Debug, Clone, Copy)]
struct Step {
    low: usize,
    high: usize,
    weight: f32,
}

/// Shrinks or grows camera frames to a model's input size.
///
/// This is bilinear, reading between the four nearest pixels like OpenCV's
/// `INTER_LINEAR`, because that's how the models' authors fed them.
#[derive(Debug, Clone)]
pub struct Resizer {
    side: usize,
    steps: Vec<Step>,
}

impl Resizer {
    /// A resizer to `side` x `side`.
    pub fn new(side: usize) -> Self {
        let ratio = FRAME_SIDE as f32 / side as f32;

        let steps = (0..side)
            .map(|index| {
                let position = ((index as f32 + 0.5) * ratio - 0.5).max(0.0);
                let low = (position as usize).min(FRAME_SIDE - 1);

                Step {
                    low,
                    high: (low + 1).min(FRAME_SIDE - 1),
                    weight: position - low as f32,
                }
            })
            .collect();

        Self { side, steps }
    }

    /// The output side.
    pub fn side(&self) -> usize {
        self.side
    }

    /// Writes `src` resized into `out`, as floats multiplied by `gain`. `out`
    /// must hold `side * side` values.
    pub fn resize(&self, src: &Pixels, gain: f32, out: &mut [f32]) {
        for (row, step_y) in out.chunks_exact_mut(self.side).zip(&self.steps) {
            let top = &src[step_y.low * FRAME_SIDE..][..FRAME_SIDE];
            let bottom = &src[step_y.high * FRAME_SIDE..][..FRAME_SIDE];

            for (value, step_x) in row.iter_mut().zip(&self.steps) {
                let read = |line: &[u8]| {
                    f32::from(line[step_x.low]) * (1.0 - step_x.weight)
                        + f32::from(line[step_x.high]) * step_x.weight
                };

                *value = (read(top) * (1.0 - step_y.weight) + read(bottom) * step_y.weight) * gain;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A frame with one bright pixel.
    fn dot(x: usize, y: usize) -> Box<Pixels> {
        let mut frame = Box::new([0; FRAME_PIXELS]);
        frame[y * FRAME_SIDE + x] = 200;

        frame
    }

    fn applied(src: &Pixels, crop: Crop) -> Box<Pixels> {
        let mut out = Box::new([0; FRAME_PIXELS]);
        apply_crop(src, crop, &mut out);

        out
    }

    // The whole-frame crop is an exact copy.
    #[test]
    fn full_crop_copies() {
        assert_eq!(applied(&dot(3, 5), Crop::FULL), dot(3, 5));
    }

    // Golden values from the formula: a 112 x 112 crop centered at (56, 56) reads
    // source x = 50.25 at output x 100 and 100.25 at output x 200, so each value
    // is the source column it lands on.
    #[test]
    fn offset_crop_reads_its_own_part() {
        let mut src = Box::new([0; FRAME_PIXELS]);

        for (index, value) in src.iter_mut().enumerate() {
            *value = (index % FRAME_SIDE) as u8;
        }

        let out = applied(
            &src,
            Crop {
                center_x: 56.0,
                center_y: 56.0,
                width: 112.0,
                height: 112.0,
                angle_deg: 0.0,
            },
        );

        assert_eq!(out[40 * FRAME_SIDE + 100], 50);
        assert_eq!(out[40 * FRAME_SIDE + 200], 100);
    }

    // A clockwise turn of the crop shows the picture turned counter-clockwise: the
    // frame's top-right corner lands at the output's top-left, and its top-left
    // corner at the bottom-left.
    #[test]
    fn quarter_turn_is_clockwise() {
        let turned = Crop {
            angle_deg: 90.0,
            ..Crop::FULL
        };

        assert_eq!(applied(&dot(223, 0), turned)[0], 200);
        assert_eq!(applied(&dot(0, 0), turned)[223 * FRAME_SIDE], 200);
    }

    // Where the crop reaches outside the frame, the output shows the frame's mean.
    // The top half is 0 and the bottom half 200, so the mean is exactly 100.
    #[test]
    fn outside_gets_the_frame_mean() {
        let mut src = Box::new([0; FRAME_PIXELS]);
        src[112 * FRAME_SIDE..].fill(200);

        let out = applied(
            &src,
            Crop {
                width: 448.0,
                height: 448.0,
                ..Crop::FULL
            },
        );

        assert_eq!(out[0], 100);
        assert_eq!(out[150 * FRAME_SIDE + 112], 200);
    }

    // A crop half as tall stretches the frame's rows over the whole output height.
    // Golden values from the formula: output rows 0 and 223 read source rows 55.75
    // and 167.25, which round to 56 and 167.
    #[test]
    fn wide_crop_stretches_vertically() {
        let mut src = Box::new([0; FRAME_PIXELS]);

        for (index, value) in src.iter_mut().enumerate() {
            *value = (index / FRAME_SIDE) as u8;
        }

        let out = applied(
            &src,
            Crop {
                height: 112.0,
                ..Crop::FULL
            },
        );

        assert_eq!(out[5], 56);
        assert_eq!(out[223 * FRAME_SIDE + 5], 167);
    }

    // Golden values from the formula: at half size each output pixel is the mean of
    // a 2 x 2 block, and the gain scales it.
    #[test]
    fn half_size_averages_each_block() {
        let mut src = Box::new([0; FRAME_PIXELS]);
        src[0] = 10;
        src[1] = 20;
        src[FRAME_SIDE] = 30;
        src[FRAME_SIDE + 1] = 40;

        let resizer = Resizer::new(112);
        let mut out = vec![0.0; 112 * 112];
        resizer.resize(&src, 0.5, &mut out);

        assert!((out[0] - 12.5).abs() < 1e-3, "{}", out[0]);
        assert_eq!(out[1], 0.0);
    }

    // The same size changes nothing but the gain.
    #[test]
    fn full_size_is_identity() {
        let src = dot(7, 9);
        let resizer = Resizer::new(FRAME_SIDE);
        let mut out = vec![0.0; FRAME_PIXELS];
        resizer.resize(&src, 1.0, &mut out);

        assert_eq!(out[9 * FRAME_SIDE + 7], 200.0);
        assert_eq!(out.iter().filter(|value| **value != 0.0).count(), 1);
    }

    // The models' other sizes, smaller or larger than 224, must stay inside the frame.
    #[test]
    fn other_sizes_stay_in_range() {
        let src = Box::new([255; FRAME_PIXELS]);

        for side in [240, 160, 128, 96, 64] {
            let resizer = Resizer::new(side);
            let mut out = vec![0.0; side * side];
            resizer.resize(&src, 1.0, &mut out);

            assert!(
                out.iter().all(|value| (value - 255.0).abs() < 1e-2),
                "{side}"
            );
        }
    }
}
