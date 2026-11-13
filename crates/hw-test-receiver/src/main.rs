//! Board bring-up stage 7 receiver for the LunaTrack C5 hw-test firmware.
//!
//! Finds the C5 by its control v2 `DISCOVERY` broadcast (or takes `--c5`), asks
//! it for the records with the hw-test `STREAM` request and checks every record:
//! length, header, CRC-32 and the per-stream sequence within an epoch. With the
//! default capture command the C5 also starts the AG32 camera capture, and each
//! stream is decoded with the shared `codec::StreamDecoder`. A report every
//! second gives the rate, frames per second and decode discards of each camera;
//! the latest frames are saved as PNG files for a visual check.
//!
//! The record layout is `protocol/v2/DATA_RECORD.md` in the HDL repository. The `STREAM`
//! request is a hw-test message of the C5 firmware
//! (`main/udp_forwarder.hpp`), not part of control v2.

use std::fs::{self, File};
use std::io::{self, BufWriter, ErrorKind};
use std::net::{Ipv4Addr, SocketAddr, SocketAddrV4, UdpSocket};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use clap::Parser;
use codec::{DecodeEvent, DiscardReason, FRAME_PIXELS, FRAME_SIZE, Frame, StreamDecoder};
use protocol::{DataError, DataRecord, S2C, decode_s2c};
use socket2::{Domain, Protocol, Socket, Type};

const DISCOVERY_PORT: u16 = 47530;
const CONTROL_PORT: u16 = 47531;

// hw-test STREAM request: "FV2T", command, data port (u16 little-endian).
const STREAM_MAGIC: &[u8; 4] = b"FV2T";
const COMMAND_STOP: u8 = 0;
const COMMAND_STREAM: u8 = 1;
const COMMAND_CAPTURE: u8 = 2;

// The C5 ends a stream after 5 s without a request.
const REQUEST_PERIOD: Duration = Duration::from_secs(1);
const REPORT_PERIOD: Duration = Duration::from_secs(1);
const RECEIVE_TIMEOUT: Duration = Duration::from_millis(100);

// Windows drops datagrams once the default socket buffer is full, which a short
// stall of this loop (a PNG write) would cause at 4,000 records per second.
const RECEIVE_BUFFER_BYTES: usize = 8 * 1024 * 1024;

const STREAMS: usize = protocol::data::STREAM_COUNT as usize;
const PAYLOAD_BITS: u64 = protocol::data::PAYLOAD_BYTES as u64 * 8;

// Gap between the frames of the combined image.
const COMBINED_GAP: usize = 8;

#[derive(Parser)]
#[command(
    about = "Stage 7 receiver: checks, decodes and saves the camera streams forwarded by the C5 hw-test firmware"
)]
struct Args {
    /// C5 address; without it, wait for its DISCOVERY broadcast.
    #[arg(long)]
    c5: Option<Ipv4Addr>,

    /// Local UDP port for the records (0: any).
    #[arg(long, default_value_t = 0)]
    data_port: u16,

    /// Stop after this many seconds (0: run until Ctrl+C).
    #[arg(long, default_value_t = 0.0)]
    seconds: f64,

    /// Only forward what the AG32 sends, without starting its camera capture
    /// (stage 6 synthetic records; their payload does not decode).
    #[arg(long)]
    no_capture: bool,

    /// Directory for the saved PNG frames, created if missing.
    #[arg(long, default_value = "stage7_frames")]
    out: PathBuf,

    /// Seconds between saved frames (0: save none).
    #[arg(long, default_value_t = 5.0)]
    save_interval: f64,

    /// Seconds to wait for DISCOVERY.
    #[arg(long, default_value_t = 30.0)]
    discovery_timeout: f64,
}

/// Decoder and counters of one camera stream.
#[derive(Default)]
struct StreamState {
    decoder: StreamDecoder,
    next_sequence: Option<u32>,

    records: u64,
    lost: u64,
    out_of_order: u64,
    frames: u64,
    discarded_frames: u64,
    discards: DiscardCounts,

    latest: Option<Frame>,

    // Counters at the previous report line, for per-second rates.
    reported_records: u64,
    reported_frames: u64,
}

/// Decoder discards by reason.
#[derive(Default)]
struct DiscardCounts {
    loss: u64,
    too_many_pixels: u64,
    early_delimiter: u64,
    bad_delimiter: u64,
    bad_escape: u64,
    sensor_line: u64,
}

