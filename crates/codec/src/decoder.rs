//! Loss-tolerant bit-serial stream decoder.

use std::fmt;

use crate::model::{
    DELIMITER_FIRST_WORD, DELIMITER_SECOND_WORD, ESCAPE_BITS, ESCAPE_MIN, FRAME_PIXELS, K,
    MAX_ZIGZAG, Q_THRESH, SYNC_ZERO_RUN, predict, reconstruct_pixel, unzigzag,
};

/// Number of bits after the nine leading zeros of an escape word.
const ESCAPE_VALUE_BITS: u8 = (ESCAPE_BITS - Q_THRESH) as u8;

/// Fewest bits a frame can take: one codeword of `K + 1` bits per pixel (a
/// codeword is at least its terminating one) plus the delimiter.
const MIN_FRAME_BITS: u64 = FRAME_PIXELS as u64 * (K as u64 + 1) + 2 * ESCAPE_BITS as u64;

/// Number of recent decoded frame lengths the loss estimate looks at.
const RECENT_FRAMES: usize = 8;

/// One decoded 224x224 8-bit grayscale frame, row-major.
#[derive(Clone, PartialEq, Eq)]
pub struct Frame {
    /// Reconstructed pixels, row-major.
    pub pixels: Box<[u8; FRAME_PIXELS]>,
}

impl fmt::Debug for Frame {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Frame")
            .field("width", &crate::FRAME_SIZE)
            .field("height", &crate::FRAME_SIZE)
            .finish_non_exhaustive()
    }
}

/// Why a frame was thrown away.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DiscardReason {
    /// Chunks were lost while the frame was in progress.
    Loss,

    /// More than [`FRAME_PIXELS`] codewords before a delimiter.
    TooManyPixels,

    /// A delimiter arrived before the frame was complete.
    EarlyDelimiter,

    /// The first delimiter word was not followed by the second.
    BadDelimiter,

    /// An escape word carried a value that no encoder produces.
    BadEscape,

    /// The FPGA saw a sensor line of the wrong length in this frame and ended
    /// it with the long delimiter, so its content is shifted or stale.
    SensorLine,
}

/// What the decoder reports for the stream, in stream order.
#[derive(Debug, PartialEq, Eq)]
pub enum DecodeEvent {
    /// A complete frame.
    Frame(Frame),

    /// One or more frames were dropped.
    ///
    /// A discard that starts a hunt is reported when the hunt ends at the next
    /// delimiter, so that it can account for everything skipped on the way.
    Discarded {
        /// Why the first frame was dropped.
        reason: DiscardReason,

        /// Estimated number of frames lost by this discard, at least 1.
        frames: u32,
    },
}

/// A discard that waits for the end of the hunt to be reported.
#[derive(Clone, Copy, Debug)]
struct PendingDiscard {
    /// Why the hunt started.
    reason: DiscardReason,

    /// Stream bits destroyed so far: the part of the frame already consumed,
    /// the bits of any gap and every bit skipped while hunting.
    span_bits: u64,

    /// The part of `span_bits` that was never received (the gaps).
    lost_bits: u64,
}

/// Position inside the bit-level grammar.
#[derive(Clone, Copy, Debug)]
enum State {
    /// Looking for a delimiter after a loss or malformed frame.
    Hunt,

    /// Counting the leading zeros of a codeword.
    Unary { zeros: u32 },

    /// Reading the remainder bits after the terminating one. Only entered when
    /// `K > 0`; with `K == 0` a codeword ends at its one, so this state is
    /// unreachable.
    Remainder {
        quotient: u32,
        bits: u32,
        value: u32,
    },

    /// Reading the seven value bits after nine leading zeros.
    Escape { bits: u8, value: u32 },

    /// Reading the second delimiter word.
    DelimiterTail { bits: u32, value: u32 },

    /// Reading the third word of the long delimiter (`0x0000 0x0000 0x0001`)
    /// that ends a frame the FPGA flagged bad.
    BadFrameTail { bits: u32, value: u32 },
}

