//! The capture profile against the simulator: the push on connect and the save
//! on the device (feature `embedded-sim`).
#![cfg(feature = "embedded-sim")]

use std::net::{SocketAddr, UdpSocket};
use std::path::PathBuf;
use std::time::{Duration, Instant};

use client::{Client, ClientConfig, SessionState, Timing, format_device_id};
use lunatrack_lib::profile::{CaptureProfiles, DeviceCopy, SyncPhase, read_all};
use protocol::{ConfigEntry, ConfigOp, Configure, TARGET_GLOBAL, capture_param as cp};
use sim::{SimConfig, SimHandle, Simulator};

const LIMIT: Duration = Duration::from_secs(8);

/// A fresh directory under the OS temp directory, removed on drop.
struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> Self {
        let nanos = Instant::now().elapsed().as_nanos();
        let dir =
            std::env::temp_dir().join(format!("lunatrack-{tag}-{}-{nanos}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("temp dir");

        Self(dir)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A free loopback UDP port.
fn free_port() -> u16 {
    let socket = UdpSocket::bind("127.0.0.1:0").expect("bind");

    socket.local_addr().expect("addr").port()
}

/// A simulator and a client paired and connected to it.
async fn connected_pair(dir: &TempDir) -> (SimHandle, Client) {
    let port = free_port();
    let sim = Simulator::spawn(SimConfig {
        control_bind: "127.0.0.1:0".parse().expect("address"),
        discovery_target: SocketAddr::from(([127, 0, 0, 1], port)),
        discovery_interval_ms: 200,
        command_delay_ms: 5,
        idle_timeout_ms: 1500,
        fps: Some(20.0),
        ..SimConfig::default()
    })
    .expect("spawn simulator");

    let client = Client::start(ClientConfig {
        discovery_bind: SocketAddr::from(([127, 0, 0, 1], port)),
        probe_target: sim.control_addr(),
        control_bind: "127.0.0.1:0".parse().expect("address"),
        data_bind: "127.0.0.1:0".parse().expect("address"),
        pc_name: "test-pc".to_owned(),
        state_dir: dir.0.join("client"),
        timing: Timing {
            retransmit_ms: vec![50, 100, 200, 400],
            ..Timing::default()
        },
        ..ClientConfig::default()
    })
    .await
    .expect("start client");

    let id = format_device_id(&sim::DEFAULT_DEVICE_ID);
    let deadline = Instant::now() + LIMIT;
    while !client
        .devices()
        .iter()
        .any(|d| d.device_id == id && d.discovered)
    {
        assert!(Instant::now() < deadline, "the simulator was not listed");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }

    client
        .pair(
            sim::DEFAULT_DEVICE_ID,
            sim::DEFAULT_TEST_KEY.to_owned(),
            false,
        )
        .await
        .expect("pair");
    assert!(matches!(
        client.session().state,
        SessionState::Connected { .. }
    ));

    (sim, client)
}

async fn set(client: &Client, entries: Vec<ConfigEntry>) -> Configure {
    client
        .configure_capture(Configure {
            op: ConfigOp::Set,
            entries,
        })
        .await
        .expect("SET")
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_profile_wins_on_connect_and_a_new_device_gives_its_values() {
    // Property: a device without a profile keeps its values and they become
    // the profile; later the profile's values replace what the device runs.
    let dir = TempDir::new("profile-sync");
    let (_sim, client) = connected_pair(&dir).await;
    let device = client.session().device_id.expect("device id");
    let profiles = CaptureProfiles::new(&dir.0);

    // First sight: the device's values are adopted, nothing is sent.
    set(&client, vec![ConfigEntry::numeric(cp::GAIN, 0, 32)]).await;
    profiles.begin(&device);
    assert!(profiles.sync(&client, &device).await);
    assert_eq!(profiles.view().sync, SyncPhase::Synced);
    assert_eq!(read_all(&client).await.expect("read")[&(cp::GAIN, 0)], 32);

    // This PC changes values; the device then loses them, as after a restart
    // with another PC's settings.
    let reply = set(
        &client,
        vec![
            ConfigEntry::numeric(cp::GAIN, 0, 40),
            ConfigEntry::numeric(cp::FLIP_X, 1, 1),
        ],
    )
    .await;
    assert!(profiles.adopt_reply(&reply.entries));

    let reply = set(
        &client,
        vec![
            ConfigEntry::numeric(cp::LED_POLICY, TARGET_GLOBAL, 2),
            ConfigEntry::numeric(cp::ROI_SCALE, 2, 1),
            ConfigEntry::numeric(cp::ROI_X, 2, 100),
            ConfigEntry::numeric(cp::ROI_Y, 2, 50),
        ],
    )
    .await;
    assert!(profiles.adopt_reply(&reply.entries));

    set(
        &client,
        vec![
            ConfigEntry::numeric(cp::GAIN, 0, 20),
            ConfigEntry::numeric(cp::FLIP_X, 1, 0),
        ],
    )
    .await;
    set(
        &client,
        vec![
            ConfigEntry::numeric(cp::LED_POLICY, TARGET_GLOBAL, 1),
            ConfigEntry::numeric(cp::ROI_SCALE, 2, 0),
        ],
    )
    .await;

    // The next push brings back every value of the profile, the window whole.
    profiles.begin(&device);
    assert!(profiles.sync(&client, &device).await);

    let now = read_all(&client).await.expect("read");
    assert_eq!(now[&(cp::GAIN, 0)], 40);
    assert_eq!(now[&(cp::FLIP_X, 1)], 1);
    assert_eq!(now[&(cp::LED_POLICY, TARGET_GLOBAL)], 2);
    assert_eq!(now[&(cp::ROI_SCALE, 2)], 1);
    assert_eq!(now[&(cp::ROI_X, 2)], 100);
    assert_eq!(now[&(cp::ROI_Y, 2)], 50);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn saving_on_the_device_records_its_copy() {
    // Property: the copy is unknown until a save, the same right after it, and
    // older once this PC changes a value again; the profile file keeps it all.
    let dir = TempDir::new("profile-save");
    let (_sim, client) = connected_pair(&dir).await;
    let device = client.session().device_id.expect("device id");
    let profiles = CaptureProfiles::new(&dir.0);

    profiles.begin(&device);
    assert!(profiles.sync(&client, &device).await);
    assert_eq!(profiles.view().device_copy, DeviceCopy::Unknown);

    profiles.save_to_device(&client).await.expect("save");
    assert_eq!(profiles.view().device_copy, DeviceCopy::Same);

    let reply = set(&client, vec![ConfigEntry::numeric(cp::CONTRAST, 1, 120)]).await;
    assert!(profiles.adopt_reply(&reply.entries));
    assert_eq!(profiles.view().device_copy, DeviceCopy::Older);

    // A new start of the app reads the same profile back.
    let again = CaptureProfiles::new(&dir.0);
    again.begin(&device);
    assert!(again.sync(&client, &device).await);
    assert_eq!(again.view().device_copy, DeviceCopy::Older);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn replies_before_the_push_stay_out_of_the_profile() {
    // Property: until the push of this connection ends, a reply is not this
    // PC's wish and changes nothing.
    let dir = TempDir::new("profile-gate");
    let (_sim, client) = connected_pair(&dir).await;
    let device = client.session().device_id.expect("device id");
    let profiles = CaptureProfiles::new(&dir.0);

    profiles.begin(&device);
    let reply = set(&client, vec![ConfigEntry::numeric(cp::GAIN, 0, 50)]).await;

    assert!(!profiles.adopt_reply(&reply.entries));
}
