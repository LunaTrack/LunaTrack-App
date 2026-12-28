//! The capture profile against the simulator: the push on connect and the save
//! on the device (feature `embedded-sim`).
#![cfg(feature = "embedded-sim")]

use std::net::{SocketAddr, UdpSocket};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use client::{Client, ClientConfig, SessionState, Timing, format_device_id};
use lunatrack_lib::profile::{self, CaptureProfiles, DeviceCopy, ProfileBook, SyncPhase, read_all};
use lunatrack_lib::settings::CameraCrop;
use protocol::{ConfigEntry, ConfigOp, Configure, TARGET_GLOBAL, capture_param as cp};
use sim::{FaultConfig, SimConfig, SimHandle, Simulator};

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

/// A simulator at `control` that announces itself to `port`. It keeps its
/// sessions in `dir`, so a second one there is the same device after a restart.
fn start_sim(dir: &TempDir, port: u16, control: SocketAddr) -> SimHandle {
    Simulator::spawn(SimConfig {
        control_bind: control,
        discovery_target: SocketAddr::from(([127, 0, 0, 1], port)),
        discovery_interval_ms: 200,
        session_store: Some(dir.0.join("sim-sessions.json")),
        command_delay_ms: 5,
        idle_timeout_ms: 1500,
        fps: Some(20.0),
        ..SimConfig::default()
    })
    .expect("spawn simulator")
}

/// A simulator and a client paired and connected to it.
async fn connected_pair(dir: &TempDir) -> (SimHandle, Client) {
    let (sim, client, _) = connected_on_port(dir).await;

    (sim, client)
}

