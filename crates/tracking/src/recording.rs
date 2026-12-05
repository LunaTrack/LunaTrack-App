//! Recordings of raw camera frames, so the same input can go through crop, model and
//! calibration again and again.
//!
//! A file starts with [`MAGIC`], then a `u32` little-endian length and that many bytes
//! of JSON: the [`RecordingHeader`]. Records follow, each a tag byte and its body,
//! little-endian throughout:
//!
//! | Tag | Body                                                                |
//! | --- | ------------------------------------------------------------------- |
//! | 1   | frame: stream `u8`, time `u64` µs since the start, 224 x 224 pixels |
//! | 2   | crop: camera `u8`, time `u64` µs, then centre x, centre y, width, height and angle as `f32` |
//!
//! Frames are the decoded 224 frames before any crop. A crop record marks a change of
//! the crop during the recording; the header holds the crops at its start.
//!
//! A recording stopped by a crash ends in the middle of a record. Reading stops
//! there, as at the end of the file, so what was written stays usable.

use std::io::{self, BufRead, Read, Seek, Write};

use byteorder::{LittleEndian, ReadBytesExt, WriteBytesExt};
use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::frames::{FRAME_PIXELS, Pixels};
use crate::preprocess::Crop;

/// The first bytes of every recording; the last one is the format version.
pub const MAGIC: [u8; 8] = *b"LTREC\0\0\x01";

/// The file extension the app gives recordings.
pub const EXTENSION: &str = "ltrec";

/// A header longer than this is not one the app wrote.
const MAX_HEADER_BYTES: u32 = 1 << 20;

const TAG_FRAME: u8 = 1;
const TAG_CROP: u8 = 2;

/// Bytes of a frame record after its tag: stream, time, pixels.
const FRAME_BODY_BYTES: u64 = 1 + 8 + FRAME_PIXELS as u64;

/// Bytes of a crop record after its tag: camera, time, five floats.
const CROP_BODY_BYTES: u64 = 1 + 8 + 5 * 4;

/// What a recording says about itself.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RecordingHeader {
    /// When the recording started, in milliseconds since the Unix epoch.
    pub started_unix_ms: u64,

    /// The camera streams recorded, 0 to 2.
    pub cameras: Vec<u8>,

    /// Each camera's crop when the recording started.
    pub crops: [Crop; 3],

    /// The device's camera settings at the start, as the app knew them: flips, sensor
    /// window, exposure and the like, per camera. Kept for reading the recording later;
    /// replay doesn't use it.
    #[serde(default)]
    pub sensor: serde_json::Value,
}

/// A record read from a recording. A frame's pixels go to the buffer the reader was given.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Record {
    Frame { stream: u8, t_us: u64 },
    Crop { camera: u8, t_us: u64, crop: Crop },
}

/// Why a recording can't be read or written.
#[derive(Debug, Error)]
pub enum RecordingError {
    #[error("this file isn't a LunaTrack recording")]
    NotARecording,

    #[error("this recording was made by a newer version of the app")]
    NewerVersion,

    #[error("the recording's header can't be read: {0}")]
    BadHeader(String),

    #[error("record {0} isn't one this version knows")]
    UnknownRecord(u8),

    #[error(transparent)]
    Io(#[from] io::Error),
}

/// Writes a recording.
pub struct RecordingWriter<W: Write> {
    out: W,
    bytes: u64,
}

impl<W: Write> RecordingWriter<W> {
    /// Writes the magic and the header.
    pub fn new(mut out: W, header: &RecordingHeader) -> Result<Self, RecordingError> {
        let json = serde_json::to_vec(header)
            .map_err(|error| RecordingError::BadHeader(error.to_string()))?;
        let length = u32::try_from(json.len())
            .ok()
            .filter(|length| *length <= MAX_HEADER_BYTES)
            .ok_or_else(|| RecordingError::BadHeader("it is too long".to_owned()))?;

        out.write_all(&MAGIC)?;
        out.write_u32::<LittleEndian>(length)?;
        out.write_all(&json)?;

        Ok(Self {
            out,
            bytes: MAGIC.len() as u64 + 4 + u64::from(length),
        })
    }

    /// Adds a frame.
    pub fn frame(&mut self, stream: u8, t_us: u64, pixels: &Pixels) -> io::Result<()> {
        self.out.write_u8(TAG_FRAME)?;
        self.out.write_u8(stream)?;
        self.out.write_u64::<LittleEndian>(t_us)?;
        self.out.write_all(pixels)?;

        self.bytes += 1 + FRAME_BODY_BYTES;

        Ok(())
    }

    /// Adds a change of a camera's crop.
    pub fn crop(&mut self, camera: u8, t_us: u64, crop: Crop) -> io::Result<()> {
        self.out.write_u8(TAG_CROP)?;
        self.out.write_u8(camera)?;
        self.out.write_u64::<LittleEndian>(t_us)?;

        for value in [
            crop.center_x,
            crop.center_y,
            crop.width,
            crop.height,
            crop.angle_deg,
        ] {
            self.out.write_f32::<LittleEndian>(value)?;
        }

        self.bytes += 1 + CROP_BODY_BYTES;

        Ok(())
    }