/// Decodes one camera's bit stream chunk by chunk.
///
/// The decoder is bit-serial and keeps its state between chunks, so chunk
/// boundaries (halfword aligned) and frame boundaries (arbitrary bit offset)
/// are independent. A loss or a malformed frame discards the frame in progress
/// and the decoder hunts for the next delimiter. The discard is reported once,
/// when the hunt ends, with an estimate of how many frames it swallowed.
pub struct StreamDecoder {
    state: State,

    /// Reconstruction of the frame in progress.
    frame: Box<[u8; FRAME_PIXELS]>,

    /// Pixels decoded into `frame` so far.
    pos: usize,

    /// Bits of the current frame consumed so far, delimiter included.
    frame_bits: u64,

    /// Consecutive zero bits ending at the last consumed bit.
    zero_run: u32,

    /// The discard reported at the end of the current hunt. `Some` exactly
    /// while hunting.
    pending: Option<PendingDiscard>,

    /// Bit lengths (delimiter included) of the last decoded frames, as a ring.
    recent_bits: [u64; RECENT_FRAMES],

    /// Frames decoded so far, saturating at `RECENT_FRAMES`: how many entries
    /// of `recent_bits` are valid. 0 until the first frame decodes.
    recent_len: usize,

    /// Ring slot the next decoded frame length goes into.
    recent_next: usize,
}

impl fmt::Debug for StreamDecoder {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("StreamDecoder")
            .field("state", &self.state)
            .field("pos", &self.pos)
            .finish_non_exhaustive()
    }
}

impl Default for StreamDecoder {
    fn default() -> Self {
        Self::new()
    }
}

impl StreamDecoder {
    /// Creates a decoder synced at a frame start (as after an epoch start).
    pub fn new() -> Self {
        Self {
            state: State::Unary { zeros: 0 },
            frame: Box::new([0u8; FRAME_PIXELS]),
            pos: 0,
            frame_bits: 0,
            zero_run: 0,
            pending: None,
            recent_bits: [0; RECENT_FRAMES],
            recent_len: 0,
            recent_next: 0,
        }
    }

    /// Epoch start: drops the frame in progress and any pending discard, and
    /// syncs at a frame start.
    ///
    /// The recent frame lengths are kept: the cameras and their content scale
    /// are the same in the next epoch.
    pub fn reset(&mut self) {
        self.start_frame();
        self.zero_run = 0;
        self.pending = None;
    }

    /// True while hunting for a delimiter after a loss or malformed frame.
    pub fn is_hunting(&self) -> bool {
        matches!(self.state, State::Hunt)
    }

    /// `lost_bits` stream bits are missing before the next pushed chunk.
    ///
    /// Nothing is emitted now. The decoder starts hunting, or keeps hunting
    /// with a longer span to account for. The discard is reported once, as
    /// [`DiscardReason::Loss`], when the hunt ends at the next delimiter. A gap
    /// always destroys at least the frame after the last delimiter, so even a
    /// gap at a frame start is reported as at least one frame.
    pub fn mark_loss(&mut self, lost_bits: u64) {
        match self.pending.as_mut() {
            // Already hunting: the gap adds to what is being skipped.
            Some(pending) => {
                pending.span_bits = pending.span_bits.saturating_add(lost_bits);
                pending.lost_bits = pending.lost_bits.saturating_add(lost_bits);
            }

            // The part of the frame already consumed is destroyed with the gap.
            None => {
                self.pending = Some(PendingDiscard {
                    reason: DiscardReason::Loss,
                    span_bits: self.frame_bits.saturating_add(lost_bits),
                    lost_bits,
                });
            }
        }

        // The missing bits break any zero run being counted.
        self.state = State::Hunt;
        self.zero_run = 0;
    }

    /// Feeds one chunk and appends the resulting events in stream order.
    ///
    /// The chunk is a sequence of little-endian halfwords, consumed bit 15
    /// first. A trailing odd byte, which a real chunk never has, is ignored.
    pub fn push_chunk(&mut self, chunk: &[u8], events: &mut Vec<DecodeEvent>) {
        let (pairs, _) = chunk.as_chunks::<2>();

        for &pair in pairs {
            let half = u16::from_le_bytes(pair);

            for shift in (0..16).rev() {
                self.push_bit(u32::from(half >> shift) & 1, events);
            }
        }
    }

