//! The dot calibration's choreography, as a function of time.
//!
//! For each point the dot glides from the last point (Move) while a ring around it
//! starts shrinking. The ring keeps shrinking after the dot has arrived (Close),
//! giving the eye time to settle, and once it has closed onto the dot the samples
//! are taken (Capture). Then the next point.
//!
//! Everything here is pure, so the thread that draws and the job that collects
//! samples both ask [`Sequence::frame`] where things are at a given time.

use crate::geometry::Angles;

/// The frame rate [`Timing::glide_factor`] is counted at.
pub const GLIDE_RATE_HZ: f32 = 90.0;

/// How each point is timed, in seconds. Estimates until tried on people.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Timing {
    /// The glide. The ring shrinks through it and on through `close_s`.
    pub move_s: f32,

    /// The ring's shrinking after the glide.
    pub close_s: f32,

    /// Samples are taken, with the ring closed.
    pub capture_s: f32,

    /// The glide's step: each frame at [`GLIDE_RATE_HZ`], the dot covers this share
    /// of what is left, `current += (target − current) · factor`. Fast at first,
    /// slow at the end.
    pub glide_factor: f32,

    /// The same for the end of the trail behind the dot. Smaller than
    /// `glide_factor`, so the tail falls behind while the dot rushes ahead and
    /// catches up after it stops: the trail grows, then shrinks away.
    pub trail_factor: f32,
}

impl Default for Timing {
    fn default() -> Self {
        Self {
            move_s: 0.5,
            close_s: 1.2,
            capture_s: 0.8,

            // 0.5 s in, 0.3% of the way is left: 0.17° of the grid's longest jump (53°).
            glide_factor: 0.12,

            // About 1 s after the dot sets off, the trail is a degree long.
            trail_factor: 0.05,
        }
    }
}

impl Timing {
    /// One point's whole time.
    pub fn step_s(&self) -> f32 {
        self.move_s + self.close_s + self.capture_s
    }

    /// The share of the way the glide has covered `t` seconds in.
    ///
    /// The same as stepping `current += (target − current) · factor` at
    /// [`GLIDE_RATE_HZ`], worked out for any `t`, so a late or dropped frame doesn't
    /// slow the dot down.
    pub fn glide_share(&self, t: f32) -> f32 {
        share_after(self.glide_factor, t)
    }

    /// [`Self::glide_share`] for the trail's end.
    pub fn trail_share(&self, t: f32) -> f32 {
        share_after(self.trail_factor, t)
    }
}

/// The share of the way `current += (target − current) · factor`, stepped at
/// [`GLIDE_RATE_HZ`], covers in `t` seconds.
fn share_after(factor: f32, t: f32) -> f32 {
    let factor = factor.clamp(0.0, 1.0);

    if t <= 0.0 {
        0.0
    } else if factor >= 1.0 {
        1.0
    } else {
        1.0 - (1.0 - factor).powf(t * GLIDE_RATE_HZ)
    }
}

/// Sizes, in degrees across.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Look {
    pub dot_deg: f32,

    /// The ring's size when it appears; it ends at the dot's.
    pub ring_start_deg: f32,
}

impl Default for Look {
    fn default() -> Self {
        Self {
            dot_deg: 1.5,
            ring_start_deg: 7.0,
        }
    }
}

/// Where a point is in its choreography.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    /// The dot glides to the point; the ring is already shrinking around it.
    Move,

    /// The dot is there and the ring shrinks onto it.
    Close,

    /// The ring has closed: samples are taken now.
    Capture,

    /// Every point is done; the dot rests on the last one.
    Done,
}

/// What to draw at one moment.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Frame {
    /// The point being shown, counted from 0.
    pub index: usize,
    pub phase: Phase,

    /// Where the dot is.
    pub at: Angles,

    /// Where the trail behind the dot ends; at the dot when it has none.
    pub tail: Angles,

    /// The ring's size, while there is one. It is centered on the dot.
    pub ring_deg: Option<f32>,

    /// How far the phase has run, from 0 to 1.
    pub progress: f32,
}

/// The points to show and how.
#[derive(Debug, Clone, PartialEq)]
pub struct Sequence {
    points: Vec<Angles>,

    /// Where the dot comes from to the first point.
    start: Angles,
    pub timing: Timing,
    pub look: Look,
}

impl Sequence {
    /// The dot starts at `start` and visits `points` in order.
    pub fn new(points: Vec<Angles>, start: Angles, timing: Timing, look: Look) -> Self {
        Self {
            points,
            start,
            timing,
            look,
        }
    }

    pub fn points(&self) -> &[Angles] {
        &self.points
    }

