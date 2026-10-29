//! Device logs beyond single lines: joining `LOG` parts into whole lines, and
//! the stored logs the C5 pushes with `LOG_DATA` after a handshake (the HDL
//! repository's `docs/DIAGNOSTIC_LOGS.md`, "Delivery to the PC").
//!
//! A pushed area is collected chunk by chunk. When its last chunk arrives, the
//! client reads the chunks that got lost with `LOG_READ`, saves the area under
//! `state_dir/device-logs/<device>/` and confirms it with `LOG_DELIVERED`, so
//! the C5 stops pushing it.

use std::collections::{BTreeMap, HashMap};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use protocol::{
    DeviceId, FaultCode, LogArea, LogChunk, LogLevel, LogLine, LogRecord, LogSource, parse_records,
};

use crate::registry::format_device_id;

/// Directory under the client's `state_dir` that holds the saved logs.
pub(crate) const DEVICE_LOGS_DIR: &str = "device-logs";

// ---------------------------------------------------------------------------
// LOG parts

/// A whole log line, joined from its `LOG` parts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct JoinedLine {
    pub source: LogSource,
    pub level: LogLevel,
    pub dropped: u16,
    pub uptime_ms: u32,
    pub text: String,

    /// A part of the line was lost; `text` holds what arrived.
    pub incomplete: bool,
}

/// Joins consecutive `LOG` parts. Parts of one line arrive in order with
/// increasing txids; a lost part shows as an index out of order or a new
/// part 0 while a line waits, and the waiting line comes out as incomplete.
#[derive(Default)]
pub(crate) struct LineJoiner {
    waiting: Option<(LogLine, Vec<u8>)>,
}

impl LineJoiner {
    /// Takes one part; returns the lines that are now finished, in order.
    pub fn add(&mut self, part: LogLine) -> Vec<JoinedLine> {
        let mut done = Vec::new();

        // A part that does not continue the waiting line ends that line.
        let continues = self.waiting.as_ref().is_some_and(|(first, text)| {
            part.part_index() != 0
                && usize::from(part.part_index()) == parts_so_far(text)
                && same_line(first, &part)
        });
        if !continues && let Some((first, text)) = self.waiting.take() {
            done.push(joined(&first, text, true));
        }

        // A later part whose start was lost cannot be placed; show it alone.
        if !continues && part.part_index() != 0 {
            let text = part.text.clone();
            done.push(joined(&part, text, true));
            return done;
        }

        match self.waiting.take() {
            Some((first, mut text)) => {
                text.extend_from_slice(&part.text);
                if part.more_parts() {
                    self.waiting = Some((first, text));
                } else {
                    done.push(joined(&first, text, false));
                }
            }
            None if part.more_parts() => {
                let text = part.text.clone();
                self.waiting = Some((part, text));
            }
            None => {
                let text = part.text.clone();
                done.push(joined(&part, text, false));
            }
        }

        done
    }
}

/// How many parts the waiting line has, from its byte count: every part but
/// the last carries a full 242 bytes.
fn parts_so_far(text: &[u8]) -> usize {
    text.len().div_ceil(protocol::MAX_LOG_PART_BYTES)
}

/// Parts of one line repeat the line fields.
fn same_line(first: &LogLine, part: &LogLine) -> bool {
    (first.source, first.level, first.dropped, first.uptime_ms)
        == (part.source, part.level, part.dropped, part.uptime_ms)
}

fn joined(first: &LogLine, text: Vec<u8>, incomplete: bool) -> JoinedLine {
    JoinedLine {
        source: first.source,
        level: first.level,
        dropped: first.dropped,
        uptime_ms: first.uptime_ms,
        text: String::from_utf8_lossy(&text).into_owned(),
        incomplete,
    }
}

// ---------------------------------------------------------------------------
// Pushed areas

/// An area being pushed: its chunks by offset and its end.
#[derive(Default)]
pub(crate) struct PushedArea {
    pub chunks: BTreeMap<u32, Vec<u8>>,
    pub total: u32,
}

