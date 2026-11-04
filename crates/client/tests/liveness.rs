//! Offline detection, reconnection, takeover and request serialization.

mod common;

use std::time::Duration;

use client::{Client, ClientError, SessionState};
use common::*;
use protocol::ReasonCode;
use sim::{FaultConfig, SimHandle};

const LIMIT: Duration = Duration::from_secs(8);

/// A simulator and a client that is paired and connected to it.
async fn connected_pair(dir: &TempDir) -> (SimHandle, Client, u16) {
    let port = reserve_port();
    let sim = start_sim(port, None, |_| {});
    let client = start_client(dir.path(), port, sim.control_addr(), |_| {}).await;
    wait_for(LIMIT, "the simulator to be listed", || sees_sim(&client)).await;
    client
        .pair(sim_id(), KEY.to_owned(), false)
        .await
        .expect("pair");

    (sim, client, port)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_silent_device_goes_offline_and_comes_back() {
    // Property: unanswered pings turn the session Offline (receiver stopped);
    // when the device answers again the client reconnects by itself with its
    // stored session and the state returns to Connected.
    let dir = TempDir::new("offline");
    let (sim, client, _) = connected_pair(&dir).await;
    client.start_capture().await.expect("start capture");
    let accepted = sim.stats().handshakes_accepted;

    sim.set_faults(FaultConfig {
        silent: true,
        ..FaultConfig::default()
    });

    wait_for(LIMIT, "the Offline state", || is_offline(&client)).await;
    assert_eq!(
        client.session().device_name.as_deref(),
        Some("lunatrack-sim")
    );
    assert_eq!(client.start_capture().await, Err(ClientError::NotConnected));

    tokio::time::sleep(Duration::from_millis(300)).await;
    sim.set_faults(FaultConfig::default());

    wait_for(
        Duration::from_secs(12),
        "the automatic reconnection",
        || is_connected(&client),
    )
    .await;
    assert!(sim.stats().handshakes_accepted > accepted);
    let epoch = client.start_capture().await.expect("capture works again");
    assert_eq!(epoch_of(&client), Some(epoch));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_second_client_takes_the_device_over() {
    // Property: a forced handshake from another PC ends the first connection
    // with TAKEN_OVER: the first client shows who took it and does not take
    // it back; the second one stays connected.
    let dir_one = TempDir::new("first");
    let dir_two = TempDir::new("second");
    let (sim, first, _) = connected_pair(&dir_one).await;
    first.start_capture().await.expect("start capture");

    // The second PC finds the busy device by probing (it no longer broadcasts).
    let second = start_client(dir_two.path(), 0, sim.control_addr(), |c| {
        c.discovery_bind = "127.0.0.1:0".parse().expect("address");
        c.pc_name = "second-pc".to_owned();
    })
    .await;
    second.probe().await.expect("probe");
    wait_for(LIMIT, "the busy device to be listed", || sees_sim(&second)).await;
    assert!(
        second.devices()[0].active,
        "the device reports an active PC"
    );

    second
        .pair(sim_id(), KEY.to_owned(), true)
        .await
        .expect("take over");

    wait_for(LIMIT, "the first client to be taken over", || {
        taken_over_by(&first) == Some(Some("second-pc".to_owned()))
    })
    .await;
    assert!(is_connected(&second));
    tokio::time::sleep(Duration::from_millis(1500)).await;
    assert!(
        taken_over_by(&first).is_some(),
        "the first client does not steal it back"
    );
    assert!(is_connected(&second));
    assert_eq!(sim.stats().handshakes_accepted, 2);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_second_instance_on_the_same_machine_can_take_over() {
    // Property: two app instances on one machine share the discovery port and
    // the state directory. The busy device no longer broadcasts, so the second
    // instance relies on its PROBE answer, which must reach it and not the
    // first instance. Auto-connect does not take over; a manual connect with
    // the stored session reclaims it (same session, no TAKEOVER needed), and
    // the first instance learns that its session moved (REPLACED).
    let dir = TempDir::new("same-machine");
    let (sim, first, port) = connected_pair(&dir).await;
    first.start_capture().await.expect("start capture");

    let second = start_client(dir.path(), port, sim.control_addr(), |_| {}).await;

    // Auto-connect skips a device that serves another PC.
    tokio::time::sleep(Duration::from_millis(1500)).await;
    assert!(is_connected(&first), "auto-connect did not take over");
    assert!(!is_connected(&second));

    second
        .connect(sim_id(), false)
        .await
        .expect("manual reclaim");

    wait_for(LIMIT, "the first instance to be replaced", || {
        taken_over_by(&first) == Some(None)
    })
    .await;
    assert!(is_connected(&second));
    let epoch = second.start_capture().await.expect("capture on the second");
    assert_eq!(epoch_of(&second), Some(epoch));
}

/// A second client on its own state directory, named `second-pc`, that has
/// found the simulator by probing.
async fn second_pc(dir: &TempDir, sim: &SimHandle) -> Client {
    let second = start_client(dir.path(), 0, sim.control_addr(), |c| {
        c.discovery_bind = "127.0.0.1:0".parse().expect("address");
        c.pc_name = "second-pc".to_owned();
    })
    .await;
    second.probe().await.expect("probe");
    wait_for(LIMIT, "the device to be listed", || sees_sim(&second)).await;

    second
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_held_device_refuses_another_pc_without_takeover() {
    // Property: without TAKEOVER a second PC is refused with IN_USE naming the
    // holder; the device list shows the holder and the first PC keeps the
    // device.
    let dir_one = TempDir::new("holder");
    let dir_two = TempDir::new("refused");
    let (sim, first, _) = connected_pair(&dir_one).await;
    let second = second_pc(&dir_two, &sim).await;

    let refused = second.pair(sim_id(), KEY.to_owned(), false).await;

    assert_eq!(
        refused,
        Err(ClientError::InUse {
            holder: "test-pc".to_owned()
        })
    );
    assert_eq!(second.devices()[0].in_use_by.as_deref(), Some("test-pc"));
    assert!(is_connected(&first));
    assert!(!is_connected(&second));
    assert_eq!(sim.stats().handshakes_accepted, 1);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn disconnect_frees_the_device_at_once() {
    // Property: DISCONNECT ends the connection well before the idle timeout,
    // so another PC connects without TAKEOVER right away.
    let dir_one = TempDir::new("leaver");
    let dir_two = TempDir::new("next");
    let (sim, first, _) = connected_pair(&dir_one).await;
    first.start_capture().await.expect("start capture");

    first.disconnect().await.expect("disconnect");

    wait_for(Duration::from_secs(1), "the device to be free", || {
        !sim.stats().connected
    })
    .await;
    let second = second_pc(&dir_two, &sim).await;
    second
        .pair(sim_id(), KEY.to_owned(), false)
        .await
        .expect("connect without takeover");
    assert!(is_connected(&second));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn shutdown_frees_the_device_at_once() {
    // Property: a client that shuts down sends DISCONNECT, so the device does
    // not wait out its idle timeout.
    let dir = TempDir::new("shutdown");
    let (sim, client, _) = connected_pair(&dir).await;
    client.start_capture().await.expect("start capture");

    client.shutdown().await;

    wait_for(Duration::from_secs(1), "the device to be free", || {
        !sim.stats().connected
    })
    .await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_taken_over_client_can_take_the_device_back() {
    // Property: the taken device stays listed (it is probed, since it no
    // longer broadcasts), a plain connect is refused naming the new holder
    // in the device list, and a confirmed takeover with a fresh nonce leaves TakenOver; the other
    // PC is then the one taken over.
    let dir_one = TempDir::new("taken");
    let dir_two = TempDir::new("taker");
    let (sim, first, _) = connected_pair(&dir_one).await;
    let second = second_pc(&dir_two, &sim).await;
    second
        .pair(sim_id(), KEY.to_owned(), true)
        .await
        .expect("take over");
    wait_for(LIMIT, "the first client to be taken over", || {
        taken_over_by(&first).is_some()
    })
    .await;

    wait_for(LIMIT, "the busy device to be listed again", || {
        sees_sim(&first) && first.devices()[0].active
    })
    .await;
    assert_eq!(
        first.connect(sim_id(), false).await,
        Err(ClientError::InUse {
            holder: "second-pc".to_owned()
        })
    );
    assert_eq!(first.devices()[0].in_use_by.as_deref(), Some("second-pc"));

    first.connect(sim_id(), true).await.expect("take it back");

    assert!(is_connected(&first));
    wait_for(LIMIT, "the second client to be taken over", || {
        taken_over_by(&second) == Some(Some("test-pc".to_owned()))
    })
    .await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn disconnect_is_not_held_up_by_a_pending_change() {
    // Property: DISCONNECT does not wait for the state lock, so it frees the
    // device while a slow START is still outstanding.
    let dir = TempDir::new("pending");
    let port = reserve_port();
    let sim = start_sim(port, None, |c| c.command_delay_ms = 2000);
    let client = start_client(dir.path(), port, sim.control_addr(), |_| {}).await;
    wait_for(LIMIT, "the simulator to be listed", || sees_sim(&client)).await;
    client
        .pair(sim_id(), KEY.to_owned(), false)
        .await
        .expect("pair");

    let (_, disconnected) = tokio::join!(client.start_capture(), async {
        tokio::time::sleep(Duration::from_millis(200)).await;
        client.disconnect().await.expect("disconnect");
        wait_for(Duration::from_secs(1), "the device to be free", || {
            !sim.stats().connected
        })
        .await;
    });
    let () = disconnected;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_restarting_device_is_reconnected() {
    // Property: after REBOOT the device announces RESTART; the client goes
    // Offline and, once the device is back, reconnects by itself.
    let dir = TempDir::new("restart");
    let (sim, client, _) = connected_pair(&dir).await;
    let accepted = sim.stats().handshakes_accepted;

    client.reboot().await.expect("reboot");

    wait_for(LIMIT, "the Offline state", || is_offline(&client)).await;
    wait_for(Duration::from_secs(12), "the reconnection", || {
        is_connected(&client)
    })
    .await;
    assert!(sim.stats().handshakes_accepted > accepted);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn waiting_instances_send_only_needed_probes() {
    // Property: a resting client never sends a PROBE the C5 would drop under
    // its once-per-100-ms rule. While the device broadcasts it is not probed at
    // all; while it serves another PC it gets one unicast PROBE per interval,
    // which keeps it listed.
    let dir = TempDir::new("probes");
    let (sim, first, port) = connected_pair(&dir).await;

    // Resting next to a broadcasting device: no probes.
    // DISCONNECT frees the device at once and it broadcasts again. Right
    // after the disconnect the device may be searched for (its entry is older
    // than two intervals): unicast and broadcast probes must not share a tick.
    tokio::time::sleep(Duration::from_millis(700)).await;
    let before = sim.stats();
    first.disconnect().await.expect("disconnect");
    wait_for(LIMIT, "the device to end the connection", || {
        !sim.stats().connected
    })
    .await;
    let after = sim.stats();
    assert_eq!(
        after.control_dropped, before.control_dropped,
        "nothing dropped while the device was searched for"
    );

    tokio::time::sleep(Duration::from_millis(500)).await;
    let before = sim.stats();
    tokio::time::sleep(Duration::from_millis(1500)).await;
    let after = sim.stats();
    assert_eq!(
        after.control_dropped, before.control_dropped,
        "nothing dropped"
    );
    assert_eq!(
        after.probes_answered, before.probes_answered,
        "no probes needed"
    );

    // A second instance watching the device the first one holds.
    first.connect(sim_id(), false).await.expect("connect again");
    let second = start_client(dir.path(), port, sim.control_addr(), |_| {}).await;
    wait_for(LIMIT, "the busy device to be listed", || sees_sim(&second)).await;

    let before = sim.stats();
    tokio::time::sleep(Duration::from_millis(1500)).await;
    let after = sim.stats();
    assert_eq!(
        after.control_dropped, before.control_dropped,
        "nothing dropped"
    );
    assert!(
        after.probes_answered > before.probes_answered,
        "the busy device is probed"
    );
    assert!(sees_sim(&second), "it stays listed");
    assert!(is_connected(&first));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn concurrent_state_changes_never_meet_busy() {
    // Property: simultaneous start, restart and stop calls are serialized by
    // the client; every one succeeds and none is refused with BUSY.
    let dir = TempDir::new("concurrent");
    let (sim, client, _) = connected_pair(&dir).await;

    let (a, b, c, d, e, status) = tokio::join!(
        client.start_capture(),
        client.restart_capture(),
        client.stop_capture(),
        client.start_capture(),
        client.restart_capture(),
        client.status(),
    );

    assert!(a.is_ok(), "{a:?}");
    assert!(b.is_ok(), "{b:?}");
    assert!(c.is_ok(), "{c:?}");
    assert!(d.is_ok(), "{d:?}");
    assert!(e.is_ok(), "{e:?}");
    assert!(status.is_ok(), "{status:?}");
    assert!(!matches!(
        a.as_ref().err().and_then(ClientError::reason),
        Some(ReasonCode::Busy)
    ));
    assert!(is_connected(&client));
    // Five state changes, the status and pings all reached the simulator.
    assert!(sim.stats().requests_handled >= 6);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn unauthenticated_junk_on_the_control_socket_is_ignored() {
    // Property: stray datagrams that are not authentic answers (garbage) neither
    // disturb the session nor produce errors.
    let dir = TempDir::new("junk");
    let (_sim, client, _) = connected_pair(&dir).await;

    let attacker = std::net::UdpSocket::bind("127.0.0.1:0").expect("bind");
    let target = client.control_addr();
    let target = ("127.0.0.1", target.port());
    attacker
        .send_to(&[0xde, 0xad, 0xbe, 0xef], target)
        .expect("send");
    attacker.send_to(&[0u8; 64], target).expect("send");

    tokio::time::sleep(Duration::from_millis(500)).await;

    assert!(is_connected(&client));
    assert!(client.status().await.is_ok());
    assert!(!matches!(
        client.session().state,
        SessionState::Offline | SessionState::Recovering { .. }
    ));
}
