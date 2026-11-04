//! The encryption policy, what this PC requires per device, and the session list.

mod common;

use std::time::Duration;

use client::{Client, ClientError, Registry, SessionEntryView};
use common::*;
use protocol::{
    CONFIRM_VALUE, ConfigEntry, ConfigOp, Configure, ReasonCode, SessionId, SessionPage,
    TARGET_GLOBAL, device_param,
};
use sim::{FaultConfig, SimHandle};

const LIMIT: Duration = Duration::from_secs(8);

/// A simulator with the given boot policy and a client that sees it, not paired.
async fn listed(dir: &TempDir, policy: u8) -> (SimHandle, Client) {
    let port = reserve_port();
    let sim = start_sim(port, None, |config| config.data_encryption = policy);
    let client = start_client(dir.path(), port, sim.control_addr(), |_| {}).await;
    wait_for(LIMIT, "the simulator to be listed", || sees_sim(&client)).await;

    (sim, client)
}

/// A simulator with the default policy and a client paired with it.
async fn paired(dir: &TempDir) -> (SimHandle, Client) {
    let (sim, client) = listed(dir, 1).await;
    client
        .pair(sim_id(), KEY.to_owned(), false)
        .await
        .expect("pair");

    (sim, client)
}

/// `DATA_ENCRYPTION` in effect on the device.
async fn policy_of(client: &Client) -> ConfigEntry {
    let reply = client
        .configure_device(Configure {
            op: ConfigOp::Get,
            entries: vec![entry(0)],
        })
        .await
        .expect("GET");

    reply.entries[0].clone()
}

/// An entry of `DATA_ENCRYPTION`.
fn entry(value: i32) -> ConfigEntry {
    ConfigEntry::numeric(device_param::DATA_ENCRYPTION, TARGET_GLOBAL, value)
}

/// Whether this PC requires encryption from the device, as stored on disk.
fn stored_flag(dir: &TempDir) -> bool {
    Registry::open(dir.path())
        .expect("registry")
        .get(&sim_id())
        .expect("device")
        .encrypt_data
}

/// Lowers the policy behind this PC's back, as another PC would.
async fn turn_off_on_the_device(client: &Client) {
    client
        .configure_device(Configure {
            op: ConfigOp::Set,
            entries: vec![
                entry(0),
                ConfigEntry::numeric(device_param::CONFIRM, TARGET_GLOBAL, CONFIRM_VALUE as i32),
            ],
        })
        .await
        .expect("SET");
}

