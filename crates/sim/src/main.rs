//! `sim`: runs the fake ESP32-C5 until the process is killed (Ctrl+C).

use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use clap::Parser;
use sim::{
    CameraBehavior, DEFAULT_CONTROL_PORT, DEFAULT_DEVICE_ID, FaultConfig, LogSink, SimConfig,
    SimError, Simulator, UpdateOutcome, generate_key, parse_device_id,
};

/// How often the stats line is printed.
const STATS_PERIOD: Duration = Duration::from_secs(2);

/// The cycle of a camera with a loose cable, and how much of it it works. The
/// silent part is long enough to see the reconnection and then the fault.
const LOOSE_PERIOD_S: u64 = 18;
const LOOSE_CONNECTED_S: u64 = 10;

/// Command line of the simulator.
#[derive(Parser, Debug)]
#[command(version, about = "Fake ESP32-C5 for testing the PC app (control v2)")]
struct Args {
    /// Device key (16 to 63 bytes). Required unless --generate-key is given.
    #[arg(long, required_unless_present = "generate_key")]
    key: Option<String>,

    /// Generate a fresh random key, print it and use it.
    #[arg(long, conflicts_with = "key")]
    generate_key: bool,

    /// Device id as 16 hexadecimal digits.
    #[arg(long, value_name = "HEX16")]
    device_id: Option<String>,

    /// Device name announced in DISCOVERY.
    #[arg(long, default_value = "lunatrack-sim")]
    name: String,

    /// UDP control port to listen on.
    #[arg(long, default_value_t = DEFAULT_CONTROL_PORT)]
    control_port: u16,

    /// Where DISCOVERY is sent (default: the broadcast address, port 47530).
    #[arg(long, value_name = "IP:PORT")]
    discovery_target: Option<SocketAddr>,

    /// Session store file (default: sessions are kept in memory only).
    #[arg(long, value_name = "PATH")]
    session_store: Option<PathBuf>,

    /// Frames per second of every camera (default: each camera's FRAME_RATE,
    /// 24.6 at the default settings).
    #[arg(long)]
    fps: Option<f32>,

    /// Make a camera (0 to 2) dead: it sends no data, and the AG32 leaves it
    /// out of capture 500 ms after a start, tries to reconnect it and faults it
    /// 2.5 s later. May be repeated.
    #[arg(long, value_name = "CAMERA", value_parser = clap::value_parser!(u8).range(0..=2))]
    dead_camera: Vec<u8>,

    /// Make a camera (0 to 2) fail its bring-up: faulted from boot and silent,
    /// which the PC learns only from STATUS. May be repeated.
    #[arg(long, value_name = "CAMERA", value_parser = clap::value_parser!(u8).range(0..=2))]
    failed_camera: Vec<u8>,

    /// Give a camera (0 to 2) a loose cable: it works for 10 s and then sends
    /// nothing for 8 s, over and over. May be repeated.
    #[arg(long, value_name = "CAMERA", value_parser = clap::value_parser!(u8).range(0..=2))]
    loose_camera: Vec<u8>,

    /// Simulated AG32 latency of START/STOP/RESTART, in milliseconds.
    #[arg(long, default_value_t = 30)]
    command_delay_ms: u64,

    /// Connection idle timeout in milliseconds.
    #[arg(long, default_value_t = 5000)]
    idle_timeout_ms: u64,

    /// Boot value of DATA_ENCRYPTION: 0 off, 1 allowed (the PC may ask), 2
    /// required.
    #[arg(long, default_value_t = 1, value_parser = clap::value_parser!(u8).range(0..=2))]
    data_encryption: u8,

    /// Silence after ENTER_SETUP or FACTORY_RESET, in milliseconds.
    #[arg(long, default_value_t = 3000)]
    setup_silence_ms: u64,

    /// Self-test time of an updated image after REBOOT, in milliseconds.
    #[arg(long, default_value_t = 1000)]
    self_test_ms: u64,

    /// Make the self-test of an updated image fail (the update rolls back).
    #[arg(long)]
    rollback_updates: bool,

    /// Probability that a data record is dropped.
    #[arg(long, default_value_t = 0.0)]
    drop_rate: f64,

