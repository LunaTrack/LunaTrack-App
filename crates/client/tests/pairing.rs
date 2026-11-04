//! Discovery, pairing, persistence and reconnection with a stored session.

mod common;

use std::time::Duration;

use client::{ClientError, SessionState, format_device_id};
use common::*;
use protocol::ReasonCode;

const LIMIT: Duration = Duration::from_secs(6);

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn discovery_lists_the_simulator() {
    // Property: a broadcast DISCOVERY puts the simulator in the device list
    // with its id and name, unpaired and free, and the idle state follows.
    let dir = TempDir::new("disc");
    let port = reserve_port();
    let sim = start_sim(port, None, |_| {});

    let client = start_client(dir.path(), port, sim.control_addr(), |_| {}).await;
    wait_for(LIMIT, "the simulator to be listed", || sees_sim(&client)).await;

    let devices = client.devices();
    assert_eq!(devices.len(), 1);
    assert_eq!(devices[0].device_id, format_device_id(&sim_id()));
    assert_eq!(devices[0].name, "lunatrack-sim");
    assert!(!devices[0].paired && !devices[0].active && !devices[0].connected);
    wait_for(LIMIT, "the Discovered state", || {
        client.session().state == SessionState::Discovered
    })
    .await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn probe_finds_a_quiet_simulator() {
    // Property: a simulator that broadcasts only once a minute is invisible
    // (its first broadcast may or may not have reached the client and expires
    // quickly here); the probe makes it answer and appear.
    let dir = TempDir::new("probe");
    let port = reserve_port();
    let sim = start_sim(port, None, |c| c.discovery_interval_ms = 60_000);
    let client = start_client(dir.path(), port, sim.control_addr(), |c| {
        c.timing.discovery_expiry_ms = 500;
    })
    .await;
    // Entries are pruned every 500 ms, so one lives for at most about 1 s.
    tokio::time::sleep(Duration::from_millis(1500)).await;
    assert!(!sees_sim(&client), "nothing is broadcast to this client");

    client.probe().await.expect("send the probe");

    wait_for(LIMIT, "the probe answer", || sees_sim(&client)).await;
    assert!(sim.stats().probes_answered >= 1);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn silent_devices_expire_from_the_list() {
    // Property: a device not heard from for the expiry time leaves the list
    // and the state returns to Idle.
    let dir = TempDir::new("expire");
    let port = reserve_port();
    let sim = start_sim(port, None, |c| c.discovery_interval_ms = 60_000);
    let client = start_client(dir.path(), port, sim.control_addr(), |c| {
        c.timing.discovery_expiry_ms = 600;
    })
    .await;
    client.probe().await.expect("send the probe");
    wait_for(LIMIT, "the probe answer", || sees_sim(&client)).await;

    wait_for(LIMIT, "the entry to expire", || !sees_sim(&client)).await;

    assert!(client.devices().is_empty());
    wait_for(LIMIT, "the Idle state", || {
        client.session().state == SessionState::Idle
    })
    .await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn pairing_persists_the_session_but_not_the_key() {
    // Property: a key handshake connects and stores a session. The stored
    // session key is derived (it is not the raw key) and the key itself never
    // reaches the file.
    let dir = TempDir::new("pair");
    let port = reserve_port();
    let sim = start_sim(port, None, |_| {});
    let client = start_client(dir.path(), port, sim.control_addr(), |_| {}).await;
    wait_for(LIMIT, "the simulator to be listed", || sees_sim(&client)).await;

    client
        .pair(sim_id(), KEY.to_owned(), false)
        .await
        .expect("pair");

    assert!(is_connected(&client));
    let view = &client.devices()[0];
    assert!(view.paired && view.connected);

    let text = std::fs::read_to_string(dir.path().join("devices.json")).expect("registry file");
    assert!(!text.contains(KEY), "the device key must not be stored");
    let file: serde_json::Value = serde_json::from_str(&text).expect("valid JSON");
    let stored = &file["devices"][0];
    assert_eq!(stored["device_id"], format_device_id(&sim_id()));
    let session_key = stored["session_key"].as_str().expect("session key");
    assert_eq!(session_key.len(), 64);
    assert_ne!(session_key, KEY);
    assert_eq!(sim.stats().handshakes_accepted, 1);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn wrong_key_is_rejected_and_nothing_is_stored() {
    // Property: a wrong key fails with BAD_PROOF, leaves the device unpaired,
    // does not connect and writes no registry.
    let dir = TempDir::new("wrongkey");
    let port = reserve_port();
    let sim = start_sim(port, None, |_| {});
    let client = start_client(dir.path(), port, sim.control_addr(), |_| {}).await;
    wait_for(LIMIT, "the simulator to be listed", || sees_sim(&client)).await;

    let error = client
        .pair(sim_id(), "WRONGKEYWRONGKEYWRONGKEY".to_owned(), false)
        .await
        .expect_err("a wrong key must fail");

    assert_eq!(error.reason(), Some(ReasonCode::BadProof));
    assert!(error.to_string().contains("BAD_PROOF"));
    assert!(!is_connected(&client));
    assert!(!client.devices()[0].paired);
    assert!(!dir.path().join("devices.json").exists());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn short_keys_are_refused_before_any_traffic() {
    // Property: a key outside 16 to 63 bytes is refused locally.
    let dir = TempDir::new("shortkey");
    let port = reserve_port();
    let sim = start_sim(port, None, |_| {});
    let client = start_client(dir.path(), port, sim.control_addr(), |_| {}).await;

    let error = client
        .pair(sim_id(), "short".to_owned(), false)
        .await
        .expect_err("too short");

    assert!(matches!(error, ClientError::InvalidKey(_)));
    assert_eq!(sim.stats().handshakes_rejected, 0);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_restarted_client_reconnects_with_the_stored_session() {
    // Property: after the client and the simulator restart (the simulator
    // keeps its session store), the client connects by itself with the stored
    // session and no key. An explicit disconnect then stops the automatic
    // reconnect until connect() is called.
    let dir = TempDir::new("resume");
    let store = dir.path().join("sessions.json");
    let state = dir.path().join("pc");
    let port = reserve_port();

    let first_registry = {
        let sim = start_sim(port, Some(store.clone()), |_| {});
        let client = start_client(&state, port, sim.control_addr(), |_| {}).await;
        wait_for(LIMIT, "the simulator to be listed", || sees_sim(&client)).await;
        client
            .pair(sim_id(), KEY.to_owned(), false)
            .await
            .expect("pair");
        client.shutdown().await;

        std::fs::read_to_string(state.join("devices.json")).expect("registry file")
    };

    let sim = start_sim(port, Some(store), |_| {});
    let client = start_client(&state, port, sim.control_addr(), |_| {}).await;

    wait_for(LIMIT, "the automatic session connection", || {
        is_connected(&client)
    })
    .await;
    assert_eq!(sim.stats().handshakes_accepted, 1);
    let second_registry =
        std::fs::read_to_string(state.join("devices.json")).expect("registry file");
    let first: serde_json::Value = serde_json::from_str(&first_registry).expect("json");
    let second: serde_json::Value = serde_json::from_str(&second_registry).expect("json");
    assert_eq!(
        first["devices"][0]["session_id"],
        second["devices"][0]["session_id"]
    );

    client.disconnect().await.expect("disconnect");
    assert!(!is_connected(&client));
    tokio::time::sleep(Duration::from_millis(1200)).await;
    assert!(
        !is_connected(&client),
        "no automatic reconnect after disconnect"
    );

    client
        .connect(sim_id(), false)
        .await
        .expect("explicit connect");
    assert!(is_connected(&client));
    assert_eq!(sim.stats().handshakes_accepted, 2);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn forgetting_a_device_removes_it_from_the_file() {
    // Property: forget() disconnects, drops the stored session and the device
    // is unpaired again afterwards.
    let dir = TempDir::new("forget");
    let port = reserve_port();
    let sim = start_sim(port, None, |_| {});
    let client = start_client(dir.path(), port, sim.control_addr(), |_| {}).await;
    wait_for(LIMIT, "the simulator to be listed", || sees_sim(&client)).await;
    client
        .pair(sim_id(), KEY.to_owned(), false)
        .await
        .expect("pair");

    client.forget(sim_id()).await.expect("forget");

    assert!(!is_connected(&client));
    let text = std::fs::read_to_string(dir.path().join("devices.json")).expect("registry file");
    let file: serde_json::Value = serde_json::from_str(&text).expect("valid JSON");
    assert!(file["devices"].as_array().expect("array").is_empty());
    assert!(client.devices().iter().all(|d| !d.paired && !d.connected));
    assert_eq!(
        client.connect(sim_id(), false).await,
        Err(ClientError::NotPaired)
    );
}