/// A pushed area: which one, and its generation.
pub(crate) type AreaKey = (LogArea, u32);

/// Collects `LOG_DATA` chunks by area and generation.
#[derive(Default)]
pub(crate) struct PushCollector {
    areas: HashMap<AreaKey, PushedArea>,
}

impl PushCollector {
    /// Takes one chunk. Returns the area once its last chunk arrived, ready
    /// to be completed; `first` says whether this was its first chunk.
    pub fn add(&mut self, chunk: LogChunk) -> (Option<(AreaKey, PushedArea)>, bool) {
        let key = (chunk.area, chunk.generation);
        let first = !self.areas.contains_key(&key);
        let area = self.areas.entry(key).or_default();

        area.total = chunk.total;
        area.chunks.insert(chunk.offset, chunk.data);

        let finished = if chunk.end {
            self.areas.remove(&key).map(|area| (key, area))
        } else {
            None
        };
        (finished, first)
    }
}

/// Joins an area's chunks from offset 0. Returns the stream so far and the
/// offset of the first missing byte, which equals `total` once it is whole.
pub(crate) fn join_chunks(area: &PushedArea, stream: &mut Vec<u8>) -> u32 {
    let mut offset = u32::try_from(stream.len()).unwrap_or(u32::MAX);

    while offset < area.total {
        let Some(data) = area.chunks.get(&offset) else {
            break;
        };
        if data.is_empty() {
            break;
        }
        stream.extend_from_slice(data);
        offset += u32::try_from(data.len()).unwrap_or(u32::MAX);
    }
    offset
}

// ---------------------------------------------------------------------------
// Saving and rendering

/// The directory of one device's saved logs.
pub(crate) fn device_dir(state_dir: &Path, device_id: DeviceId) -> PathBuf {
    state_dir
        .join(DEVICE_LOGS_DIR)
        .join(format_device_id(&device_id))
}

/// File stem of an area: its name and generation, for example `previous-boot-12`.
pub(crate) fn file_stem(area: LogArea, generation: u32) -> String {
    let name = match area {
        LogArea::Faults => "faults",
        LogArea::Recording => "recording",
        LogArea::PreviousBoot => "previous-boot",
        LogArea::CurrentBoot => "this-boot",
    };
    format!("{name}-{generation}")
}

/// Renders a record stream as text, one line per record, as the C5's setup
/// page export does. `boot` names the boot of the LINE records (the area's
/// generation for the boot areas and the recording).
pub(crate) fn render(stream: &[u8], boot: u32) -> String {
    let (records, used) = parse_records(stream);
    let mut out = String::new();

    // Formatting into a String cannot fail.
    for record in &records {
        let _ = render_record(&mut out, record, boot);
        out.push('\n');
    }

    // A record cut at the end means the stream ended early.
    if used < stream.len() {
        let _ = writeln!(
            out,
            "== {} bytes of a cut record at the end",
            stream.len() - used
        );
    }
    out
}

