//! Capture control, frame delivery and the loss policy.

mod common;

use std::sync::{Arc, Mutex};
use std::time::Duration;

use client::{
    CameraStatusView, Client, FrameTap, FrameUpdate, LeftOutReason, LogLevel, SessionState,
    StatusView, StreamStatsView,
};
use codec::reconstruct;
use common::*;
use protocol::Event;
use sim::{CameraBehavior, FaultConfig, SimHandle, synthetic_frame};

const LIMIT: Duration = Duration::from_secs(8);

/// A simulator and a client that is paired and connected to it.
async fn connected_pair(
    dir: &TempDir,
    tweak: impl FnOnce(&mut sim::SimConfig),
) -> (SimHandle, Client) {
    let port = reserve_port();
    let sim = start_sim(port, None, tweak);
    let client = start_client(dir.path(), port, sim.control_addr(), |_| {}).await;
    wait_for(LIMIT, "the simulator to be listed", || sees_sim(&client)).await;
    client
        .pair(sim_id(), KEY.to_owned(), false)
        .await
        .expect("pair");

    (sim, client)
}

/// Why the device leaves `camera` out of capture, as far as the client knows.
fn reason_of(client: &Client, camera: usize) -> Option<LeftOutReason> {
    client.stats().streams[camera].excluded_reason
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn frames_of_all_streams_arrive_exactly_and_stop_with_capture() {
    // Property: START yields an epoch; every stream then delivers frames equal
    // to the reference reconstruction of the simulator's content at the
    // reported frame index; STOP silences the frames.
    let dir = TempDir::new("frames");
    let (_sim, client) = connected_pair(&dir, |_| {}).await;
    let mut log = FrameLog::new(client.take_frame_receiver().expect("frame receiver"));
    assert!(client.take_frame_receiver().is_none(), "taken only once");

    let epoch = client.start_capture().await.expect("start capture");

    assert_eq!(epoch_of(&client), Some(epoch));
    log.until(LIMIT, "five frames per stream", |l| {
        (0..3).all(|s| l.count(s) >= 5)
    })
    .await;
    for frame in &log.frames {
        assert_eq!(frame.epoch, epoch);
        let expected = reconstruct(&synthetic_frame(frame.stream, frame.frame_index));
        assert!(
            frame.pixels == expected,
            "stream {} frame {} differs from the reference",
            frame.stream,
            frame.frame_index
        );
    }

    client.stop_capture().await.expect("stop capture");
    let deadline_after_stop = std::time::Instant::now() + Duration::from_secs(3);

    // Frames decoded before the stop may still be queued; the flow must die
    // out by itself and stay dead.
    let mut quiet_since = std::time::Instant::now();
    let mut seen = log.frames.len();
    while quiet_since.elapsed() < Duration::from_millis(500) {
        assert!(
            std::time::Instant::now() < deadline_after_stop,
            "frames kept arriving after STOP"
        );
        tokio::time::sleep(Duration::from_millis(50)).await;
        log.pump();
        if log.frames.len() != seen {
            seen = log.frames.len();
            quiet_since = std::time::Instant::now();
        }
    }
    tokio::time::sleep(Duration::from_millis(500)).await;
    log.pump();
    assert_eq!(log.frames.len(), seen, "no frames after STOP");
    assert_eq!(epoch_of(&client), None);
    let stats = client.stats();
    assert!(stats.streams.iter().all(|s| s.frames_decoded >= 5));
}

// The frame tap sees every decoded frame while the UI channel is paced down.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn tap_sees_every_frame_at_full_rate() {
    // Property: with the UI paced to 5 Hz, the tap still sees at least three
    // times the frames the UI gets, and its frame indices rise per stream.
    let dir = TempDir::new("tap");
    let port = reserve_port();
    let sim = start_sim(port, None, |_| {});
    let client = start_client(dir.path(), port, sim.control_addr(), |config| {
        config.frame_rate_limit_hz = 5.0;
    })
    .await;
    wait_for(LIMIT, "the simulator to be listed", || sees_sim(&client)).await;
    client
        .pair(sim_id(), KEY.to_owned(), false)
        .await
        .expect("pair");

    // Set before capture starts, so no frame goes by untapped.
    let tapped = Arc::new(Mutex::new(Vec::<(u8, u16, u64)>::new()));
    let tap: FrameTap = {
        let tapped = Arc::clone(&tapped);

        Arc::new(move |frame: &FrameUpdate| {
            tapped
                .lock()
                .expect("lock")
                .push((frame.stream, frame.epoch, frame.frame_index));
        })
    };
    client.set_frame_tap(tap);
    let mut log = FrameLog::new(client.take_frame_receiver().expect("frame receiver"));

    let epoch = client.start_capture().await.expect("start capture");
    log.until(LIMIT, "a paced frame per stream", |l| {
        (0..3).all(|s| l.count(s) >= 1)
    })
    .await;
    tokio::time::sleep(Duration::from_secs(2)).await;
    log.pump();

    let tapped = tapped.lock().expect("lock").clone();
    for stream in 0..3u8 {
        let seen: Vec<u64> = tapped
            .iter()
            .filter(|(s, e, _)| *s == stream && *e == epoch)
            .map(|(_, _, index)| *index)
            .collect();
        let forwarded = log.count(stream);
        assert!(
            seen.len() >= 3 * forwarded,
            "stream {stream}: the tap saw {} frames, the UI got {forwarded}",
            seen.len()
        );
        assert!(
            seen.windows(2).all(|w| w[0] < w[1]),
            "stream {stream}: frame indices are not strictly increasing"
        );
    }

    client.stop_capture().await.expect("stop capture");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn sustained_loss_restarts_capture_and_frames_resume() {
    // Property: heavy loss makes the client send RESTART by itself (restart
    // counter up, a newer epoch); once the loss ends, frames flow again.
    let dir = TempDir::new("sustained");
    let (sim, client) = connected_pair(&dir, |_| {}).await;
    let mut log = FrameLog::new(client.take_frame_receiver().expect("frame receiver"));
    let first_epoch = client.start_capture().await.expect("start capture");
    log.until(LIMIT, "frames before the loss", |l| {
        (0..3).all(|s| l.count(s) >= 2)
    })
    .await;

    sim.set_faults(FaultConfig {
        drop_rate: 0.6,
        ..FaultConfig::default()
    });

    wait_for(Duration::from_secs(15), "an automatic restart", || {
        client.stats().control.restarts >= 1
    })
    .await;
    let stats = client.stats();
    assert!(stats.control.last_restart_reason.is_some());
    wait_for(LIMIT, "a newer epoch", || {
        epoch_of(&client).is_some_and(|e| e != first_epoch)
            || matches!(client.session().state, SessionState::Recovering { .. })
    })
    .await;

    sim.set_faults(FaultConfig::default());
    log.frames.clear();

    // A restart already under way may still fire once; the epoch after it is clean.
    log.until(
        Duration::from_secs(15),
        "frames after the loss ended",
        |l| {
            let epoch = l.frames.last().map(|f| f.epoch);
            epoch.is_some_and(|e| (0..3).all(|s| l.count_in_epoch(s, e) >= 4))
        },
    )
    .await;
    assert!(is_connected(&client));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn isolated_loss_does_not_restart() {
    // Property: a low loss rate costs frames but never
    // triggers a restart: same epoch, frames keep arriving, losses are counted.
    let dir = TempDir::new("isolated");
    let (sim, client) = connected_pair(&dir, |_| {}).await;
    let mut log = FrameLog::new(client.take_frame_receiver().expect("frame receiver"));
    let epoch = client.start_capture().await.expect("start capture");

    // Loss starts early, right after the first two frames of every stream.
    log.until(LIMIT, "the first frames", |l| {
        (0..3).all(|s| l.count(s) >= 2)
    })
    .await;
    let before = log.frames.len();
    sim.set_faults(FaultConfig {
        drop_rate: 0.01,
        ..FaultConfig::default()
    });

    wait_for(LIMIT, "dropped records", || {
        sim.stats().records_dropped >= 3
    })
    .await;
    log.until(LIMIT, "frames under light loss", |l| {
        l.frames.len() >= before + 45
    })
    .await;

    let stats = client.stats();
    assert_eq!(stats.control.restarts, 0, "{:?}", stats.control);
    assert_eq!(epoch_of(&client), Some(epoch));
    let lost: u64 = stats.streams.iter().map(|s| s.chunks_lost).sum();
    assert!(lost > 0, "losses are visible in the counters");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn records_from_other_addresses_are_ignored() {
    // Property: the data socket accepts records only from the connected C5's
    // IP address; a foreign datagram is counted and has no effect.
    let dir = TempDir::new("foreign");
    let (_sim, client) = connected_pair(&dir, |_| {}).await;
    let mut log = FrameLog::new(client.take_frame_receiver().expect("frame receiver"));
    client.start_capture().await.expect("start capture");
    log.until(LIMIT, "frames", |l| l.count(0) >= 2).await;

    // The C5 is on 127.0.0.1; send from 127.0.0.2 where the OS allows it.
    let sender = std::net::UdpSocket::bind("127.0.0.2:0");
    let port = client.data_port();
    if let Ok(sender) = sender {
        let _ = sender.send_to(&[0u8; 1418], ("127.0.0.1", port));
        wait_for(LIMIT, "the foreign datagram to be counted", || {
            client.stats().foreign_datagrams >= 1
        })
        .await;
    }

    assert_eq!(client.stats().bad_datagrams, 0);
}

/// Replies are lost, so the client's view of the capture falls behind.
fn lose_replies(sim: &SimHandle, lose: bool) {
    sim.set_faults(FaultConfig {
        drop_control_reply_rate: if lose { 1.0 } else { 0.0 },
        ..FaultConfig::default()
    });
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_running_device_without_a_known_epoch_gets_a_restart() {
    // Property: if every START reply is lost the device captures while the
    // client has no epoch; PONGs reveal it and the client restarts capture to
    // get an epoch it can follow from the first frame, and frames flow.
    let dir = TempDir::new("noepoch");
    let port = reserve_port();
    let sim = start_sim(port, None, |_| {});
    let client = start_client(dir.path(), port, sim.control_addr(), |c| {
        c.ping_interval_ms = 400;
        c.offline_after_missed_pings = 6;
    })
    .await;
    wait_for(LIMIT, "the simulator to be listed", || sees_sim(&client)).await;
    client
        .pair(sim_id(), KEY.to_owned(), false)
        .await
        .expect("pair");
    let mut log = FrameLog::new(client.take_frame_receiver().expect("frame receiver"));

    lose_replies(&sim, true);
    let started = client.start_capture().await;
    lose_replies(&sim, false);

    assert_eq!(started, Err(client::ClientError::Timeout));
    assert_eq!(epoch_of(&client), None);

    wait_for(Duration::from_secs(10), "a followed epoch", || {
        epoch_of(&client).is_some()
    })
    .await;
    let epoch = epoch_of(&client).expect("epoch");
    log.until(LIMIT, "frames of the new epoch", |l| {
        (0..3).all(|s| l.count_in_epoch(s, epoch) >= 3)
    })
    .await;
    assert!(is_connected(&client));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_stopped_device_ends_the_followed_epoch() {
    // Property: if the STOP reply is lost the client still follows an epoch
    // while the device is stopped; PONGs reveal it and the session returns to
    // a stopped state without an epoch.
    let dir = TempDir::new("stopped");
    let port = reserve_port();
    let sim = start_sim(port, None, |_| {});
    let client = start_client(dir.path(), port, sim.control_addr(), |c| {
        c.ping_interval_ms = 400;
        c.offline_after_missed_pings = 6;
        // Without frames the stall rule would restart capture first.
        c.pipeline.loss.stall_ms = 60_000;
    })
    .await;
    wait_for(LIMIT, "the simulator to be listed", || sees_sim(&client)).await;
    client
        .pair(sim_id(), KEY.to_owned(), false)
        .await
        .expect("pair");
    client.start_capture().await.expect("start capture");

    lose_replies(&sim, true);
    let stopped = client.stop_capture().await;
    lose_replies(&sim, false);

    assert_eq!(stopped, Err(client::ClientError::Timeout));
    wait_for(Duration::from_secs(10), "the epoch to be dropped", || {
        epoch_of(&client).is_none() && is_connected(&client)
    })
    .await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn statistics_are_kept_after_disconnect_and_reset_by_the_next_connection() {
    // Property: counters belong to one connection. They stay readable after a
    // disconnect, and the next accepted handshake zeroes all of them before
    // any capture starts; a new capture then counts from zero.
    let dir = TempDir::new("statsreset");
    let (_sim, client) = connected_pair(&dir, |_| {}).await;
    let mut log = FrameLog::new(client.take_frame_receiver().expect("frame receiver"));
    client.start_capture().await.expect("start capture");
    log.until(LIMIT, "frames of every stream", |l| {
        (0..3).all(|s| l.count(s) >= 3)
    })
    .await;
    wait_for(LIMIT, "decoded frames in the statistics", || {
        client.stats().streams.iter().all(|s| s.frames_decoded >= 3)
    })
    .await;

    client.disconnect().await.expect("disconnect");

    // The last connection stays inspectable, and nothing changes it any more.
    let kept = client.stats();
    assert!(kept.streams.iter().all(|s| s.frames_decoded >= 3));
    assert!(kept.streams.iter().all(|s| s.frames_forwarded >= 1));
    tokio::time::sleep(Duration::from_millis(300)).await;
    let later = client.stats();
    assert_eq!(later.streams.len(), 3);
    for (before, after) in kept.streams.iter().zip(&later.streams) {
        assert_eq!(before.frames_decoded, after.frames_decoded);
    }

    client
        .connect(sim_id(), false)
        .await
        .expect("connect again");

    // Everything is zero before the first capture of the new connection.
    let fresh = client.stats();
    let zero: Vec<StreamStatsView> = (0..3)
        .map(|stream| StreamStatsView {
            stream,
            ..StreamStatsView::default()
        })
        .collect();
    assert_eq!(fresh.streams, zero);
    assert_eq!(fresh.bad_datagrams, 0);
    assert_eq!(fresh.foreign_datagrams, 0);
    assert_eq!(fresh.control.restarts, 0);
    assert_eq!(fresh.control.last_restart_reason, None);

    // A new capture counts again.
    client.start_capture().await.expect("start capture again");
    wait_for(LIMIT, "frames of the new connection", || {
        client.stats().streams.iter().all(|s| s.frames_decoded >= 1)
    })
    .await;
}

/// The stall rule of the default policy is 1 s; 60 frames at the test rate of
/// 20 frames per second take 3 s, so a stall would have fired by then.
const FRAMES_PAST_STALL: usize = 60;

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_camera_the_device_reports_out_is_no_stall() {
    // Property: a camera without frames is reported by the device 500 ms into
    // the capture, first as reconnecting and then as faulted; the client warns
    // once about each and its silence is no stall, so the epoch stays, nothing
    // restarts and the other cameras keep delivering.
    let dir = TempDir::new("deadevent");
    let (_sim, client) = connected_pair(&dir, |c| {
        c.cameras[1] = CameraBehavior::NoFrames;
        c.reconnect_ms = 700;
    })
    .await;
    let mut log = FrameLog::new(client.take_frame_receiver().expect("frame receiver"));
    let mut lines = LogWatch::new(&client);

    let epoch = client.start_capture().await.expect("start capture");

    wait_for(LIMIT, "camera 1 to be reconnecting", || {
        reason_of(&client, 1) == Some(LeftOutReason::Reconnecting)
    })
    .await;
    assert_eq!(lines.count(LogLevel::Warn, "camera 1 sends no data"), 1);
    wait_for(LIMIT, "the warning about camera 1", || {
        lines.count(
            LogLevel::Warn,
            "camera 1 left out of capture: no frames (fault 5)",
        ) == 1
    })
    .await;
    log.until(LIMIT, "frames long after the stall interval", |l| {
        l.count_in_epoch(0, epoch) >= FRAMES_PAST_STALL
            && l.count_in_epoch(2, epoch) >= FRAMES_PAST_STALL
    })
    .await;

    assert_eq!(client.stats().control.restarts, 0);
    assert_eq!(epoch_of(&client), Some(epoch));
    assert_eq!(log.count(1), 0);
    assert_eq!(lines.count(LogLevel::Warn, "left out of capture"), 1);
    let excluded: Vec<bool> = client.stats().streams.iter().map(|s| s.excluded).collect();
    assert_eq!(excluded, [false, true, false]);

    // The event told why, and a later STATUS says the same.
    assert_eq!(reason_of(&client, 1), Some(LeftOutReason::NoFrames));
    client.status().await.expect("status");
    assert_eq!(reason_of(&client, 1), Some(LeftOutReason::NoFrames));
    assert_eq!(reason_of(&client, 0), None);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_camera_that_comes_back_delivers_frames_in_the_same_epoch() {
    // Property: a camera that loses its contact and gets it back is marked and
    // unmarked by itself; its frames continue in the running epoch, the other
    // cameras never pause for it, and nothing restarts.
    let dir = TempDir::new("cameraback");
    let (sim, client) = connected_pair(&dir, |c| c.reconnect_ms = 700).await;
    let mut log = FrameLog::new(client.take_frame_receiver().expect("frame receiver"));
    let mut lines = LogWatch::new(&client);
    let epoch = client.start_capture().await.expect("start capture");
    log.until(LIMIT, "frames of every stream", |l| {
        (0..3).all(|s| l.count(s) >= 3)
    })
    .await;

    // Long enough to be faulted as well.
    sim.set_camera(1, CameraBehavior::NoFrames);
    wait_for(LIMIT, "camera 1 to be faulted", || {
        reason_of(&client, 1) == Some(LeftOutReason::NoFrames)
    })
    .await;
    let others = log.count(0);
    sim.set_camera(1, CameraBehavior::Working);
    wait_for(LIMIT, "camera 1 to be back", || {
        reason_of(&client, 1).is_none()
    })
    .await;
    assert_eq!(lines.count(LogLevel::Info, "camera 1 is back"), 1);

    // Long enough for a stall or a loss-rate restart to have fired.
    let before = log.count(1);
    log.until(LIMIT, "frames long after the stall interval", |l| {
        l.count_in_epoch(1, epoch) >= before + FRAMES_PAST_STALL
            && l.count_in_epoch(0, epoch) >= others + FRAMES_PAST_STALL
    })
    .await;
    assert_eq!(client.stats().control.restarts, 0);
    assert_eq!(epoch_of(&client), Some(epoch));

    // Back in, its silence would count again, but the device tells first.
    sim.set_camera(1, CameraBehavior::NoFrames);
    wait_for(LIMIT, "camera 1 to be reconnecting again", || {
        reason_of(&client, 1) == Some(LeftOutReason::Reconnecting)
    })
    .await;
    assert_eq!(client.stats().control.restarts, 0);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_camera_is_back_even_when_the_event_was_lost() {
    // Property: the device sends an event once, so the client asks for the
    // status while a camera is out. An event that names a camera the device
    // has in capture stands for one whose CAMERA_RECONNECT 0 was lost.
    let dir = TempDir::new("cameralost");
    let (sim, client) = connected_pair(&dir, |_| {}).await;
    client.start_capture().await.expect("start capture");

    sim.send_event(Event::CameraReconnect {
        camera: 2,
        state: 1,
    });

    wait_for(LIMIT, "camera 2 to be reconnecting", || {
        reason_of(&client, 2) == Some(LeftOutReason::Reconnecting)
    })
    .await;
    wait_for(LIMIT, "the status to bring camera 2 back", || {
        reason_of(&client, 2).is_none()
    })
    .await;
    assert_eq!(client.stats().control.restarts, 0);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_camera_that_failed_its_bring_up_is_known_from_status() {
    // Property: a camera that failed at boot is never announced by an event,
    // yet the client leaves it out of the stall rule from the first capture on,
    // learning it from STATUS, and warns once.
    let dir = TempDir::new("deadstatus");
    let (_sim, client) =
        connected_pair(&dir, |c| c.cameras[2] = CameraBehavior::BringUpFailed).await;
    let mut log = FrameLog::new(client.take_frame_receiver().expect("frame receiver"));
    let mut lines = LogWatch::new(&client);

    let epoch = client.start_capture().await.expect("start capture");

    log.until(LIMIT, "frames long after the stall interval", |l| {
        l.count_in_epoch(0, epoch) >= FRAMES_PAST_STALL
            && l.count_in_epoch(1, epoch) >= FRAMES_PAST_STALL
    })
    .await;

    assert_eq!(client.stats().control.restarts, 0);
    assert_eq!(epoch_of(&client), Some(epoch));
    assert_eq!(log.count(2), 0);
    assert_eq!(
        lines.count(LogLevel::Warn, "camera 2 left out of capture: not found"),
        1
    );
    assert_eq!(lines.count(LogLevel::Warn, "left out of capture"), 1);
    let excluded: Vec<bool> = client.stats().streams.iter().map(|s| s.excluded).collect();
    assert_eq!(excluded, [false, false, true]);
    assert_eq!(reason_of(&client, 2), Some(LeftOutReason::Absent));

    // The decoded STATUS says the same.
    let status = StatusView::from(&client.status().await.expect("status"));
    assert_eq!(
        status.cameras,
        [
            CameraStatusView::Working,
            CameraStatusView::Working,
            CameraStatusView::Absent
        ]
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_ag32_reboot_makes_the_client_forget_the_cameras_that_were_out() {
    // Property: the AG32 forgets the cameras it left out when it reboots, so
    // the client does too; the camera is found silent again at the next
    // capture, which is warned about a second time and again restarts nothing.
    let dir = TempDir::new("deadreboot");
    let (_sim, client) = connected_pair(&dir, |c| c.cameras[1] = CameraBehavior::NoFrames).await;
    let mut log = FrameLog::new(client.take_frame_receiver().expect("frame receiver"));
    let mut lines = LogWatch::new(&client);
    let warning = "camera 1 left out of capture";

    client.start_capture().await.expect("start capture");
    wait_for(LIMIT, "the first warning", || {
        lines.count(LogLevel::Warn, warning) == 1
    })
    .await;

    // The connection is encrypted, so the device ends it after the ACK and
    // the client reconnects by itself.
    client.reboot_ag32().await.expect("reboot the AG32");
    wait_for(
        Duration::from_secs(12),
        "the automatic reconnection",
        || is_connected(&client),
    )
    .await;
    let epoch = client.start_capture().await.expect("start capture again");

    wait_for(LIMIT, "the second warning", || {
        lines.count(LogLevel::Warn, warning) == 2
    })
    .await;
    log.until(LIMIT, "frames long after the stall interval", |l| {
        l.count_in_epoch(0, epoch) >= FRAMES_PAST_STALL
    })
    .await;

    assert_eq!(client.stats().control.restarts, 0);
    assert_eq!(epoch_of(&client), Some(epoch));
}