/// [`connected_pair`] with the discovery port, for starting the device again.
async fn connected_on_port(dir: &TempDir) -> (SimHandle, Client, u16) {
    let port = free_port();
    let sim = start_sim(dir, port, "127.0.0.1:0".parse().expect("address"));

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

    (sim, client, port)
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
    // the profile, apart from the face camera's flicker, which this app has its
    // own default for; later the profile's values replace what the device runs.
    let dir = TempDir::new("profile-sync");
    let (_sim, client) = connected_pair(&dir).await;
    let device = client.session().device_id.expect("device id");
    let profiles = CaptureProfiles::new(&dir.0);

    // First sight: the device's values are adopted, only the flicker is sent.
    set(&client, vec![ConfigEntry::numeric(cp::GAIN, 0, 32)]).await;
    profiles.begin(&device);
    assert!(profiles.sync(&client, &device).await);
    assert_eq!(profiles.view().sync, SyncPhase::Synced);

    let first = read_all(&client).await.expect("read");
    assert_eq!(first[&(cp::GAIN, 0)], 32);
    assert_eq!(first[&(cp::ANTI_BANDING, 0)], 0);
    assert_eq!(first[&(cp::ANTI_BANDING, 2)], 60);

    // Turned off by the user, it stays off on the next push.
    let reply = set(&client, vec![ConfigEntry::numeric(cp::ANTI_BANDING, 2, 0)]).await;
    assert!(profiles.adopt_reply(&reply.entries));
    profiles.begin(&device);
    assert!(profiles.sync(&client, &device).await);
    assert_eq!(
        read_all(&client).await.expect("read")[&(cp::ANTI_BANDING, 2)],
        0
    );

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

/// Waits until `done` holds, or fails with `what`.
async fn wait_for(what: &str, limit: Duration, mut done: impl FnMut() -> bool) {
    let deadline = Instant::now() + limit;

    while !done() {
        assert!(Instant::now() < deadline, "timed out: {what}");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

/// Replies stop arriving, so every request fails.
fn no_replies() -> FaultConfig {
    FaultConfig {
        drop_control_reply_rate: 1.0,
        ..FaultConfig::default()
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_change_before_the_push_is_sent_by_it() {
    // Property: the user's change counts from the moment the device took it, so
    // the push of this connection does not undo it.
    let dir = TempDir::new("profile-early");
    let (_sim, client) = connected_pair(&dir).await;
    let device = client.session().device_id.expect("device id");
    let profiles = CaptureProfiles::new(&dir.0);

    profiles.begin(&device);
    assert!(profiles.sync(&client, &device).await);

    profiles.begin(&device);
    let reply = set(&client, vec![ConfigEntry::numeric(cp::GAIN, 0, 50)]).await;
    assert!(profiles.adopt_reply(&reply.entries));
    assert!(profiles.sync(&client, &device).await);

    assert_eq!(read_all(&client).await.expect("read")[&(cp::GAIN, 0)], 50);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_failed_push_is_tried_again_and_keeps_changes_made_meanwhile() {
    // Property: while the device stays connected a failed push repeats by
    // itself, and neither a value nor a crop changed in between is lost.
    let dir = TempDir::new("profile-retry");
    let (sim, client) = connected_pair(&dir).await;
    let client = Arc::new(client);
    let device = client.session().device_id.expect("device id");
    let profiles = Arc::new(CaptureProfiles::new(&dir.0));

    let round = profiles.begin(&device);
    assert!(profiles.push_begun(&client, &device, round).await);

    sim.set_faults(no_replies());
    let round = profiles.begin(&device);
    assert!(!profiles.push_begun(&client, &device, round).await);
    assert_eq!(profiles.view().sync, SyncPhase::Failed);

    sim.set_faults(FaultConfig::default());
    let reply = set(&client, vec![ConfigEntry::numeric(cp::GAIN, 0, 50)]).await;
    assert!(profiles.adopt_reply(&reply.entries));

    let crop = CameraCrop {
        width: 120.0,
        ..CameraCrop::default()
    };
    profiles.set_crops([crop; 3]);

    wait_for("the retry", LIMIT, || {
        profiles.view().sync == SyncPhase::Synced
    })
    .await;

    assert_eq!(read_all(&client).await.expect("read")[&(cp::GAIN, 0)], 50);
    assert_eq!(profiles.crops(&device), Some([crop; 3]));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_push_overtaken_by_an_ag32_restart_leaves_the_outcome_to_the_next() {
    // Property: values sent before the restart are gone, so the older push must
    // not report that the device runs the profile.
    let dir = TempDir::new("profile-overtaken");
    let (sim, client) = connected_pair(&dir).await;
    let client = Arc::new(client);
    let device = client.session().device_id.expect("device id");
    let profiles = Arc::new(CaptureProfiles::new(&dir.0));

    sim.set_faults(no_replies());
    profiles.begin(&device);

    let first = tokio::spawn({
        let (profiles, client, device) = (profiles.clone(), client.clone(), device.clone());

        async move { profiles.sync(&client, &device).await }
    });
    tokio::time::sleep(Duration::from_millis(100)).await;

    profiles.begin(&device);
    sim.set_faults(FaultConfig::default());

    assert!(!first.await.expect("the first push"));
    assert_eq!(profiles.view().sync, SyncPhase::Syncing);

    assert!(profiles.sync(&client, &device).await);
    assert_eq!(profiles.view().sync, SyncPhase::Synced);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_retries_stop_when_the_device_disconnects() {
    // Property: a push that failed on one connection never runs after it ended.
    let dir = TempDir::new("profile-retry-stop");
    let (sim, client) = connected_pair(&dir).await;
    let client = Arc::new(client);
    let device = client.session().device_id.expect("device id");
    let profiles = Arc::new(CaptureProfiles::new(&dir.0));

    sim.set_faults(no_replies());
    let round = profiles.begin(&device);
    assert!(!profiles.push_begun(&client, &device, round).await);

    profiles.disconnected();
    sim.set_faults(FaultConfig::default());
    tokio::time::sleep(Duration::from_secs(3)).await;

    assert_eq!(profiles.view().sync, SyncPhase::Idle);
    assert!(ProfileBook::load(&dir.0).devices.is_empty());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn crops_of_another_device_stay_out_until_the_first_push_ends() {
    // Property: before that the crops in effect may belong to the device that
    // was connected last.
    let dir = TempDir::new("profile-crops");
    let (_sim, client) = connected_pair(&dir).await;
    let device = client.session().device_id.expect("device id");
    let profiles = CaptureProfiles::new(&dir.0);

    profiles.begin(&device);
    profiles.set_crops([CameraCrop::default(); 3]);
    assert_eq!(profiles.crops(&device), None);

    assert!(profiles.sync(&client, &device).await);
    profiles.set_crops([CameraCrop::default(); 3]);
    assert_eq!(profiles.crops(&device), Some([CameraCrop::default(); 3]));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_value_the_device_limits_stays_as_the_user_set_it() {
    // Property: the profile keeps the wanted exposure when the device runs
    // another one, and a save still counts as the same settings.
    let dir = TempDir::new("profile-limited");
    let (_sim, client) = connected_pair(&dir).await;
    let device = client.session().device_id.expect("device id");
    let profiles = CaptureProfiles::new(&dir.0);

    profiles.begin(&device);
    assert!(profiles.sync(&client, &device).await);

    // The simulator rounds the exposure to whole rows, which stands in for the
    // limit of the real device.
    profiles.adopt_reply(&[ConfigEntry::numeric(cp::EXPOSURE_US, 0, 8000)]);
    profiles.begin(&device);
    assert!(profiles.sync(&client, &device).await);
    assert_ne!(
        read_all(&client).await.expect("read")[&(cp::EXPOSURE_US, 0)],
        8000
    );

    profiles.save_to_device(&client).await.expect("save");

    let book = ProfileBook::load(&dir.0);
    assert_eq!(book.devices[&device].values()[&(cp::EXPOSURE_US, 0)], 8000);
    assert_eq!(profiles.view().device_copy, DeviceCopy::Same);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_test_pattern_is_neither_saved_nor_kept_on_the_next_connection() {
    // Property: a save leaves the pattern on screen but out of the boot
    // defaults, and the next push turns it off.
    let dir = TempDir::new("profile-pattern");
    let (_sim, client) = connected_pair(&dir).await;
    let device = client.session().device_id.expect("device id");
    let profiles = CaptureProfiles::new(&dir.0);
    let pattern = (cp::TEST_PATTERN, 1);

    profiles.begin(&device);
    assert!(profiles.sync(&client, &device).await);

    let reply = set(
        &client,
        vec![
            ConfigEntry::numeric(cp::TEST_PATTERN, 1, 1),
            ConfigEntry::numeric(cp::GAIN, 1, 44),
        ],
    )
    .await;
    assert!(profiles.adopt_reply(&reply.entries));

    profiles.save_to_device(&client).await.expect("save");
    assert_eq!(read_all(&client).await.expect("read")[&pattern], 1);

    // A restart brings back the saved values.
    client.reboot().await.expect("reboot");
    wait_for("the reconnection", Duration::from_secs(20), || {
        matches!(client.session().state, SessionState::Connected { .. })
    })
    .await;

    let booted = read_all(&client).await.expect("read");
    assert_eq!(booted[&pattern], 0);
    assert_eq!(booted[&(cp::GAIN, 1)], 44);

    set(&client, vec![ConfigEntry::numeric(cp::TEST_PATTERN, 1, 1)]).await;
    profiles.begin(&device);
    assert!(profiles.sync(&client, &device).await);
    assert_eq!(read_all(&client).await.expect("read")[&pattern], 0);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn capture_goes_on_with_the_profile_after_a_short_loss_of_power() {
    // Property: after a moment without power the app pushes the profile first
    // and then starts capture, once, without anybody asking for it.
    let dir = TempDir::new("profile-resume");
    let (sim, client, port) = connected_on_port(&dir).await;
    let addr = sim.control_addr();
    let client = Arc::new(client);
    let device = client.session().device_id.expect("device id");
    let profiles = Arc::new(CaptureProfiles::new(&dir.0));

    let round = profiles.begin(&device);
    assert!(profiles.push_begun(&client, &device, round).await);
    let reply = set(&client, vec![ConfigEntry::numeric(cp::ROI_SCALE, 2, 1)]).await;
    assert!(profiles.adopt_reply(&reply.entries));

    profile::watch(Arc::clone(&client), Arc::clone(&profiles));
    client.start_capture().await.expect("start capture");

    // The new simulator has lost the setting, which needs capture stopped.
    sim.shutdown();
    wait_for("the loss", LIMIT, || {
        client.session().state == SessionState::Offline
    })
    .await;
    let again = start_sim(&dir, port, addr);

    wait_for("capture going on", Duration::from_secs(20), || {
        matches!(
            client.session().state,
            SessionState::Connected { epoch: Some(_), .. }
        )
    })
    .await;

    assert_eq!(profiles.view().sync, SyncPhase::Synced);
    assert_eq!(
        read_all(&client).await.expect("read")[&(cp::ROI_SCALE, 2)],
        1
    );
    assert_eq!(again.stats().epoch, 1, "one START, after the push");
}