impl DiscardCounts {
    fn add(&mut self, reason: DiscardReason) {
        let counter = match reason {
            DiscardReason::Loss => &mut self.loss,
            DiscardReason::TooManyPixels => &mut self.too_many_pixels,
            DiscardReason::EarlyDelimiter => &mut self.early_delimiter,
            DiscardReason::BadDelimiter => &mut self.bad_delimiter,
            DiscardReason::BadEscape => &mut self.bad_escape,
            DiscardReason::SensorLine => &mut self.sensor_line,
        };

        *counter += 1;
    }

    fn total(&self) -> u64 {
        self.loss
            + self.too_many_pixels
            + self.early_delimiter
            + self.bad_delimiter
            + self.bad_escape
            + self.sensor_line
    }
}

/// Every record check and decode outcome.
#[derive(Default)]
struct Receiver {
    streams: [StreamState; STREAMS],
    epoch: Option<u16>,
    epochs: u64,

    bytes: u64,
    bad_length: u64,
    bad_header: u64,
    bad_crc: u64,

    events: Vec<DecodeEvent>,
    failure_reports: u32,
}

impl Receiver {
    fn record(&mut self, datagram: &[u8]) {
        self.bytes += datagram.len() as u64;

        let record = match DataRecord::parse(datagram) {
            Ok(record) => record,
            Err(error) => {
                match error {
                    DataError::BadLength(_) => self.bad_length += 1,
                    DataError::BadCrc { .. } => self.bad_crc += 1,
                    _ => self.bad_header += 1,
                }

                self.report_failure(&error.to_string());
                return;
            }
        };

        // A new epoch restarts every stream: sequences from zero, decoders at a
        // frame start.
        if self.epoch != Some(record.epoch) {
            self.epoch = Some(record.epoch);
            self.epochs += 1;

            for stream in &mut self.streams {
                stream.decoder.reset();
                stream.next_sequence = None;
            }

            println!("epoch {} started", record.epoch);
        }

        let stream = &mut self.streams[usize::from(record.stream_id)];

        stream.records += 1;

        if let Some(expected) = stream.next_sequence {
            let gap = record.sequence.wrapping_sub(expected);

            // A small backward step is a duplicate or a reordered datagram; its
            // chunk is already behind the decoder, so it is dropped.
            if gap >= 0x8000_0000 {
                stream.out_of_order += 1;
                return;
            }

            // Missing records: the decoder hunts for the next delimiter.
            if gap > 0 {
                stream.lost += u64::from(gap);
                stream.decoder.mark_loss(u64::from(gap) * PAYLOAD_BITS);
            }
        }

        stream.next_sequence = Some(record.sequence.wrapping_add(1));

        self.events.clear();
        stream.decoder.push_chunk(record.payload, &mut self.events);

        for event in self.events.drain(..) {
            match event {
                DecodeEvent::Frame(frame) => {
                    stream.frames += 1;
                    stream.latest = Some(frame);
                }
                DecodeEvent::Discarded { reason, frames } => {
                    stream.discarded_frames += u64::from(frames);
                    stream.discards.add(reason);
                }
            }
        }
    }

    fn report_failure(&mut self, detail: &str) {
        // The first failures are printed in full; later ones only counted.
        if self.failure_reports < 10 {
            self.failure_reports += 1;
            println!("  bad record: {detail}");
        }
    }

    fn report(&mut self, elapsed: Duration, megabits: f64) {
        let mut line = format!("[{:6.0}s] {megabits:6.2} Mbps |", elapsed.as_secs_f64());

        for (index, stream) in self.streams.iter_mut().enumerate() {
            line += &format!(
                " s{index} {:4} rec/s {:4.1} fps ({} frames, {} discarded{}) |",
                stream.records - stream.reported_records,
                (stream.frames - stream.reported_frames) as f64,
                stream.frames,
                stream.discarded_frames,
                // A decoder that hunts finds no frame delimiter in the stream, so
                // its discards are not reported yet.
                if stream.decoder.is_hunting() {
                    ", hunting"
                } else {
                    ""
                },
            );

            stream.reported_records = stream.records;
            stream.reported_frames = stream.frames;
        }

        let lost: u64 = self.streams.iter().map(|stream| stream.lost).sum();
        let out_of_order: u64 = self.streams.iter().map(|stream| stream.out_of_order).sum();

        line += &format!(
            " lost {lost} order {out_of_order} len {} hdr {} crc {} | epochs {}",
            self.bad_length, self.bad_header, self.bad_crc, self.epochs
        );

        println!("{line}");
    }