    /// Syncs at a frame start.
    fn start_frame(&mut self) {
        self.state = State::Unary { zeros: 0 };
        self.pos = 0;
        self.frame_bits = 0;
    }

    /// Drops the frame in progress and hunts. The discard is reported when the
    /// hunt ends; the bits of the frame consumed so far start its span.
    fn discard(&mut self, reason: DiscardReason) {
        self.pending = Some(PendingDiscard {
            reason,
            span_bits: self.frame_bits,
            lost_bits: 0,
        });
        self.state = State::Hunt;

        // The zeros of the malformed frame must not count toward a sync, or a
        // corrupted `0x0000, 0x0000` would resync in the middle of a frame.
        self.zero_run = 0;
    }

    /// Ends a hunt at a delimiter: reports the pending discard and syncs.
    fn resync(&mut self, events: &mut Vec<DecodeEvent>) {
        if let Some(pending) = self.pending.take() {
            events.push(DecodeEvent::Discarded {
                reason: pending.reason,
                frames: self.estimate_frames(pending.span_bits, pending.lost_bits),
            });
        }

        self.start_frame();
    }
    /// Estimates how many frames a discard destroyed, at least 1.
    ///
    /// The span is divided by the longest of the last 8 decoded frames, so the
    /// estimate errs low. This is deliberate: the frame estimate must never
    /// trigger a restart on its own from one isolated loss, and underestimating
    /// heavy loss is acceptable because the chunk-loss ratio rule covers it.
    /// Before the first decoded frame there is no length to compare with, so
    /// the estimate is 1.
    ///
    /// The longest recent frame can be much shorter than the frame that was hit
    /// (the first noisy frame after smooth ones), so the estimate is also
    /// capped by what the gap can hold: no frame has fewer than
    /// [`MIN_FRAME_BITS`] bits, so `lost_bits` cannot swallow more than
    /// `lost_bits / MIN_FRAME_BITS` frames beyond the one it starts in. A single
    /// lost chunk is therefore always one frame.
    fn estimate_frames(&self, span_bits: u64, lost_bits: u64) -> u32 {
        let longest = self.recent_bits[..self.recent_len].iter().copied().max();

        let Some(longest) = longest.filter(|&bits| bits > 0) else {
            return 1;
        };

        let by_length = (span_bits as f64 / longest as f64).round() as u32;
        let by_gap = (lost_bits / MIN_FRAME_BITS).saturating_add(1);

        by_length
            .min(u32::try_from(by_gap).unwrap_or(u32::MAX))
            .max(1)
    }

