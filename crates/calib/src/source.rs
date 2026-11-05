//! Raw data sources. The synthetic one stands in for the device while the
//! hardware is absent and in tests.

use std::collections::BTreeSet;
use std::f32::consts::TAU;

use crate::engine::{AxisKey, RawFrame};
use crate::layout::{Domain, Layout};

/// Constant offset of the synthetic gaze, so calibration has work to do.
const GAZE_BIAS: f32 = 0.08;

/// Half-width of the synthetic gaze targets; the full range is +-1.
const GAZE_SPAN: f32 = 0.6;

/// Duration of a saccade (the quick jump between fixations), in seconds.
const SACCADE_SEC: f64 = 0.06;

/// Duration of a blink, in seconds.
const BLINK_SEC: f64 = 0.15;

/// Eyelid openness at the bottom of a blink.
const BLINK_FLOOR: f32 = 0.05;

/// Produces raw frames over time.
pub trait RawSource: Send {
    /// The raw frame at time `t` (seconds). Calls must not go back in time.
    fn sample(&mut self, t: f64) -> RawFrame;

    /// Everything that became available up to time `t`, each frame with the time
    /// it belongs to. A source fed from outside overrides this, because when it's
    /// polled says nothing about when its data was captured.
    fn drain(&mut self, t: f64) -> Vec<(f64, RawFrame)> {
        vec![(t, self.sample(t))]
    }

    /// The axes this source provides right now; `None` means all of them.
    fn active(&self) -> Option<&BTreeSet<AxisKey>> {
        None
    }
}

/// A source with nothing to give, so every axis is inactive.
#[derive(Debug, Clone, Default)]
pub struct IdleSource {
    active: BTreeSet<AxisKey>,
}

impl RawSource for IdleSource {
    fn sample(&mut self, _t: f64) -> RawFrame {
        RawFrame::new()
    }

    fn drain(&mut self, _t: f64) -> Vec<(f64, RawFrame)> {
        Vec::new()
    }

    fn active(&self) -> Option<&BTreeSet<AxisKey>> {
        Some(&self.active)
    }
}

/// Small deterministic generator (splitmix64), so no dependency is needed.
#[derive(Debug, Clone)]
struct Rng(u64);

impl Rng {
    fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);

        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);

        z ^ (z >> 31)
    }

    /// Uniform in `[0, 1)`.
    fn unit(&mut self) -> f32 {
        (self.next_u64() >> 40) as f32 / (1u64 << 24) as f32
    }

    /// Uniform in `[lo, hi)`.
    fn range(&mut self, lo: f32, hi: f32) -> f32 {
        lo + (hi - lo) * self.unit()
    }
}

/// A gaze coordinate that holds a target, then jumps to a new one.
#[derive(Debug, Clone)]
struct Saccade {
    rng: Rng,
    started: bool,
    from: f32,
    to: f32,
    move_start: f64,
    next_change: f64,
}

impl Saccade {
    fn new(seed: u64) -> Self {
        Self {
            rng: Rng(seed),
            started: false,
            from: 0.0,
            to: 0.0,
            move_start: 0.0,
            next_change: 0.0,
        }
    }

    /// Position at `t` on the current jump.
    fn position(&self, t: f64) -> f32 {
        let progress = ((t - self.move_start) / SACCADE_SEC).clamp(0.0, 1.0) as f32;
        let eased = progress * progress * (3.0 - 2.0 * progress);

        self.from + (self.to - self.from) * eased
    }

    /// Advances the schedule to `t` and returns the position.
    fn at(&mut self, t: f64) -> f32 {
        if !self.started {
            self.started = true;
            self.from = self.rng.range(-GAZE_SPAN, GAZE_SPAN);
            self.to = self.from;
            self.move_start = t;
            self.next_change = t + f64::from(self.rng.range(0.3, 1.5));
        }

        // A long gap (paused source) skips the missed fixations at once.
        if t - self.next_change > 100.0 {
            self.next_change = t;
        }

        while t >= self.next_change {
            self.from = self.position(self.next_change);
            self.to = self.rng.range(-GAZE_SPAN, GAZE_SPAN);
            self.move_start = self.next_change;
            self.next_change += SACCADE_SEC + f64::from(self.rng.range(0.3, 1.5));
        }

        self.position(t)
    }
}

/// Blinks at random times, shared by all eyelids.
#[derive(Debug, Clone)]
struct Blinker {
    rng: Rng,
    started: bool,
    start: f64,
}

impl Blinker {
    /// How closed the eye is at `t`, from 0 (open) to 1 (closed).
    fn at(&mut self, t: f64) -> f32 {
        if !self.started {
            self.started = true;
            self.start = t + f64::from(self.rng.range(1.0, 3.0));
        }

        while t > self.start + BLINK_SEC {
            self.start += BLINK_SEC + f64::from(self.rng.range(1.5, 4.5));
        }

        if t < self.start {
            return 0.0;
        }

        // Triangle: close and reopen at the same speed.
        let phase = ((t - self.start) / BLINK_SEC) as f32;

        1.0 - (2.0 * phase - 1.0).abs()
    }
}

