//! Turbo mode bench run: every frame rate preset in both scales on the chosen
//! cameras, each held for a while, with the decoded rate measured over the whole
//! hold and compared with the device's own `FRAME_RATE`.
//!
//! Uses the pairing the app stored, so close the app first:
//! `cargo run -p client --release --example turbo_bench -- STATE_DIR [SECONDS] [CAMERAS]`
//! with STATE_DIR the app's config directory (`dev.renna.lunatrack` under the
//! roaming application data), SECONDS per run (600) and CAMERAS like `0,2`.
//! The capture settings in effect at the start are restored at the end.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use client::{Client, ClientConfig, SessionState, StatsView};
use protocol::{ConfigEntry, ConfigOp, Configure, DeviceId, StatusResult, capture_param as cp};

/// Time for capture to settle after a restart before counting starts.
const SETTLE: Duration = Duration::from_secs(15);
const POLL: Duration = Duration::from_millis(500);

/// Parameters a run changes, restored at the end.
const TOUCHED: [u8; 6] = [
    cp::ROI_SCALE,
    cp::ROI_X,
    cp::ROI_Y,
    cp::FPS_TARGET,
    cp::FPS_UNLOCK,
    cp::TURBO_ENABLE,
];

const SCALES: [(i32, &str); 2] = [(0, "Wide"), (1, "Zoom")];
const PRESETS: [i32; 4] = [0, 30, 45, 60];

struct Snapshot {
    at: Instant,
    stats: StatsView,
    status: StatusResult,
}

#[tokio::main(flavor = "multi_thread", worker_threads = 4)]
async fn main() {
    tracing_subscriber::fmt()
        .with_env_filter("warn")
        .with_writer(std::io::stderr)
        .init();

    let mut args = std::env::args().skip(1);
    let state_dir = PathBuf::from(args.next().expect("STATE_DIR"));
    let seconds: u64 = args.next().map_or(600, |s| s.parse().expect("SECONDS"));
    let cameras: Vec<u8> = args.next().map_or_else(
        || vec![0, 2],
        |s| s.split(',').map(|c| c.parse().expect("CAMERAS")).collect(),
    );
    let hold = Duration::from_secs(seconds);

    let client = Client::start(ClientConfig {
        state_dir,
        pc_name: "turbo-bench".to_owned(),
        ..ClientConfig::default()
    })
    .await
    .expect("client start");

    connect(&client).await;

    let saved = get(&client, &cameras).await;
    println!("saved settings: {}", describe(&saved));

    println!(
        "scale preset | cam FRAME_RATE readout | measured fps  deviation | decoded discarded | lost | C5 dropped | restarts"
    );

    for (scale, scale_name) in SCALES {
        for preset in PRESETS {
            let mut entries = vec![ConfigEntry::numeric(
                cp::TURBO_ENABLE,
                protocol::TARGET_GLOBAL,
                1,
            )];
            for &camera in &cameras {
                entries.push(ConfigEntry::numeric(cp::ROI_SCALE, camera, scale));
                entries.push(ConfigEntry::numeric(cp::FPS_TARGET, camera, preset));
            }

            let outcome = client.set_capture_restarting(entries).await.expect("STOP");
            if let Err(error) = &outcome.set {
                println!("{scale_name} {preset}: SET refused: {error}");
                continue;
            }
            if !matches!(outcome.restart, Some(Ok(_))) {
                // Capture was stopped (first run) or did not come back.
                client.start_capture().await.expect("START_CAPTURE");
            }

            tokio::time::sleep(SETTLE).await;
            let rates = get_rates(&client, &cameras).await;
            let start = snapshot(&client).await;
            tokio::time::sleep(hold).await;
            let end = snapshot(&client).await;

            report(scale_name, preset, &rates, &start, &end);
        }
    }

    let _ = client.set_capture_restarting(saved).await;
    println!("restored saved settings");
    client.shutdown().await;
}

/// Waits for the app's device to connect (auto-connect, or the first paired device).
async fn connect(client: &Client) {
    let deadline = Instant::now() + Duration::from_secs(60);

    while Instant::now() < deadline {
        if matches!(client.session().state, SessionState::Connected { .. }) {
            println!("connected to {:?}", client.session().device_name);
            return;
        }

        if let Some(device) = client.devices().into_iter().find(|d| d.discovered)
            && let Some(id) = parse_id(&device.device_id)
        {
            match client.connect(id, true).await {
                Ok(()) => continue,
                Err(error) => eprintln!("connect failed: {error}"),
            }
        }
        tokio::time::sleep(Duration::from_secs(1)).await;
    }
    panic!("no device connected within 60 s");
}