    /// Bytes written so far, header included.
    pub fn bytes(&self) -> u64 {
        self.bytes
    }

    /// Flushes what is buffered and hands the output back.
    pub fn finish(mut self) -> io::Result<W> {
        self.out.flush()?;

        Ok(self.out)
    }
}

/// Reads a recording, record by record.
pub struct RecordingReader<R: Read> {
    input: R,
    header: RecordingHeader,
}

impl<R: Read> RecordingReader<R> {
    /// Reads and checks the magic and the header.
    pub fn new(mut input: R) -> Result<Self, RecordingError> {
        let mut magic = [0; MAGIC.len()];
        input
            .read_exact(&mut magic)
            .map_err(|_| RecordingError::NotARecording)?;

        // The last byte is the version; the rest names the format.
        let (name, version) = magic.split_at(MAGIC.len() - 1);
        if name != &MAGIC[..MAGIC.len() - 1] {
            return Err(RecordingError::NotARecording);
        }
        if version[0] > MAGIC[MAGIC.len() - 1] {
            return Err(RecordingError::NewerVersion);
        }

        let length = input.read_u32::<LittleEndian>()?;
        if length > MAX_HEADER_BYTES {
            return Err(RecordingError::BadHeader("it is too long".to_owned()));
        }

        let mut json = vec![0; length as usize];
        input.read_exact(&mut json)?;
        let header = serde_json::from_slice(&json)
            .map_err(|error| RecordingError::BadHeader(error.to_string()))?;

        Ok(Self { input, header })
    }

    pub fn header(&self) -> &RecordingHeader {
        &self.header
    }

    /// The next record, with a frame's pixels in `pixels`. `None` at the end, also
    /// when the file ends in the middle of a record.
    pub fn next_record(&mut self, pixels: &mut Pixels) -> Result<Option<Record>, RecordingError> {
        let tag = match self.input.read_u8() {
            Ok(tag) => tag,
            Err(error) if error.kind() == io::ErrorKind::UnexpectedEof => return Ok(None),
            Err(error) => return Err(error.into()),
        };

        let read = match tag {
            TAG_FRAME => self.frame(pixels),
            TAG_CROP => self.crop(),
            other => return Err(RecordingError::UnknownRecord(other)),
        };

        match read {
            Ok(record) => Ok(Some(record)),
            Err(error) if error.kind() == io::ErrorKind::UnexpectedEof => Ok(None),
            Err(error) => Err(error.into()),
        }
    }

    fn frame(&mut self, pixels: &mut Pixels) -> io::Result<Record> {
        let stream = self.input.read_u8()?;
        let t_us = self.input.read_u64::<LittleEndian>()?;
        self.input.read_exact(pixels)?;

        Ok(Record::Frame { stream, t_us })
    }

    fn crop(&mut self) -> io::Result<Record> {
        let camera = self.input.read_u8()?;
        let t_us = self.input.read_u64::<LittleEndian>()?;

        let mut values = [0.0; 5];
        self.input.read_f32_into::<LittleEndian>(&mut values)?;
        let [center_x, center_y, width, height, angle_deg] = values;

        Ok(Record::Crop {
            camera,
            t_us,
            crop: Crop {
                center_x,
                center_y,
                width,
                height,
                angle_deg,
            },
        })
    }
}

/// How much a recording holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct RecordingSummary {
    /// Frames per camera stream.
    pub frames: [u64; 3],

    /// The time of the last frame, in microseconds since the start.
    pub duration_us: u64,
}

impl<R: BufRead + Seek> RecordingReader<R> {
    /// Counts the frames and finds the length by skipping over the pixels, so a long
    /// recording is summed up without reading all of it. Leaves the reader at the end.
    pub fn summarize(&mut self) -> Result<RecordingSummary, RecordingError> {
        let mut summary = RecordingSummary::default();

        loop {
            let tag = match self.input.read_u8() {
                Ok(tag) => tag,
                Err(error) if error.kind() == io::ErrorKind::UnexpectedEof => break,
                Err(error) => return Err(error.into()),
            };

            let skip = match tag {
                TAG_FRAME => {
                    let Ok(stream) = self.input.read_u8() else {
                        break;
                    };
                    let Ok(t_us) = self.input.read_u64::<LittleEndian>() else {
                        break;
                    };

                    if let Some(count) = summary.frames.get_mut(usize::from(stream)) {
                        *count += 1;
                    }
                    summary.duration_us = summary.duration_us.max(t_us);

                    FRAME_PIXELS as i64
                }
                TAG_CROP => CROP_BODY_BYTES as i64,
                other => return Err(RecordingError::UnknownRecord(other)),
            };

            self.input.seek_relative(skip)?;
        }

        Ok(summary)
    }
}
