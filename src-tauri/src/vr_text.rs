//! Text for the headset.
//!
//! The frontend has the messages, the user's language and the fonts, so it draws each
//! text and sends the picture with the command that shows it
//! (`src/lib/calibration/vr-text.ts`). A picture is a mask, one opacity byte per pixel;
//! its color is picked here, with the rest of the headset's look.

use std::time::{Duration, Instant};

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64;
use serde::Deserialize;
use vr::Image;
use vr::image;

/// The largest text picture taken, in pixels. A line across the view takes about 1100;
/// SteamVR has a limit for uploads that it doesn't name, and this stays well below it.
const MAX_WIDTH_PX: u32 = 2048;
const MAX_HEIGHT_PX: u32 = 256;

/// The widest a text may be in the headset, in degrees.
const MAX_WIDTH_DEG: f32 = 90.0;

/// How long a text takes to fade in and to fade out. What replaces a text comes in once
/// that has gone, so the two together stay within `MIN_READ_SEC` of the calibration jobs:
/// a card is there to read before it can be confirmed.
pub const FADE_IN: Duration = Duration::from_millis(300);
pub const FADE_OUT: Duration = Duration::from_millis(200);

/// The most lines a card may have below its title, which bounds what a set-up uploads.
pub const MAX_CARD_LINES: usize = 6;

/// One line of text as the frontend sends it.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct TextPayload {
    width: u32,
    height: u32,

    /// How wide the picture is in the headset.
    width_deg: f32,

    /// The opacity of each pixel, rows top to bottom, in base64.
    mask: String,
}

/// One line of text, drawn and checked.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(try_from = "TextPayload")]
pub struct Text {
    width: u32,
    height: u32,
    mask: Vec<u8>,
    width_deg: f32,
}

impl TryFrom<TextPayload> for Text {
    type Error = String;

    fn try_from(payload: TextPayload) -> Result<Self, String> {
        let TextPayload {
            width,
            height,
            width_deg,
            mask,
        } = payload;

        if !(1..=MAX_WIDTH_PX).contains(&width) || !(1..=MAX_HEIGHT_PX).contains(&height) {
            return Err(format!("a text can't be {width} by {height} pixels"));
        }
        if !(width_deg > 0.0 && width_deg <= MAX_WIDTH_DEG) {
            return Err(format!("a text can't be {width_deg} degrees wide"));
        }

        let mask = BASE64
            .decode(mask)
            .map_err(|error| format!("a text's picture is broken: {error}"))?;
        if mask.len() != width as usize * height as usize {
            return Err("a text's picture doesn't fill its size".to_owned());
        }

        Ok(Self {
            width,
            height,
            mask,
            width_deg,
        })
    }
}

impl Text {
    /// The picture in `color`.
    pub fn image(&self, color: [u8; 3]) -> Image {
        image::mask(self.width, self.height, &self.mask, color).expect("checked when received")
    }

    pub fn width_deg(&self) -> f32 {
        self.width_deg
    }

    pub fn height_deg(&self) -> f32 {
        self.width_deg * self.height as f32 / self.width as f32
    }
}

/// What a step of a guided calibration asks for.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CardText {
    pub title: Text,
    pub lines: Vec<Text>,
}

/// Everything a guided calibration says: a card per step, and the line under each that
/// says how to go on.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GuideText {
    pub cards: Vec<CardText>,
    pub prompt: Text,
}

/// The pitch of the middle of each row, for rows stacked from the top around `center`.
/// Each row is its height and the gap above it; the first one's gap doesn't count.
pub fn stack(rows: &[(f32, f32)], center: f32) -> Vec<f32> {
    let gap_of = |index: usize, gap: f32| if index == 0 { 0.0 } else { gap };
    let total: f32 = rows
        .iter()
        .enumerate()
        .map(|(index, &(height, gap))| height + gap_of(index, gap))
        .sum();

    let mut top = center + total / 2.0;

    rows.iter()
        .enumerate()
        .map(|(index, &(height, gap))| {
            top -= gap_of(index, gap);
            let middle = top - height / 2.0;
            top -= height;

            middle
        })
        .collect()
}

/// A text's overlay and its place, in the middle of the view from side to side.
#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    pub id: String,
    pub pitch_deg: f32,
    pub width_deg: f32,
}

/// The texts in the headset, each fading in when it comes and out when it goes.
#[derive(Debug, Default)]
pub struct Texts {
    fades: Vec<Fade>,
}

/// One text on its way in or out, or there.
#[derive(Debug)]
struct Fade {
    row: Row,
    from: f32,
    to: f32,
    start: Instant,

    /// Drawn at its end, so there is nothing left to do until it changes.
    settled: bool,
}

impl Fade {
    fn end(&self) -> Instant {
        self.start + if self.to > 0.0 { FADE_IN } else { FADE_OUT }
    }

    /// How opaque the text is at `now`: fast at first and slow at the end, as the app's
    /// own motion is.
    fn alpha(&self, now: Instant) -> f32 {
        if now >= self.end() {
            return self.to;
        }

        let time = (self.end() - self.start).as_secs_f32();
        let share = now.saturating_duration_since(self.start).as_secs_f32() / time;
        let eased = 1.0 - (1.0 - share).powi(3);

        self.from + (self.to - self.from) * eased
    }
}

impl Texts {
    /// Changes what shows to `rows` from `now` on: texts not among them fade out, and new
    /// ones fade in after `wait`.
    pub fn change(&mut self, rows: &[Row], now: Instant, wait: Duration) {
        for fade in &mut self.fades {
            if fade.to > 0.0 && !rows.contains(&fade.row) {
                fade.from = fade.alpha(now);
                fade.to = 0.0;
                fade.start = now;
                fade.settled = false;
            }
        }

        for row in rows {
            let there = |fade: &Fade| fade.to > 0.0 && fade.row == *row;
            if self.fades.iter().any(there) {
                continue;
            }

            // An overlay shows once, so one still on its way out turns around.
            let from = match self.fades.iter().position(|fade| fade.row.id == row.id) {
                Some(index) => self.fades.remove(index).alpha(now),
                None => 0.0,
            };

            self.fades.push(Fade {
                row: row.clone(),
                from,
                to: 1.0,
                start: now + wait,
                settled: false,
            });
        }
    }

    /// Hands each text that changes to `put` with how opaque it is at `now`, or `None` once
    /// it is gone. One that `put` fails on is handed over again the next time; the first
    /// error is returned.
    pub fn draw<E>(
        &mut self,
        now: Instant,
        mut put: impl FnMut(&Row, Option<f32>) -> Result<(), E>,
    ) -> Result<(), E> {
        let mut result = Ok(());

        self.fades.retain_mut(|fade| {
            let alpha = fade.alpha(now);
            let over = now >= fade.end();
            let gone = over && fade.to == 0.0;

            // Not its turn yet, or nothing new.
            if fade.settled || (alpha == 0.0 && !gone) {
                return true;
            }

            match put(&fade.row, (!gone).then_some(alpha)) {
                Ok(()) => {
                    fade.settled = over;
                    !gone
                }
                Err(error) => {
                    if result.is_ok() {
                        result = Err(error);
                    }
                    true
                }
            }
        });

        result
    }

    /// Whether any text is still on its way.
    pub fn moving(&self) -> bool {
        self.fades.iter().any(|fade| !fade.settled)
    }
}