fn parse_id(hex: &str) -> Option<DeviceId> {
    let mut id = [0u8; 8];
    for (i, byte) in id.iter_mut().enumerate() {
        *byte = u8::from_str_radix(hex.get(i * 2..i * 2 + 2)?, 16).ok()?;
    }
    Some(DeviceId(id))
}

async fn get(client: &Client, cameras: &[u8]) -> Vec<ConfigEntry> {
    let mut entries = vec![ConfigEntry::numeric(
        cp::TURBO_ENABLE,
        protocol::TARGET_GLOBAL,
        0,
    )];
    for &camera in cameras {
        for param in TOUCHED.iter().copied().filter(|&p| p != cp::TURBO_ENABLE) {
            entries.push(ConfigEntry::numeric(param, camera, 0));
        }
    }
    configure(client, entries).await
}

/// FRAME_RATE and READOUT_MODE of each camera.
async fn get_rates(client: &Client, cameras: &[u8]) -> Vec<(u8, i32, i32)> {
    let mut entries = Vec::new();
    for &camera in cameras {
        entries.push(ConfigEntry::numeric(cp::FRAME_RATE, camera, 0));
        entries.push(ConfigEntry::numeric(cp::READOUT_MODE, camera, 0));
    }
    let values = configure(client, entries).await;

    cameras
        .iter()
        .map(|&camera| {
            let value = |param| {
                values.iter().find_map(|e| match e {
                    ConfigEntry::Numeric {
                        param: p,
                        target,
                        value,
                    } if *p == param && *target == camera => Some(*value),
                    _ => None,
                })
            };
            (
                camera,
                value(cp::FRAME_RATE).unwrap_or(0),
                value(cp::READOUT_MODE).unwrap_or(-1),
            )
        })
        .collect()
}

async fn configure(client: &Client, entries: Vec<ConfigEntry>) -> Vec<ConfigEntry> {
    client
        .configure_capture(Configure {
            op: ConfigOp::Get,
            entries,
        })
        .await
        .expect("GET")
        .entries
}

async fn snapshot(client: &Client) -> Snapshot {
    let status = loop {
        match client.status().await {
            Ok(status) => break status,
            Err(error) => {
                eprintln!("STATUS failed: {error}");
                tokio::time::sleep(POLL).await;
            }
        }
    };
    Snapshot {
        at: Instant::now(),
        stats: client.stats(),
        status,
    }
}

fn report(scale: &str, preset: i32, rates: &[(u8, i32, i32)], start: &Snapshot, end: &Snapshot) {
    let seconds = (end.at - start.at).as_secs_f64();
    let dropped = end.status.dropped.wrapping_sub(start.status.dropped);
    let restarts = end
        .stats
        .control
        .restarts
        .saturating_sub(start.stats.control.restarts);

    for &(camera, frame_rate, readout) in rates {
        let stream = |s: &StatsView| s.streams.iter().find(|x| x.stream == camera).cloned();
        let (Some(a), Some(b)) = (stream(&start.stats), stream(&end.stats)) else {
            println!("{scale} {preset} | cam {camera}: no stream");
            continue;
        };
        // Counters are per connection; a reconnect makes them go back.
        let decoded = b.frames_decoded.saturating_sub(a.frames_decoded);
        let discarded = b.frames_discarded.saturating_sub(a.frames_discarded);
        let lost = b.chunks_lost.saturating_sub(a.chunks_lost);
        let measured = decoded as f64 / seconds;
        let expected = f64::from(frame_rate) / 100.0;
        let deviation = if expected > 0.0 {
            (measured / expected - 1.0) * 100.0
        } else {
            f64::NAN
        };

        println!(
            "{scale} {preset:>3} | cam {camera} {expected:7.2} mode {readout} | {measured:7.2} {deviation:+6.2} % | {decoded} {discarded} | {lost} | {dropped} | {restarts}"
        );
    }
}

fn describe(entries: &[ConfigEntry]) -> String {
    entries
        .iter()
        .filter_map(|e| match e {
            ConfigEntry::Numeric {
                param,
                target,
                value,
            } => Some(format!("0x{param:02X}@{target}={value}")),
            ConfigEntry::Text { .. } => None,
        })
        .collect::<Vec<_>>()
        .join(" ")
}
