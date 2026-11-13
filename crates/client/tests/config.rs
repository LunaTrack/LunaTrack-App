//! Device configuration through the client: the crop scale's restart, the
//! per-camera save, the adopted device name and the device's notices.

mod common;

use std::time::Duration;

use client::{Client, ClientError, ClientEvent, DeviceEvent};
use common::*;
use protocol::{
    ConfigEntry, ConfigOp, Configure, Event, PARAM_WILDCARD, ReasonCode, TARGET_GLOBAL,
    capture_param as cp, device_param as dp,
};
use sim::SimHandle;

const LIMIT: Duration = Duration::from_secs(8);

/// A simulator and a client connected to it.
async fn connected_pair(dir: &TempDir) -> (SimHandle, Client) {
    let port = reserve_port();
    let sim = start_sim(port, None, |_| {});
    let client = start_client(dir.path(), port, sim.control_addr(), |_| {}).await;
    wait_for(LIMIT, "the simulator to be listed", || sees_sim(&client)).await;
    client
        .pair(sim_id(), KEY.to_owned(), false)
        .await
        .expect("pair");

    (sim, client)
}

/// The value of one numeric capture parameter.
async fn capture_value(client: &Client, param: u8, target: u8) -> i32 {
    let reply = client
        .configure_capture(Configure {
            op: ConfigOp::Get,
            entries: vec![ConfigEntry::numeric(param, target, 0)],
        })
        .await
        .expect("GET");

    match reply.entries.first() {
        Some(ConfigEntry::Numeric { value, .. }) => *value,
        other => panic!("unexpected entry {other:?}"),
    }
}