#[test]
fn a_session_list_decodes_from_its_bytes_into_a_view() {
    // Property: the layout of the spec, `total` and `count` then id, `idle_s`,
    // `current` and `pc_name`, gives the fields the table shows.
    let mut bytes = vec![1u8, 1];
    bytes.extend_from_slice(&[0xAB; 8]);
    bytes.extend_from_slice(&300u32.to_le_bytes());
    bytes.push(1);
    bytes.push(3);
    bytes.extend_from_slice(b"lab");

    let page = SessionPage::decode(&bytes).expect("decode");

    assert_eq!(
        SessionEntryView::from(&page.entries[0]),
        SessionEntryView {
            session_id: "ab".repeat(8),
            idle_s: 300,
            current: true,
            pc_name: "lab".to_owned(),
        }
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn turning_encryption_off_reconnects_plaintext_and_is_saved() {
    // Property: Off carries its confirmation, is saved, stops this PC from
    // requiring encryption, and the connection follows at once.
    let dir = TempDir::new("policy-off");
    let (_sim, client) = paired(&dir).await;
    assert!(client.session().encrypted);

    let outcome = client.set_encryption_policy(0, true).await.expect("set");

    assert!(outcome.reconnected && !outcome.next_connection);
    assert!(is_connected(&client));
    assert!(!client.session().encrypted);
    assert_eq!(policy_of(&client).await, entry(0));
    assert!(!stored_flag(&dir));
    assert!(!client.devices()[0].encrypt_data);

    // Only a saved value is back after a restart.
    client.reboot().await.expect("reboot");
    wait_for(LIMIT, "the connection after the restart", || {
        is_connected(&client)
    })
    .await;
    assert_eq!(policy_of(&client).await, entry(0));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn raising_encryption_again_reconnects_encrypted_and_is_saved() {
    // Property: raising needs no confirmation, and this PC requires encryption
    // again, so the device cannot go back without a deliberate change here.
    let dir = TempDir::new("policy-raise");
    let (_sim, client) = paired(&dir).await;
    client.set_encryption_policy(0, true).await.expect("off");

    let outcome = client.set_encryption_policy(2, true).await.expect("raise");

    assert!(outcome.reconnected);
    assert!(client.session().encrypted);
    assert!(stored_flag(&dir));

    client.reboot().await.expect("reboot");
    wait_for(LIMIT, "the connection after the restart", || {
        is_connected(&client)
    })
    .await;
    assert_eq!(policy_of(&client).await, entry(2));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_connection_that_already_fits_is_left_alone() {
    // Property: going from Always to Allowed confirms the lowering, and the
    // connection stays encrypted, so nothing is dropped.
    let dir = TempDir::new("policy-keep");
    let (_sim, client) = paired(&dir).await;
    client.set_encryption_policy(2, true).await.expect("always");

    let outcome = client
        .set_encryption_policy(1, true)
        .await
        .expect("allowed");

    assert!(!outcome.reconnected && !outcome.next_connection);
    assert!(client.session().encrypted);
    assert_eq!(policy_of(&client).await, entry(1));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn running_capture_keeps_the_connection_until_the_next_one() {
    // Property: a change during capture says it waits for the next connection,
    // which then follows it.
    let dir = TempDir::new("policy-running");
    let (_sim, client) = paired(&dir).await;
    client.start_capture().await.expect("start");

    let outcome = client.set_encryption_policy(0, true).await.expect("set");

    assert!(outcome.next_connection && !outcome.reconnected);
    assert!(client.session().encrypted);

    client.disconnect().await.expect("disconnect");
    client.connect(sim_id(), false).await.expect("connect");
    assert!(!client.session().encrypted);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn lowering_without_the_users_agreement_is_denied() {
    // Property: a form that took a lowering for a raise, because it showed an
    // old value, gets the device's refusal, and nothing changes.
    let dir = TempDir::new("policy-denied");
    let (_sim, client) = paired(&dir).await;

    let result = client.set_encryption_policy(0, false).await;

    assert!(matches!(
        result,
        Err(ClientError::Nack {
            reason: ReasonCode::Denied,
            ..
        })
    ));
    assert_eq!(policy_of(&client).await, entry(1));
    assert!(stored_flag(&dir));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn pairing_again_does_not_inherit_a_choice_made_for_a_plaintext_device() {
    // Property: this PC stopped asking while encryption was off. Pairing again,
    // with the device back on Allowed, asks and requires it again.
    let dir = TempDir::new("pair-again");
    let (_sim, client) = paired(&dir).await;
    client.set_encryption_policy(0, true).await.expect("off");
    client
        .configure_device(Configure {
            op: ConfigOp::Set,
            entries: vec![entry(1)],
        })
        .await
        .expect("raise on the device alone");
    client.disconnect().await.expect("disconnect");

    client
        .pair(sim_id(), KEY.to_owned(), false)
        .await
        .expect("pair");

    assert!(client.session().encrypted);
    assert!(stored_flag(&dir));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_refusal_during_automatic_connection_stops_looking_for_the_device() {
    // Property: nothing retries a refusal, so the session does not stay
    // Offline as if something did, and the device says why.
    let dir = TempDir::new("auto-refused");
    let (_sim, client) = paired(&dir).await;
    turn_off_on_the_device(&client).await;
    client
        .configure_device(Configure {
            op: ConfigOp::Save,
            entries: vec![entry(0)],
        })
        .await
        .expect("SAVE");

    client.reboot().await.expect("reboot");

    wait_for(LIMIT, "the refusal", || {
        client.devices()[0].encryption_refused
    })
    .await;
    assert!(!is_offline(&client));
    assert!(stored_flag(&dir));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_plaintext_device_is_refused_until_the_user_says_otherwise() {
    // Property: a device that turned plaintext behind this PC's back is refused
    // and marked; the deliberate choice connects and persists.
    let dir = TempDir::new("recover");
    let (sim, client) = paired(&dir).await;

    turn_off_on_the_device(&client).await;
    client.disconnect().await.expect("disconnect");

    let refused = client.connect(sim_id(), false).await;

    assert!(matches!(refused, Err(ClientError::EncryptionNotEnabled)));
    assert!(client.devices()[0].encryption_refused);
    assert!(stored_flag(&dir));

    // The choice counts only once it connects: a failure must not leave a
    // stored downgrade for the automatic connection to act on later.
    sim.set_faults(FaultConfig {
        silent: true,
        ..FaultConfig::default()
    });
    assert!(
        client
            .connect_without_encryption(sim_id(), false)
            .await
            .is_err()
    );
    assert!(client.devices()[0].encryption_refused);
    assert!(stored_flag(&dir));
    sim.set_faults(FaultConfig::default());

    client
        .connect_without_encryption(sim_id(), false)
        .await
        .expect("connect");

    assert!(is_connected(&client));
    assert!(!client.session().encrypted);
    assert!(!client.devices()[0].encryption_refused);
    assert!(!stored_flag(&dir));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn pairing_with_a_plaintext_device_takes_the_same_choice_without_a_takeover() {
    // Property: the refused connection ends at once, so pairing without
    // encryption right after it finds the device free.
    let dir = TempDir::new("pair-plain");
    let (_sim, client) = listed(&dir, 0).await;

    let refused = client.pair(sim_id(), KEY.to_owned(), false).await;

    assert!(matches!(refused, Err(ClientError::EncryptionNotEnabled)));

    client
        .pair_without_encryption(sim_id(), KEY.to_owned(), false)
        .await
        .expect("pair");

    assert!(is_connected(&client));
    assert!(!client.session().encrypted);
    assert!(!stored_flag(&dir));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn sessions_can_be_listed_and_revoked_except_the_current_one() {
    // Property: every pairing leaves a session with this connection's marked;
    // the current one cannot be revoked, and revoking all others leaves it.
    let dir = TempDir::new("sessions");
    let (_sim, client) = paired(&dir).await;

    client.disconnect().await.expect("disconnect");
    client
        .pair(sim_id(), KEY.to_owned(), false)
        .await
        .expect("pair again");
    client.disconnect().await.expect("disconnect");
    client
        .pair(sim_id(), KEY.to_owned(), false)
        .await
        .expect("pair a third time");

    let list = client.list_sessions().await.expect("list");
    let views: Vec<SessionEntryView> = list.iter().map(SessionEntryView::from).collect();

    assert_eq!(views.len(), 3);
    assert_eq!(views.iter().filter(|view| view.current).count(), 1);
    assert!(views.iter().all(|view| view.session_id.len() == 16));

    let current = list.iter().find(|entry| entry.current).expect("current");
    let other = list.iter().find(|entry| !entry.current).expect("other");

    assert!(matches!(
        client.revoke_session(current.session_id).await,
        Err(ClientError::Nack {
            reason: ReasonCode::InvalidParam,
            ..
        })
    ));

    client.revoke_session(other.session_id).await.expect("one");
    assert_eq!(client.list_sessions().await.expect("list").len(), 2);

    client
        .revoke_session(SessionId::default())
        .await
        .expect("all others");

    let left = client.list_sessions().await.expect("list");
    assert_eq!(left.len(), 1);
    assert!(left[0].current);
    assert_eq!(left[0].session_id, current.session_id);
}