    /// The whole sequence's time, in seconds.
    pub fn duration_s(&self) -> f32 {
        self.points.len() as f32 * self.timing.step_s()
    }

    /// What to draw `t` seconds after the start.
    pub fn frame(&self, t: f32) -> Frame {
        let Some(&last) = self.points.last() else {
            return Frame {
                index: 0,
                phase: Phase::Done,
                at: self.start,
                tail: self.start,
                ring_deg: None,
                progress: 1.0,
            };
        };

        let step = self.timing.step_s();
        let t = if t.is_finite() { t.max(0.0) } else { 0.0 };
        let index = (t / step) as usize;

        if index >= self.points.len() {
            return Frame {
                index: self.points.len() - 1,
                phase: Phase::Done,
                at: last,
                tail: last,
                ring_deg: None,
                progress: 1.0,
            };
        }

        let to = self.points[index];
        let from = index.checked_sub(1).map_or(self.start, |k| self.points[k]);
        let Timing {
            move_s,
            close_s,
            capture_s,
            ..
        } = self.timing;
        let local = t - index as f32 * step;

        // The glide never quite ends, so the dot keeps closing the last hundredth
        // of a degree after Move instead of jumping onto the point.
        let at = glide(from, to, self.timing.glide_share(local));
        let tail = glide(from, to, self.timing.trail_share(local));

        let shrink_s = move_s + close_s;
        if local < shrink_s {
            let Look {
                dot_deg,
                ring_start_deg,
            } = self.look;
            let ring = ring_start_deg + (dot_deg - ring_start_deg) * share(local, shrink_s);
            let (phase, progress) = if local < move_s {
                (Phase::Move, share(local, move_s))
            } else {
                (Phase::Close, share(local - move_s, close_s))
            };

            Frame {
                index,
                phase,
                at,
                tail,
                ring_deg: Some(ring),
                progress,
            }
        } else {
            Frame {
                index,
                phase: Phase::Capture,
                at,
                tail,
                ring_deg: None,
                progress: share(local - shrink_s, capture_s),
            }
        }
    }
}

/// `elapsed` as a share of `length`, from 0 to 1.
fn share(elapsed: f32, length: f32) -> f32 {
    if length > 0.0 {
        (elapsed / length).clamp(0.0, 1.0)
    } else {
        1.0
    }
}

/// The point `share` of the way from `from` to `to`.
fn glide(from: Angles, to: Angles, share: f32) -> Angles {
    Angles::new(
        from.yaw_deg + (to.yaw_deg - from.yaw_deg) * share,
        from.pitch_deg + (to.pitch_deg - from.pitch_deg) * share,
    )
}

/// The guided look-around: the dot spirals out from the middle, circles at full
/// reach, and spirals back in, so the eye covers its whole range evenly.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Sweep {
    /// How far the circle reaches, to the side and up and down.
    pub reach: Angles,

    pub duration_s: f32,

    /// One turn of the circle. Slow enough for the eye to follow smoothly.
    pub turn_s: f32,

    /// The spiral out at the start and back in at the end.
    pub ramp_s: f32,

    /// How far behind the dot the trail ends.
    pub trail_lag_s: f32,
}

impl Sweep {
    /// A sweep of `duration_s` reaching `reach`, with the default pace.
    pub fn new(reach: Angles, duration_s: f32) -> Self {
        let duration_s = if duration_s.is_finite() {
            duration_s.max(0.0)
        } else {
            0.0
        };

        Self {
            reach,
            duration_s,
            // About 25°/s at a 30° reach, which the eye follows without jumps.
            turn_s: 6.0,
            ramp_s: (duration_s * 0.2).min(4.0),
            trail_lag_s: 0.15,
        }
    }

    /// Where the dot is `t` seconds in; the middle before the start and after the end.
    pub fn at(&self, t: f32) -> Angles {
        let t = if t.is_finite() {
            t.clamp(0.0, self.duration_s)
        } else {
            0.0
        };
        let radius = share(t, self.ramp_s).min(share(self.duration_s - t, self.ramp_s));
        let angle = std::f32::consts::TAU * t / self.turn_s.max(0.1);

        Angles::new(
            self.reach.yaw_deg * radius * angle.cos(),
            self.reach.pitch_deg * radius * angle.sin(),
        )
    }

    /// What to draw `t` seconds after the start.
    pub fn frame(&self, t: f32) -> Frame {
        let done = t.is_nan() || t >= self.duration_s;

        Frame {
            index: 0,
            phase: if done { Phase::Done } else { Phase::Capture },
            at: self.at(t),
            tail: self.at(t - self.trail_lag_s),
            ring_deg: None,
            progress: share(t, self.duration_s),
        }
    }
}