/// The entries a crop change sends: scale and window of one camera.
fn roi_entries(camera: u8, scale: i32, x: i32, y: i32) -> Vec<ConfigEntry> {
    vec![
        ConfigEntry::numeric(cp::ROI_SCALE, camera, scale),
        ConfigEntry::numeric(cp::ROI_X, camera, x),
        ConfigEntry::numeric(cp::ROI_Y, camera, y),
    ]
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn scale_change_restarts_running_capture_and_applies_the_window() {
    // Property: running capture is stopped for the SET and comes back with a
    // new epoch, and the scale and window are in effect afterwards.
    let dir = TempDir::new("roi-running");
    let (_sim, client) = connected_pair(&dir).await;
    let first = client.start_capture().await.expect("start");

    let outcome = client
        .set_capture_restarting(roi_entries(1, 1, 300, 100))
        .await
        .expect("stop");

    let reply = outcome.set.expect("SET");
    assert_eq!(reply.entries.len(), 3);

    let epoch = outcome.restart.expect("had to restart").expect("restart");
    assert_ne!(epoch, first);
    assert_eq!(epoch_of(&client), Some(epoch));

    assert_eq!(capture_value(&client, cp::ROI_SCALE, 1).await, 1);
    assert_eq!(capture_value(&client, cp::ROI_X, 1).await, 300);
    assert_eq!(capture_value(&client, cp::ROI_Y, 1).await, 100);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn refused_scale_change_still_restarts_capture() {
    // Property: a window outside the new scale is refused, nothing changes, and
    // capture runs again because the user still wants it.
    let dir = TempDir::new("roi-refused");
    let (_sim, client) = connected_pair(&dir).await;
    client.start_capture().await.expect("start");

    let outcome = client
        .set_capture_restarting(roi_entries(0, 0, 400, 8))
        .await
        .expect("stop");

    let refusal = outcome.set.expect_err("window out of range");
    assert_eq!(refusal.reason(), Some(ReasonCode::InvalidParam));

    let epoch = outcome.restart.expect("had to restart").expect("restart");
    assert_eq!(epoch_of(&client), Some(epoch));

    assert_eq!(capture_value(&client, cp::ROI_SCALE, 0).await, 0);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn scale_change_while_stopped_leaves_capture_stopped() {
    // Property: with capture stopped nothing restarts, so the popup's Discard
    // cannot start capture by accident.
    let dir = TempDir::new("roi-stopped");
    let (_sim, client) = connected_pair(&dir).await;

    let outcome = client
        .set_capture_restarting(roi_entries(2, 1, 208, 128))
        .await
        .expect("no stop");

    outcome.set.expect("SET");
    assert_eq!(outcome.restart, None);
    assert_eq!(epoch_of(&client), None);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn stopped_only_parameter_is_refused_while_running() {
    // Property: a plain SET of ROI_SCALE during capture names the entry, which
    // is why it goes through set_capture_restarting.
    let dir = TempDir::new("roi-plain");
    let (_sim, client) = connected_pair(&dir).await;
    client.start_capture().await.expect("start");

    let refused = client
        .configure_capture(Configure {
            op: ConfigOp::Set,
            entries: vec![ConfigEntry::numeric(cp::ROI_SCALE, 0, 1)],
        })
        .await;

    match refused {
        Err(ClientError::Nack { reason, detail, .. }) => {
            assert_eq!(reason, ReasonCode::InvalidState);
            assert_eq!(detail, 0);
        }
        other => panic!("expected a refusal, got {other:?}"),
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn new_device_name_reaches_the_device_list() {
    // Property: a connected device announces no new name, so the reply alone
    // must update what the UI lists.
    let dir = TempDir::new("name");
    let (_sim, client) = connected_pair(&dir).await;

    client
        .configure_device(Configure {
            op: ConfigOp::Set,
            entries: vec![ConfigEntry::text(dp::DEVICE_NAME, "renamed")],
        })
        .await
        .expect("SET");

    let listed = client
        .devices()
        .into_iter()
        .find(|device| device.connected)
        .expect("connected device");
    assert_eq!(listed.name, "renamed");
    assert_eq!(client.session().device_name.as_deref(), Some("renamed"));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn device_notices_become_client_events() {
    // Property: changes from elsewhere reach subscribers, so forms can reload.
    let dir = TempDir::new("notices");
    let (sim, client) = connected_pair(&dir).await;
    let mut events = client.subscribe();

    sim.send_event(Event::ConfigChanged { domain: 1 });
    sim.send_event(Event::Ag32Rebooted {
        boot_id: 7,
        reset_cause: 1,
    });

    let mut seen = Vec::new();
    while seen.len() < 2 {
        let event = tokio::time::timeout(LIMIT, events.recv())
            .await
            .expect("device events in time")
            .expect("event channel open");

        if let ClientEvent::Device(device) = event {
            seen.push(device);
        }
    }

    assert_eq!(
        seen,
        vec![
            DeviceEvent::ConfigChanged { domain: 1 },
            DeviceEvent::Ag32Rebooted
        ]
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn timing_margin_event_reaches_subscribers_for_a_real_camera_only() {
    // Property: the widened blanking becomes a device event, and an event for
    // a camera the device does not have is dropped.
    let dir = TempDir::new("margin");
    let (sim, client) = connected_pair(&dir).await;
    let mut events = client.subscribe();

    sim.send_event(Event::CameraTimingMargin {
        camera: 7,
        hblank: 1,
        steps: 1,
    });
    sim.send_event(Event::CameraTimingMargin {
        camera: 1,
        hblank: 220,
        steps: 2,
    });

    let seen = loop {
        let event = tokio::time::timeout(LIMIT, events.recv())
            .await
            .expect("device event in time")
            .expect("event channel open");

        if let ClientEvent::Device(device) = event {
            break device;
        }
    };

    assert_eq!(
        seen,
        DeviceEvent::CameraTimingMargin {
            camera: 1,
            hblank: 220,
            steps: 2
        }
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn wildcard_get_reads_every_target_and_the_name() {
    // Property: the requests the forms load with return each camera's values,
    // the global ones and the string.
    let dir = TempDir::new("wildcard");
    let (_sim, client) = connected_pair(&dir).await;

    for target in [TARGET_GLOBAL, 0, 1, 2] {
        let capture = client
            .configure_capture(Configure {
                op: ConfigOp::Get,
                entries: vec![ConfigEntry::numeric(PARAM_WILDCARD, target, 0)],
            })
            .await
            .expect("capture GET");

        assert!(!capture.entries.is_empty());
        assert!(
            capture.entries.iter().all(
                |entry| matches!(entry, ConfigEntry::Numeric { target: t, .. } if *t == target)
            )
        );
    }

    let device = client
        .configure_device(Configure {
            op: ConfigOp::Get,
            entries: vec![
                ConfigEntry::numeric(PARAM_WILDCARD, TARGET_GLOBAL, 0),
                ConfigEntry::text(dp::DEVICE_NAME, ""),
            ],
        })
        .await
        .expect("device GET");
    assert!(device.entries.iter().any(
        |entry| matches!(entry, ConfigEntry::Text { param, .. } if *param == dp::DEVICE_NAME)
    ));
}