/// What drives one (item, axis) pair.
#[derive(Debug, Clone)]
enum Channel {
    /// Index into the saccade list; both sides of an item share it.
    Gaze(usize),

    /// Slow sines around `base`.
    Wander {
        base: f32,
        amplitude: f32,
        freqs: [f32; 2],
        phases: [f32; 2],
    },

    /// Eyelid: slow motion around 0.7 with shared blinks.
    Eyelid { phase: f32 },
}

/// Where one output sample goes and how it is made.
#[derive(Debug, Clone)]
struct Entry {
    item: String,
    side: String,
    axis: String,
    domain: Domain,
    channel: Channel,

    /// Fixed per-side deviation, so the sides are close but not equal.
    offset: f32,
}

/// Deterministic fake eye and jaw data for every axis of a layout.
///
/// Centerable signed axes look like gaze (fixations and saccades) with a
/// center bias and a too-small range, so calibration visibly helps; other
/// signed axes wander slowly; unit axes of two-sided items blink.
#[derive(Debug, Clone)]
pub struct SynthSource {
    entries: Vec<Entry>,
    saccades: Vec<Saccade>,
    blinker: Blinker,
    noise: Rng,
}

impl SynthSource {
    /// Builds a source for `layout`; the same `seed` gives the same data.
    pub fn new(layout: &Layout, seed: u64) -> Self {
        let mut master = Rng(seed);
        let mut entries = Vec::new();
        let mut saccades = Vec::new();

        for item in layout.items() {
            // One saccade generator per centerable signed axis of the item.
            let gaze_base = saccades.len();
            let mut gaze_axes = Vec::new();

            for axis in &item.axes {
                if axis.domain == Domain::Signed && axis.centerable {
                    gaze_axes.push(axis.id.as_str());
                    saccades.push(Saccade::new(master.next_u64()));
                }
            }

            let two_sided = item.sides.len() == 2;

            for axis in &item.axes {
                let channel = if let Some(i) = gaze_axes.iter().position(|id| *id == axis.id) {
                    Channel::Gaze(gaze_base + i)
                } else if axis.domain == Domain::Unit && two_sided {
                    Channel::Eyelid {
                        phase: master.range(0.0, TAU),
                    }
                } else {
                    let (base, amplitude) = match axis.domain {
                        Domain::Unit => (0.3, 0.2),
                        Domain::Signed => (0.0, 0.4),
                    };

                    Channel::Wander {
                        base,
                        amplitude,
                        freqs: [master.range(0.1, 0.3), master.range(0.3, 0.7)],
                        phases: [master.range(0.0, TAU), master.range(0.0, TAU)],
                    }
                };

                // The sides share a channel, so each side only gets an offset.
                for side in &item.sides {
                    entries.push(Entry {
                        item: item.id.clone(),
                        side: side.id.clone(),
                        axis: axis.id.clone(),
                        domain: axis.domain,
                        channel: channel.clone(),
                        offset: master.range(-0.02, 0.02),
                    });
                }
            }
        }

        Self {
            entries,
            saccades,
            blinker: Blinker {
                rng: Rng(master.next_u64()),
                started: false,
                start: 0.0,
            },
            noise: Rng(master.next_u64()),
        }
    }
}

impl RawSource for SynthSource {
    fn sample(&mut self, t: f64) -> RawFrame {
        // Shared state moves once per call, not once per entry.
        let gaze: Vec<f32> = self.saccades.iter_mut().map(|s| s.at(t)).collect();
        let blink = self.blinker.at(t);
        let tf = t as f32;

        let mut frame = RawFrame::new();

        for entry in &self.entries {
            let noise = self.noise.range(-0.01, 0.01);

            let value = match &entry.channel {
                Channel::Gaze(i) => gaze[*i] + GAZE_BIAS,
                Channel::Wander {
                    base,
                    amplitude,
                    freqs,
                    phases,
                } => {
                    let wave = (TAU * freqs[0] * tf + phases[0]).sin()
                        + 0.5 * (TAU * freqs[1] * tf + phases[1]).sin();

                    base + amplitude * wave / 1.5
                }
                Channel::Eyelid { phase } => {
                    let open = 0.7 + 0.08 * (TAU * 0.2 * tf + phase).sin();

                    open + (BLINK_FLOOR - open) * blink
                }
            } + entry.offset
                + noise;

            let (lo, hi) = entry.domain.range();

            frame.set(&entry.item, &entry.side, &entry.axis, value.clamp(lo, hi));
        }

        frame
    }
}
