//! Leaving one device for another, and traffic that is none of the client's
//! business.

mod common;

use std::net::{SocketAddr, UdpSocket};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use client::{Client, format_device_id};
use common::*;
use protocol::{CaptureState, DeviceId, LogArea, LogChunk};
use sim::{FaultConfig, SimHandle};

const LIMIT: Duration = Duration::from_secs(8);

/// The id of the second simulator.
const OTHER_ID: DeviceId = DeviceId([0x5a; 8]);

/// Whether `client` lists the device `id`.
fn sees(client: &Client, id: DeviceId) -> bool {
    let id = format_device_id(&id);

    client
        .devices()
        .iter()
        .any(|d| d.device_id == id && d.discovered)
}

/// Two simulators and a client connected to the first one. The simulators wait
/// long for a silent PC, so only a DISCONNECT frees them within a test.
async fn two_devices(dir: &TempDir) -> (SimHandle, SimHandle, Client) {
    let port = reserve_port();
    let first = start_sim(port, None, |c| c.idle_timeout_ms = 60_000);
    let second = start_sim(port, None, |c| {
        c.device_id = OTHER_ID;
        c.idle_timeout_ms = 60_000;
    });
    let client = start_client(dir.path(), port, first.control_addr(), |_| {}).await;

    wait_for(LIMIT, "both simulators to be listed", || {
        sees(&client, sim_id()) && sees(&client, OTHER_ID)
    })
    .await;
    client
        .pair(sim_id(), KEY.to_owned(), false)
        .await
        .expect("pair the first device");

    (first, second, client)
}

/// The files saved for the device `id`, sorted.
fn saved_logs(dir: &TempDir, id: DeviceId) -> Vec<String> {
    let path = dir.path().join("device-logs").join(format_device_id(&id));
    let Ok(entries) = std::fs::read_dir(path) else {
        return Vec::new();
    };
    let mut names: Vec<String> = entries
        .map(|entry| {
            entry
                .expect("entry")
                .file_name()
                .to_string_lossy()
                .into_owned()
        })
        .collect();
    names.sort();

    names
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn switching_devices_frees_the_one_left() {
    // Property: connecting to another device ends the current connection with
    // DISCONNECT, so the device left stops capturing and is free at once
    // instead of after its idle timeout.
    let dir = TempDir::new("switch");
    let (first, second, client) = two_devices(&dir).await;
    client.start_capture().await.expect("start capture");

    client
        .pair(OTHER_ID, KEY.to_owned(), false)
        .await
        .expect("pair the second device");

    assert!(second.stats().connected);
    wait_for(
        Duration::from_secs(1),
        "the first device to be free",
        || {
            let stats = first.stats();

            !stats.connected && stats.capture_state == CaptureState::Stopped
        },
    )
    .await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_connected_device_can_be_paired_again() {
    // Property: pairing the device this PC is connected to does not run into
    // this PC's own connection; no takeover is needed.
    let dir = TempDir::new("pair-again");
    let (first, _second, client) = two_devices(&dir).await;

    client
        .pair(sim_id(), KEY.to_owned(), false)
        .await
        .expect("pair again");

    assert!(is_connected(&client));
    assert_eq!(first.stats().handshakes_accepted, 2);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_pushed_log_stays_with_the_device_that_pushed_it() {
    // Property: when the user switches devices while the lost chunks of a
    // pushed log are read again, the log is saved for the device it came from,
    // not for the new one.
    let dir = TempDir::new("pushed-log");
    let (first, second, client) = two_devices(&dir).await;

    // The last chunk arrives, the one before it does not, and the device does
    // not answer when it is asked for: silent, it still sends but hears nothing.
    first.set_faults(FaultConfig {
        silent: true,
        ..FaultConfig::default()
    });
    first.push_log_chunk(LogChunk {
        area: LogArea::PreviousBoot,
        end: true,
        generation: 3,
        offset: 10,
        total: 20,
        data: vec![0; 10],
    });
    tokio::time::sleep(Duration::from_millis(100)).await;

    client
        .pair(OTHER_ID, KEY.to_owned(), false)
        .await
        .expect("pair the second device");

    wait_for(LIMIT, "the log to be saved", || {
        !saved_logs(&dir, sim_id()).is_empty() || !saved_logs(&dir, OTHER_ID).is_empty()
    })
    .await;
    assert_eq!(saved_logs(&dir, OTHER_ID), Vec::<String>::new());
    assert!(second.stats().connected);
}

/// Sends datagrams larger than any of the protocol to `targets` until dropped.
struct Flood {
    stop: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Flood {
    fn start(targets: Vec<SocketAddr>) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let thread = std::thread::spawn({
            let stop = Arc::clone(&stop);
            move || {
                let socket = UdpSocket::bind("127.0.0.1:0").expect("bind the flood socket");
                let datagram = [0u8; 3000];

                while !stop.load(Ordering::Relaxed) {
                    for target in &targets {
                        let _ = socket.send_to(&datagram, target);
                    }
                    std::thread::sleep(Duration::from_millis(2));
                }
            }
        });

        Self {
            stop,
            thread: Some(thread),
        }
    }
}

impl Drop for Flood {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn oversized_datagrams_do_not_hold_the_client_up() {
    // Property: datagrams larger than any of the protocol, which any host on
    // the network can send, are dropped without slowing discovery or requests.
    let dir = TempDir::new("oversized");
    let (discovery, control, data) = (reserve_port(), reserve_port(), reserve_port());
    let on_loopback = |port| SocketAddr::from(([127, 0, 0, 1], port));
    let sim = start_sim(discovery, None, |_| {});
    let client = start_client(dir.path(), discovery, sim.control_addr(), |c| {
        c.control_bind = on_loopback(control);
        c.data_bind = on_loopback(data);
    })
    .await;
    let _flood = Flood::start([discovery, control, data].map(on_loopback).to_vec());

    wait_for(LIMIT, "the simulator to be listed", || sees_sim(&client)).await;
    client
        .pair(sim_id(), KEY.to_owned(), false)
        .await
        .expect("pair");

    let started = Instant::now();
    for _ in 0..20 {
        client.device_info().await.expect("device info");
    }
    let elapsed = started.elapsed();

    assert!(elapsed < Duration::from_millis(1000), "took {elapsed:?}");
    assert!(is_connected(&client));
}
