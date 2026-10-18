//! Loss-tolerant bit-serial stream decoder.

use std::fmt;

use crate::model::{
    DELIMITER_FIRST_WORD, DELIMITER_SECOND_WORD, ESCAPE_BITS, ESCAPE_MIN, FRAME_PIXELS, K,
    Q_THRESH, SYNC_ZERO_RUN, predict, reconstruct_pixel, unzigzag,
};

/// Number of bits after the nine leading zeros of an escape word.
const ESCAPE_VALUE_BITS: u8 = (ESCAPE_BITS - Q_THRESH) as u8;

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
}

/// What the decoder reports for the stream, in stream order.
#[derive(Debug, PartialEq, Eq)]
pub enum DecodeEvent {
    /// A complete frame.
    Frame(Frame),

    /// A frame was dropped.
    Discarded(DiscardReason),
}

/// Position inside the bit-level grammar.
#[derive(Clone, Copy, Debug)]
enum State {
    /// Looking for a delimiter after a loss or malformed frame.
    Hunt,

    /// Counting the leading zeros of a codeword.
    Unary { zeros: u32 },

    /// Reading the remainder bits after the terminating one.
    Remainder {
        quotient: u32,
        bits: u32,
        value: u32,
    },

    /// Reading the seven value bits after nine leading zeros.
    Escape { bits: u8, value: u32 },

    /// Reading the second delimiter word.
    DelimiterTail { bits: u32, value: u32 },
}

/// Decodes one camera's bit stream chunk by chunk.
///
/// The decoder is bit-serial and keeps its state between chunks, so chunk
/// boundaries (halfword aligned) and frame boundaries (arbitrary bit offset)
/// are independent. A loss or a malformed frame discards the frame in progress
/// and the decoder hunts for the next delimiter.
pub struct StreamDecoder {
    state: State,

    /// Reconstruction of the frame in progress.
    frame: Box<[u8; FRAME_PIXELS]>,

    /// Pixels decoded into `frame` so far.
    pos: usize,

    /// True once any bit of the current frame has been consumed.
    in_progress: bool,

    /// Consecutive zero bits ending at the last consumed bit.
    zero_run: u32,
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
            in_progress: false,
            zero_run: 0,
        }
    }

    /// Epoch start: drops all state and syncs at a frame start.
    pub fn reset(&mut self) {
        self.start_frame();
        self.zero_run = 0;
    }

    /// True while hunting for a delimiter after a loss or malformed frame.
    pub fn is_hunting(&self) -> bool {
        matches!(self.state, State::Hunt)
    }

    /// Chunks were lost before the next pushed chunk.
    ///
    /// A frame in progress is discarded with [`DiscardReason::Loss`]. If no bit
    /// of the next frame was consumed yet, nothing is lost and no event is
    /// emitted. Either way the decoder then hunts for a delimiter.
    pub fn mark_loss(&mut self, events: &mut Vec<DecodeEvent>) {
        if !self.is_hunting() && self.in_progress {
            events.push(DecodeEvent::Discarded(DiscardReason::Loss));
        }

        // The missing bits break any zero run being counted.
        self.hunt();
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
        self.in_progress = false;
    }

    /// Starts hunting for the next delimiter.
    fn hunt(&mut self) {
        self.state = State::Hunt;
        self.in_progress = false;
    }

    /// Discards the frame in progress and hunts.
    fn discard(&mut self, reason: DiscardReason, events: &mut Vec<DecodeEvent>) {
        events.push(DecodeEvent::Discarded(reason));
        self.hunt();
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
            // A one after a long zero run is the end of a delimiter.
            if bit == 1 && zeros_before >= SYNC_ZERO_RUN {
                self.start_frame();
            }
            return;
        }

        self.in_progress = true;

        match self.state {
            State::Hunt => {}

            State::Unary { zeros } => {
                if bit == 1 {
                    self.state = State::Remainder {
                        quotient: zeros,
                        bits: 0,
                        value: 0,
                    };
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
                    self.finish_pixel((quotient << K) | value, events);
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
                } else if value < ESCAPE_MIN {
                    // Escapes only carry zigzag values that cannot be Rice coded.
                    self.discard(DiscardReason::BadEscape, events);
                } else {
                    self.finish_pixel(value, events);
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
                } else {
                    self.discard(DiscardReason::BadDelimiter, events);
                }
            }
        }
    }

    /// Reconstructs the next pixel from a decoded zigzag value.
    fn finish_pixel(&mut self, zigzag: u32, events: &mut Vec<DecodeEvent>) {
        // A full frame must be followed by the delimiter, not by more codes.
        if self.pos >= FRAME_PIXELS {
            self.discard(DiscardReason::TooManyPixels, events);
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
            events.push(DecodeEvent::Frame(Frame {
                pixels: self.frame.clone(),
            }));
        } else {
            // The delimiter is still a valid start of the next frame, so the
            // decoder stays synced instead of hunting.
            events.push(DecodeEvent::Discarded(DiscardReason::EarlyDelimiter));
        }

        self.start_frame();
    }
}

const _: () = assert!(
    DELIMITER_FIRST_WORD == 0,
    "the escape path treats value 0 as the first word"
);