    fn print_totals(&self, elapsed: Duration) {
        let seconds = elapsed.as_secs_f64().max(f64::EPSILON);

        println!(
            "total: {:.1} s, {:.2} Mbps average, {} epochs, len {} hdr {} crc {}",
            seconds,
            self.bytes as f64 * 8.0 / seconds / 1e6,
            self.epochs,
            self.bad_length,
            self.bad_header,
            self.bad_crc
        );

        for (index, stream) in self.streams.iter().enumerate() {
            let discards = &stream.discards;

            println!(
                "  stream {index}: {} records, lost {} order {} | {} frames, {:.1} fps | {} discards ({} frames): loss {} \
                 too-many-pixels {} early-delimiter {} bad-delimiter {} bad-escape {} sensor-line {}",
                stream.records,
                stream.lost,
                stream.out_of_order,
                stream.frames,
                stream.frames as f64 / seconds,
                discards.total(),
                stream.discarded_frames,
                discards.loss,
                discards.too_many_pixels,
                discards.early_delimiter,
                discards.bad_delimiter,
                discards.bad_escape,
                discards.sensor_line
            );
        }
    }

    /// Saves the latest frame of each stream, and all three side by side.
    fn save_frames(&self, directory: &Path, label: &str) -> io::Result<()> {
        let width = STREAMS * FRAME_SIZE + (STREAMS - 1) * COMBINED_GAP;
        let mut combined = vec![0u8; width * FRAME_SIZE];
        let mut saved = 0;

        for (index, stream) in self.streams.iter().enumerate() {
            let Some(frame) = &stream.latest else {
                continue;
            };

            write_png(
                &directory.join(format!("stream{index}_{label}.png")),
                FRAME_SIZE,
                &frame.pixels[..],
            )?;

            let left = index * (FRAME_SIZE + COMBINED_GAP);

            for (row, pixels) in frame.pixels.as_chunks::<FRAME_SIZE>().0.iter().enumerate() {
                combined[row * width + left..][..FRAME_SIZE].copy_from_slice(pixels);
            }

            saved += 1;
        }

        if saved > 0 {
            let path = directory.join(format!("all_{label}.png"));

            write_png(&path, width, &combined)?;
            println!("saved {saved} frames: {}", path.display());
        }

        Ok(())
    }
}

/// Writes an 8-bit grayscale PNG of `pixels`, `width` pixels per row.
fn write_png(path: &Path, width: usize, pixels: &[u8]) -> io::Result<()> {
    let height = pixels.len() / width;
    let mut encoder = png::Encoder::new(
        BufWriter::new(File::create(path)?),
        width as u32,
        height as u32,
    );

    encoder.set_color(png::ColorType::Grayscale);
    encoder.set_depth(png::BitDepth::Eight);

    let mut writer = encoder.write_header().map_err(io::Error::other)?;

    writer.write_image_data(pixels).map_err(io::Error::other)
}

fn stream_request(command: u8, data_port: u16) -> [u8; 7] {
    let mut request = [0u8; 7];

    request[..4].copy_from_slice(STREAM_MAGIC);
    request[4] = command;
    request[5..].copy_from_slice(&data_port.to_le_bytes());

    request
}