fn render_record(out: &mut String, record: &LogRecord, boot: u32) -> std::fmt::Result {
    match record {
        LogRecord::Line {
            uptime_ms,
            source,
            level,
            dropped,
            text,
        } => {
            let source = source.map_or("?", LogSource::name);
            let level = match level {
                Some(LogLevel::Error) => 'E',
                Some(LogLevel::Warning) => 'W',
                Some(LogLevel::Info) => 'I',
                Some(LogLevel::Debug) => 'D',
                None => '?',
            };
            let lost = if *dropped > 0 {
                format!(" ({dropped} earlier lines dropped)")
            } else {
                String::new()
            };
            write!(
                out,
                "[#{boot} +{}.{:03}] {source:<4} {level} {text}{lost}",
                uptime_ms / 1000,
                uptime_ms % 1000
            )
        }
        LogRecord::Boot {
            boot_number,
            reset_reason,
            recorded,
            c5_identity,
            ag32_identity,
            ..
        } => {
            write!(out, "== BOOT #{boot_number}, reset reason {reset_reason}")?;
            if *recorded {
                out.push_str(", recorded to flash");
            }
            write!(out, ", C5 {c5_identity}")?;
            if !ag32_identity.is_empty() {
                write!(out, ", AG32 {ag32_identity}")?;
            }
            Ok(())
        }
        LogRecord::Fault {
            boot_number,
            uptime_ms,
            code,
            pc,
            cause,
            value,
            c5_identity,
            ..
        } => {
            let name = FaultCode::try_from(*code).map_or("unknown fault", FaultCode::name);
            write!(
                out,
                "== FAULT {code} ({name}) in boot #{boot_number} at {}.{:03} s",
                uptime_ms / 1000,
                uptime_ms % 1000
            )?;
            if *pc != 0 || *cause != 0 || *value != 0 {
                write!(
                    out,
                    ", pc {pc:#010x} mcause {cause:#010x} mtval {value:#010x}"
                )?;
            }
            write!(out, ", C5 {c5_identity}")
        }
        LogRecord::Gap { lines, bytes } => {
            write!(out, "== GAP: {bytes} bytes")?;
            if *lines > 0 {
                write!(out, ", {lines} lines")?;
            }
            out.push_str(" lost here");
            Ok(())
        }
        LogRecord::Unknown { kind, body } => {
            write!(out, "== record of kind {kind}, {} bytes", body.len())
        }
    }
}

/// The boot a LINE record of an area belongs to: the generation of the boot
/// areas and the recording, 0 for the fault history (which has no lines).
pub(crate) fn boot_of(area: LogArea, generation: u32) -> u32 {
    if area == LogArea::Faults {
        0
    } else {
        generation
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn part(index: u8, more: bool, text: &[u8]) -> LogLine {
        LogLine {
            conn_id: 1,
            source: LogSource::C5,
            level: LogLevel::Warning,
            dropped: 0,
            uptime_ms: 200_000,
            part: index | if more { protocol::LOG_PART_MORE } else { 0 },
            text: text.to_vec(),
        }
    }

    /// Two parts join into one line; the split may fall inside a UTF-8
    /// character, which only the joined text decodes.
    #[test]
    fn joins_parts_across_a_character() {
        let mut text = vec![b'a'; 241];
        text.extend_from_slice("é tail".as_bytes());
        let mut joiner = LineJoiner::default();

        assert!(joiner.add(part(0, true, &text[..242])).is_empty());
        let lines = joiner.add(part(1, false, &text[242..]));

        assert_eq!(lines.len(), 1);
        assert!(!lines[0].incomplete);
        assert_eq!(lines[0].text, String::from_utf8(text).unwrap());
    }

    /// A lost last part shows the waiting line as incomplete when the next
    /// line starts, and the next line still comes out whole.
    #[test]
    fn a_lost_part_marks_the_line_incomplete() {
        let mut joiner = LineJoiner::default();

        assert!(joiner.add(part(0, true, &[b'x'; 242])).is_empty());
        let lines = joiner.add(part(0, false, b"next"));

        assert_eq!(lines.len(), 2);
        assert!(lines[0].incomplete);
        assert_eq!(lines[1].text, "next");
        assert!(!lines[1].incomplete);
    }

    /// Chunks join in offset order and stop at the first gap.
    #[test]
    fn join_stops_at_a_gap() {
        let mut area = PushedArea {
            total: 30,
            ..PushedArea::default()
        };
        area.chunks.insert(0, vec![1; 10]);
        area.chunks.insert(20, vec![3; 10]);
        let mut stream = Vec::new();

        assert_eq!(join_chunks(&area, &mut stream), 10);

        // The missing chunk, read again, lets the join go on to the end.
        area.chunks.insert(10, vec![2; 10]);
        assert_eq!(join_chunks(&area, &mut stream), 30);
        assert_eq!(stream.len(), 30);
    }
}
