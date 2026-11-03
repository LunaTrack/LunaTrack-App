//! The whole firmware update through the client: restart, reconnect and verdict.

mod common;

use std::sync::{Arc, Mutex};
use std::time::Duration;

use client::{Client, UpdatePhase};
use common::*;
use sim::{SimConfig, SimHandle, UpdateOutcome};
use tokio::sync::Notify;

const LIMIT: Duration = Duration::from_secs(8);

/// Identity of the image these tests install.
const IDENTITY: &str = "9.9.9+gtest.cafe0001";

/// A deterministic image, which the simulator does not look inside.
fn image(len: usize) -> Arc<[u8]> {
    (0..len).map(|i| (i * 31 + 7) as u8).collect()
}

/// A simulator with a short self-test and a client connected to it.
async fn connected_pair(dir: &TempDir, tweak: impl FnOnce(&mut SimConfig)) -> (SimHandle, Client) {
    let port = reserve_port();
    let sim = start_sim(port, None, |config| {
        config.self_test_ms = 300;
        tweak(config);
    });
    let client = start_client(dir.path(), port, sim.control_addr(), |_| {}).await;
    wait_for(LIMIT, "the simulator to be listed", || sees_sim(&client)).await;
    client
        .pair(sim_id(), KEY.to_owned(), false)
        .await
        .expect("pair");

    (sim, client)
}

/// Installs a small image and returns the phases seen and the final one.
async fn install(client: &Client, cancel: Arc<Notify>) -> (Vec<UpdatePhase>, UpdatePhase) {
    let seen = Mutex::new(Vec::new());
    let outcome = client
        .install_firmware(image(200_000), IDENTITY, cancel, |phase| {
            seen.lock().expect("lock").push(phase);
        })
        .await;

    (seen.into_inner().expect("lock"), outcome)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_passing_image_is_confirmed_with_the_new_identity() {
    // Property: the update goes through its restart and self-test, and only
    // then reports success, naming the identity before and after.
    let dir = TempDir::new("update-pass");
    let (_sim, client) = connected_pair(&dir, |_| {}).await;

    let (seen, outcome) = install(&client, Arc::new(Notify::new())).await;

    assert_eq!(
        outcome,
        UpdatePhase::Confirmed {
            before: sim::DEFAULT_FIRMWARE.to_owned(),
            after: IDENTITY.to_owned(),
        }
    );
    assert!(seen.contains(&UpdatePhase::Restarting));
    assert_eq!(seen.last(), Some(&outcome));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_failing_self_test_reports_why_it_rolled_back() {
    // Property: a rollback is not a success, and it names the stream.
    let dir = TempDir::new("update-rollback");
    let (_sim, client) = connected_pair(&dir, |config| {
        config.update_outcome = UpdateOutcome::Rollback;
    })
    .await;

    let (_, outcome) = install(&client, Arc::new(Notify::new())).await;

    assert_eq!(
        outcome,
        UpdatePhase::RolledBack {
            error: 12,
            detail: 0
        }
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn cancelling_keeps_the_running_image_and_the_connection() {
    // Property: a cancel before the image is verified ends the update there.
    let dir = TempDir::new("update-cancel");
    let (_sim, client) = connected_pair(&dir, |_| {}).await;

    // The permit waits for the transfer's first look.
    let cancel = Arc::new(Notify::new());
    cancel.notify_one();

    let (seen, outcome) = install(&client, cancel).await;

    assert_eq!(outcome, UpdatePhase::Cancelled);
    assert!(!seen.contains(&UpdatePhase::Restarting));

    // The device says so too, and not only this side.
    let status = client.update_status().await.expect("status");
    assert_eq!(status.state, protocol::UpdateState::Failed);
    assert_eq!(status.error, protocol::UpdateError::Cancelled);

    assert_eq!(
        client
            .device_info()
            .await
            .expect("still connected")
            .c5_identity,
        sim::DEFAULT_FIRMWARE
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_update_reconnects_with_automatic_connection_off() {
    // Property: the verdict comes in whatever the device's connection setting.
    let dir = TempDir::new("update-no-auto");
    let (_sim, client) = connected_pair(&dir, |_| {}).await;
    client
        .set_auto_connect(sim_id(), false)
        .await
        .expect("auto-connect off");

    let (_, outcome) = install(&client, Arc::new(Notify::new())).await;

    assert!(matches!(outcome, UpdatePhase::Confirmed { .. }));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn running_capture_refuses_the_update_with_its_reason() {
    // Property: the refusal reaches the caller by name, and nothing restarts.
    let dir = TempDir::new("update-capture");
    let (_sim, client) = connected_pair(&dir, |_| {}).await;
    client.start_capture().await.expect("start");

    let (seen, outcome) = install(&client, Arc::new(Notify::new())).await;

    assert!(matches!(
        outcome,
        UpdatePhase::Failed { reason: Some(ref reason), .. } if reason == "INVALID_STATE"
    ));
    assert!(!seen.contains(&UpdatePhase::Restarting));
}