/// Waits for a DISCOVERY broadcast and returns the C5 address.
fn discover(timeout: Duration) -> io::Result<Option<Ipv4Addr>> {
    // Several receivers may listen on the discovery port at once.
    let socket = Socket::new(Domain::IPV4, Type::DGRAM, Some(Protocol::UDP))?;

    socket.set_reuse_address(true)?;
    socket.bind(&SocketAddr::from((Ipv4Addr::UNSPECIFIED, DISCOVERY_PORT)).into())?;

    let socket: UdpSocket = socket.into();

    socket.set_read_timeout(Some(RECEIVE_TIMEOUT))?;

    let deadline = Instant::now() + timeout;
    let mut buffer = [0u8; 2048];

    while Instant::now() < deadline {
        let (length, source) = match socket.recv_from(&mut buffer) {
            Ok(received) => received,
            Err(error) if matches!(error.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {
                continue;
            }
            Err(error) => return Err(error),
        };

        let SocketAddr::V4(source) = source else {
            continue;
        };

        if let Ok(decoded) = decode_s2c(&buffer[..length])
            && let S2C::Discovery {
                device_id, name, ..
            } = decoded.message
        {
            let id: String = device_id
                .0
                .iter()
                .map(|byte| format!("{byte:02x}"))
                .collect();

            println!("DISCOVERY from {}: device {id}, name '{name}'", source.ip());
            return Ok(Some(*source.ip()));
        }
    }

    Ok(None)
}

fn data_socket(port: u16) -> io::Result<UdpSocket> {
    let socket = Socket::new(Domain::IPV4, Type::DGRAM, Some(Protocol::UDP))?;

    socket.set_recv_buffer_size(RECEIVE_BUFFER_BYTES)?;
    socket.bind(&SocketAddr::from((Ipv4Addr::UNSPECIFIED, port)).into())?;

    let socket: UdpSocket = socket.into();

    socket.set_read_timeout(Some(RECEIVE_TIMEOUT))?;
    Ok(socket)
}

fn main() -> io::Result<()> {
    let args = Args::parse();

    let c5 = match args.c5 {
        Some(address) => address,
        None => {
            println!("waiting for a C5 DISCOVERY on UDP port {DISCOVERY_PORT}...");

            match discover(Duration::from_secs_f64(args.discovery_timeout))? {
                Some(address) => address,
                None => {
                    println!(
                        "no DISCOVERY received; check the Wi-Fi link and the firewall, or pass --c5 ADDRESS"
                    );
                    return Ok(());
                }
            }
        }
    };

    let save = args.save_interval > 0.0;

    if save {
        fs::create_dir_all(&args.out)?;
    }

    let socket = data_socket(args.data_port)?;
    let data_port = socket.local_addr()?.port();
    let control = SocketAddrV4::new(c5, CONTROL_PORT);
    let command = if args.no_capture {
        COMMAND_STREAM
    } else {
        COMMAND_CAPTURE
    };

    println!(
        "receiving records on UDP port {data_port} from {c5}, {}; frames go to {}",
        if args.no_capture {
            "AG32 capture not requested"
        } else {
            "with camera capture"
        },
        if save {
            args.out.display().to_string()
        } else {
            "nowhere".into()
        }
    );

    // Ctrl+C ends the loop, so the stop request and the totals still go out.
    let running = Arc::new(AtomicBool::new(true));
    let handler_flag = Arc::clone(&running);

    ctrlc::set_handler(move || handler_flag.store(false, Ordering::Relaxed))
        .map_err(io::Error::other)?;

    let mut receiver = Receiver::default();
    let mut buffer = [0u8; 2048];

    let start = Instant::now();
    let limit = (args.seconds > 0.0).then(|| Duration::from_secs_f64(args.seconds));
    let save_period = save.then(|| Duration::from_secs_f64(args.save_interval));
    let mut next_request = start;
    let mut next_report = start + REPORT_PERIOD;
    let mut next_save = start + REPORT_PERIOD * 2;
    let mut reported_bytes = 0;

    while running.load(Ordering::Relaxed) && limit.is_none_or(|limit| start.elapsed() < limit) {
        let now = Instant::now();

        if now >= next_request {
            socket.send_to(&stream_request(command, data_port), control)?;
            next_request = now + REQUEST_PERIOD;
        }

        if now >= next_report {
            let megabits = (receiver.bytes - reported_bytes) as f64 * 8.0 / 1e6;

            receiver.report(now - start, megabits);
            reported_bytes = receiver.bytes;
            next_report += REPORT_PERIOD;
        }

        if let Some(period) = save_period
            && now >= next_save
        {
            receiver.save_frames(&args.out, &format!("{:05}s", (now - start).as_secs()))?;
            next_save = now + period;
        }

        match socket.recv_from(&mut buffer) {
            Ok((length, SocketAddr::V4(source))) if *source.ip() == c5 => {
                receiver.record(&buffer[..length])
            }
            Ok(_) => {}
            Err(error) if matches!(error.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {}

            // Windows reports an ICMP port unreachable for an earlier send this way.
            Err(error) if error.kind() == ErrorKind::ConnectionReset => {}
            Err(error) => return Err(error),
        }
    }

    socket.send_to(&stream_request(COMMAND_STOP, data_port), control)?;

    receiver.print_totals(start.elapsed());

    if save {
        receiver.save_frames(&args.out, "last")?;
    }

    Ok(())
}

// FRAME_PIXELS is the decoder's frame size; the PNG writer assumes square frames.
const _: () = assert!(FRAME_PIXELS == FRAME_SIZE * FRAME_SIZE);