    /// Remembers the length of a decoded frame, dropping the oldest of 8.
    fn record_frame_length(&mut self, bits: u64) {
        self.recent_bits[self.recent_next] = bits;
        self.recent_next = (self.recent_next + 1) % RECENT_FRAMES;
        self.recent_len = (self.recent_len + 1).min(RECENT_FRAMES);
    }
    /// Consumes one bit.
    fn push_bit(&mut self, bit: u32, events: &mut Vec<DecodeEvent>) {
        // The run is tracked outside the grammar so that a failure can enter
        // hunting with the exact number of zeros already seen.
        let zeros_before = self.zero_run;
        self.zero_run = if bit == 0 {
            zeros_before.saturating_add(1)
        } else {
            0
        };

        if let State::Hunt = self.state {
            // Every skipped bit belongs to the span being discarded.
            if let Some(pending) = self.pending.as_mut() {
                pending.span_bits = pending.span_bits.saturating_add(1);
            }

            // A one after a long zero run is the end of a delimiter.
            if bit == 1 && zeros_before >= SYNC_ZERO_RUN {
                self.resync(events);
            }
            return;
        }

        self.frame_bits += 1;

        match self.state {
            State::Hunt => {}

            State::Unary { zeros } => {
                if bit == 1 {
                    // With K == 0 the zero count is the whole zigzag value, so no
                    // remainder bits follow the one.
                    if K == 0 {
                        self.finish_pixel(zeros);
                    } else {
                        self.state = State::Remainder {
                            quotient: zeros,
                            bits: 0,
                            value: 0,
                        };
                    }
                } else if zeros + 1 == Q_THRESH {
                    self.state = State::Escape { bits: 0, value: 0 };
                } else {
                    self.state = State::Unary { zeros: zeros + 1 };
                }
            }

            State::Remainder {
                quotient,
                bits,
                value,
            } => {
                let value = (value << 1) | bit;

                if bits + 1 == K {
                    self.finish_pixel((quotient << K) | value);
                } else {
                    self.state = State::Remainder {
                        quotient,
                        bits: bits + 1,
                        value,
                    };
                }
            }

            State::Escape { bits, value } => {
                let value = (value << 1) | bit;

                if bits + 1 < ESCAPE_VALUE_BITS {
                    self.state = State::Escape {
                        bits: bits + 1,
                        value,
                    };
                } else if value == 0 {
                    // Nine zeros and seven zeros: the first delimiter word.
                    self.state = State::DelimiterTail { bits: 0, value: 0 };
                } else if !(ESCAPE_MIN..=MAX_ZIGZAG).contains(&value) {
                    // Escapes carry only zigzag values that cannot be Rice coded
                    // and that some residual can produce.
                    self.discard(DiscardReason::BadEscape);
                } else {
                    self.finish_pixel(value);
                }
            }

            State::DelimiterTail { bits, value } => {
                let value = (value << 1) | bit;

                if bits + 1 < ESCAPE_BITS {
                    self.state = State::DelimiterTail {
                        bits: bits + 1,
                        value,
                    };
                } else if value == u32::from(DELIMITER_SECOND_WORD) {
                    self.finish_frame(events);
                } else if value == u32::from(DELIMITER_FIRST_WORD) {
                    // A second zero word: the long delimiter of a bad frame.
                    self.state = State::BadFrameTail { bits: 0, value: 0 };
                } else {
                    self.discard(DiscardReason::BadDelimiter);
                }
            }

            State::BadFrameTail { bits, value } => {
                let value = (value << 1) | bit;

                if bits + 1 < ESCAPE_BITS {
                    self.state = State::BadFrameTail {
                        bits: bits + 1,
                        value,
                    };
                } else if value == u32::from(DELIMITER_SECOND_WORD) {
                    self.finish_bad_frame(events);
                } else {
                    self.discard(DiscardReason::BadDelimiter);
                }
            }
        }
    }

    /// Reconstructs the next pixel from a decoded zigzag value.
    fn finish_pixel(&mut self, zigzag: u32) {
        // A full frame must be followed by the delimiter, not by more codes.
        if self.pos >= FRAME_PIXELS {
            self.discard(DiscardReason::TooManyPixels);
            return;
        }

        let predictor = predict(&self.frame[..], self.pos);
        self.frame[self.pos] = reconstruct_pixel(predictor, unzigzag(zigzag));
        self.pos += 1;
        self.state = State::Unary { zeros: 0 };
    }

    /// Handles a complete delimiter.
    fn finish_frame(&mut self, events: &mut Vec<DecodeEvent>) {
        if self.pos == FRAME_PIXELS {
            self.record_frame_length(self.frame_bits);
            events.push(DecodeEvent::Frame(Frame {
                pixels: self.frame.clone(),
            }));
        } else {
            // The delimiter is still a valid start of the next frame, so the
            // decoder stays synced instead of hunting. Exactly one frame was
            // cut short, so the discard is reported at once.
            events.push(DecodeEvent::Discarded {
                reason: DiscardReason::EarlyDelimiter,
                frames: 1,
            });
        }

        self.start_frame();
    }

    /// Handles a complete long delimiter: the frame is dropped, but the
    /// delimiter is a valid start of the next frame, so the decoder stays synced.
    fn finish_bad_frame(&mut self, events: &mut Vec<DecodeEvent>) {
        // A full bad frame still tells how long frames are for the loss estimate.
        if self.pos == FRAME_PIXELS {
            self.record_frame_length(self.frame_bits);
        }

        events.push(DecodeEvent::Discarded {
            reason: DiscardReason::SensorLine,
            frames: 1,
        });

        self.start_frame();
    }
}

const _: () = assert!(
    DELIMITER_FIRST_WORD == 0,
    "the escape path treats value 0 as the first word"
);
