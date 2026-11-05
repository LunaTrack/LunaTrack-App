//! Turns a camera frame into what a model reads.
//!
//! The user turns and zooms each camera in the Tracking page, and the model sees
//! exactly what that page shows, so [`apply_view`] uses the same transform as
//! `FramePainter.paint` in `src/lib/render.ts`.

use crate::frames::{FRAME_SIDE, Pixels};

/// How a camera is shown on this PC.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct View {
    /// Clockwise, 0 to 359.
    pub rotation_deg: i32,
    /// 100 is one frame pixel per output pixel.
    pub zoom_percent: i32,
    /// Fills what the turned or shrunk frame leaves empty.
    pub pad_luma: u8,
}

impl View {
    /// The frame as it is.
    pub const PLAIN: Self = Self {
        rotation_deg: 0,
        zoom_percent: 100,
        pad_luma: 0,
    };

    /// Whether this view shows the frame as it is. The pad can't show then.
    pub fn is_plain(self) -> bool {
        self.rotation_deg == 0 && self.zoom_percent == 100
    }
}

/// Draws `src` into `out` through `view`.
///
/// The forward transform turns a point about the center, clockwise, and scales
/// it. Each output pixel center goes through the inverse to find where to read.
/// Output pixels that land outside the frame get the pad.
pub fn apply_view(src: &Pixels, view: View, out: &mut Pixels) {
    if view.is_plain() {
        out.copy_from_slice(src);

        return;
    }

    let side = FRAME_SIDE as f32;
    let center = side / 2.0;

    let angle = (view.rotation_deg as f32).to_radians();
    let (sin, cos) = angle.sin_cos();

    // A zoom of 0 can't come from the settings, which clamp it, but it mustn't
    // divide by zero here either.
    let scale = 100.0 / (view.zoom_percent.max(1) as f32);

    for (y, row) in out.as_chunks_mut::<FRAME_SIDE>().0.iter_mut().enumerate() {
        let dy = y as f32 + 0.5 - center;

        for (x, pixel) in row.iter_mut().enumerate() {
            let dx = x as f32 + 0.5 - center;

            // The rotation's inverse is the same rotation with the sign of sin flipped.
            let source_x = (dx * cos + dy * sin) * scale + center;
            let source_y = (dy * cos - dx * sin) * scale + center;

            *pixel = if (0.0..side).contains(&source_x) && (0.0..side).contains(&source_y) {
                sample_bilinear(src, source_x - 0.5, source_y - 0.5)
            } else {
                view.pad_luma
            };
        }
    }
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
    use crate::frames::FRAME_PIXELS;

    /// A frame with one bright pixel.
    fn dot(x: usize, y: usize) -> Box<Pixels> {
        let mut frame = Box::new([0; FRAME_PIXELS]);
        frame[y * FRAME_SIDE + x] = 200;

        frame
    }

    fn view(rotation_deg: i32, zoom_percent: i32) -> View {
        View {
            rotation_deg,
            zoom_percent,
            pad_luma: 9,
        }
    }

    fn applied(src: &Pixels, view: View) -> Box<Pixels> {
        let mut out = Box::new([0; FRAME_PIXELS]);
        apply_view(src, view, &mut out);

        out
    }

    // The plain view is an exact copy, and the pad never shows.
    #[test]
    fn plain_view_copies() {
        assert_eq!(applied(&dot(3, 5), view(0, 100)), dot(3, 5));
    }

    // Golden values from the forward formula: a clockwise quarter turn takes the
    // top-left corner to the top-right, which is what the canvas shows.
    #[test]
    fn quarter_turn_is_clockwise() {
        assert_eq!(applied(&dot(0, 0), view(90, 100))[FRAME_SIDE - 1], 200);
    }

    // A half turn sends a point through the center to the opposite corner.
    #[test]
    fn half_turn_mirrors_through_the_center() {
        let out = applied(&dot(10, 20), view(180, 100));
        let (x, y) = (FRAME_SIDE - 1 - 10, FRAME_SIDE - 1 - 20);

        assert_eq!(out[y * FRAME_SIDE + x], 200);
    }

    // Double zoom keeps the center fixed and moves a point twice as far from it.
    // (100, 112) is 12 left of center, so it lands near 24 left of center.
    #[test]
    fn zoom_scales_about_the_center() {
        let mut src = Box::new([0; FRAME_PIXELS]);
        src[100 + 112 * FRAME_SIDE..][..1].fill(200);

        let out = applied(&src, view(0, 200));
        let bright = out
            .iter()
            .enumerate()
            .max_by_key(|&(_, value)| *value)
            .map(|(index, _)| index % FRAME_SIDE)
            .unwrap_or(0);

        assert!((88..=89).contains(&bright), "{bright}");
    }

    // Half zoom leaves a border, and that shows the pad color.
    #[test]
    fn shrinking_shows_the_pad_outside_the_frame() {
        let src = Box::new([100; FRAME_PIXELS]);
        let out = applied(&src, view(0, 50));

        assert_eq!(out[0], 9);
        assert_eq!(out[112 * FRAME_SIDE + 112], 100);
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

    // The sizes NEXT uses don't divide 224 evenly, and must stay inside the frame.
    #[test]
    fn other_sizes_stay_in_range() {
        let src = Box::new([255; FRAME_PIXELS]);

        for side in [160, 128, 96, 64] {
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