    /// Probability that a data record is sent twice.
    #[arg(long, default_value_t = 0.0)]
    duplicate_rate: f64,

    /// Probability that a data record swaps places with the next one.
    #[arg(long, default_value_t = 0.0)]
    reorder_rate: f64,

    /// Probability that a data record is sent with a bad CRC.
    #[arg(long, default_value_t = 0.0)]
    crc_corrupt_rate: f64,

    /// Probability that a payload bit is flipped with the CRC repaired.
    #[arg(long, default_value_t = 0.0)]
    bit_flip_rate: f64,

    /// Probability that a control response is lost.
    #[arg(long, default_value_t = 0.0)]
    drop_control_reply_rate: f64,

    /// Ignore all control packets (the PC sees the device go offline).
    #[arg(long)]
    silent: bool,

    /// Seed of the fault injection RNG.
    #[arg(long, default_value_t = 1)]
    seed: u64,
}

/// Builds the library configuration from the command line.
fn build_config(args: Args) -> Result<SimConfig, SimError> {
    let key = match args.key {
        Some(key) => key,
        None => {
            let key = generate_key();
            println!("generated key: {key}");
            key
        }
    };

    let device_id = match &args.device_id {
        Some(text) => parse_device_id(text)?,
        None => DEFAULT_DEVICE_ID,
    };

    let (dead_cameras, failed_cameras) = (args.dead_camera, args.failed_camera);

    let mut config = SimConfig {
        key,
        device_id,
        name: args.name,
        control_bind: SocketAddr::new(IpAddr::V4(Ipv4Addr::UNSPECIFIED), args.control_port),
        session_store: args.session_store,
        fps: args.fps,
        command_delay_ms: args.command_delay_ms,
        idle_timeout_ms: args.idle_timeout_ms,
        data_encryption: args.data_encryption,
        setup_silence_ms: args.setup_silence_ms,
        self_test_ms: args.self_test_ms,
        update_outcome: if args.rollback_updates {
            UpdateOutcome::Rollback
        } else {
            UpdateOutcome::Confirm
        },
        faults: FaultConfig {
            drop_rate: args.drop_rate,
            duplicate_rate: args.duplicate_rate,
            reorder_rate: args.reorder_rate,
            crc_corrupt_rate: args.crc_corrupt_rate,
            bit_flip_rate: args.bit_flip_rate,
            drop_control_reply_rate: args.drop_control_reply_rate,
            silent: args.silent,
        },
        seed: args.seed,
        log: Some(LogSink(Arc::new(|line| eprintln!("sim: {line}")))),
        ..SimConfig::default()
    };

    if let Some(target) = args.discovery_target {
        config.discovery_target = target;
    }

    for camera in dead_cameras {
        config.cameras[usize::from(camera)] = CameraBehavior::NoFrames;
    }
    for camera in failed_cameras {
        config.cameras[usize::from(camera)] = CameraBehavior::BringUpFailed;
    }

    Ok(config)
}

fn main() -> ExitCode {
    let args = Args::parse();
    let loose_cameras = args.loose_camera.clone();

    let handle = match build_config(args).and_then(Simulator::spawn) {
        Ok(handle) => handle,
        Err(error) => {
            eprintln!("sim: {error}");
            return ExitCode::FAILURE;
        }
    };

    eprintln!("sim: control socket on {}", handle.control_addr());

    // Ctrl+C terminates the process; the loop only reports.
    let started = Instant::now();
    loop {
        thread::sleep(STATS_PERIOD);

        let connected = started.elapsed().as_secs() % LOOSE_PERIOD_S < LOOSE_CONNECTED_S;
        for camera in &loose_cameras {
            handle.set_camera(
                usize::from(*camera),
                if connected {
                    CameraBehavior::Working
                } else {
                    CameraBehavior::NoFrames
                },
            );
        }

        let stats = handle.stats();
        eprintln!(
            "sim: connected={} state={:?} epoch={} sent={:?} dropped_ctl={}",
            stats.connected,
            stats.capture_state,
            stats.epoch,
            stats.records_sent,
            stats.control_dropped
        );
    }
}
