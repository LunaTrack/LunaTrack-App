//! The user's whole journey through the Tauri layer: the real commands run
//! against the real client and the embedded simulator on a mock app.
#![cfg(feature = "embedded-sim")]

use std::net::Ipv4Addr;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use client::{Client, ClientConfig};
use codec::{FRAME_PIXELS, reconstruct};
use facial_v2_pc_lib::commands::{
    disconnect, list_devices, pair, start_capture, stop_capture, subscribe_frames,
    unsubscribe_frames,
};
use facial_v2_pc_lib::frames::{FRAME_HEADER_BYTES, FRAME_MESSAGE_BYTES, FrameHub};
use facial_v2_pc_lib::sim::{start_embedded_sim, stop_embedded_sim};
use facial_v2_pc_lib::state::AppState;
use facial_v2_pc_lib::{CLIENT_EVENT, forward_events};
use serde_json::Value;
use tauri::ipc::{Channel, InvokeResponseBody};
use tauri::test::{MockRuntime, mock_app};
use tauri::{Listener, Manager};

const LIMIT: Duration = Duration::from_secs(10);

/// Removes the temp directory when the test ends, also on a panic.
struct TempDir(std::path::PathBuf);

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Polls `condition` until it holds; panics with `what` after [`LIMIT`].
async fn wait_for(what: &str, mut condition: impl FnMut() -> bool) {
    let deadline = Instant::now() + LIMIT;

    while Instant::now() < deadline {
        if condition() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }

    assert!(condition(), "timed out waiting for {what}");
}

/// The `type` of an event payload, `{ type, data }`.
fn event_type(event: &Value) -> &str {
    event["type"].as_str().unwrap_or_default()
}

#[test]
fn full_user_journey_delivers_exact_frames_and_ordered_events() {
    // Property: start sim, pair, capture and stop through the commands yield
    // frames of every stream that match the simulator's content bit for bit,
    // and the frontend sees devices, then connected, then stats events.
    let dir =
        TempDir(std::env::temp_dir().join(format!("facial_v2_pc_full_{}", std::process::id())));
    std::fs::create_dir_all(&dir.0).expect("temp dir");

    // Loopback and ephemeral ports keep the run isolated from other instances.
    let app = mock_app();
    let config = ClientConfig {
        discovery_bind: (Ipv4Addr::LOCALHOST, 0).into(),
        probe_target: (Ipv4Addr::LOCALHOST, 9).into(),
        control_bind: (Ipv4Addr::LOCALHOST, 0).into(),
        data_bind: (Ipv4Addr::LOCALHOST, 0).into(),
        state_dir: dir.0.clone(),
        ..ClientConfig::default()
    };
    let client = tauri::async_runtime::block_on(Client::start(config)).expect("client starts");

    // Listen before anything can happen so no event is missed.
    let events: Arc<Mutex<Vec<Value>>> = Arc::default();
    let sink = Arc::clone(&events);
    app.handle().listen(CLIENT_EVENT, move |event| {
        if let Ok(value) = serde_json::from_str(event.payload()) {
            sink.lock().expect("events lock").push(value);
        }
    });
    forward_events::<MockRuntime>(app.handle().clone(), &client);

    let receiver = client.take_frame_receiver().expect("frame receiver");
    app.manage(AppState::new(
        client,
        FrameHub::start(receiver),
        dir.0.clone(),
    ));

    tauri::async_runtime::block_on(async {
        let started = start_embedded_sim(app.state(), None)
            .await
            .expect("sim starts");

        // The simulator announces itself to the client's discovery socket.
        let deadline = Instant::now() + LIMIT;
        while list_devices(app.state()).await.expect("devices").is_empty() {
            assert!(
                Instant::now() < deadline,
                "timed out waiting for the simulator to be listed"
            );
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        let devices = list_devices(app.state()).await.expect("devices");
        assert_eq!(devices.len(), 1);
        let device_id = devices[0].device_id.clone();

        pair(app.state(), device_id.clone(), started.key, false, false)
            .await
            .expect("pair");

        // Collect raw frame messages exactly as the webview would get them.
        let messages: Arc<Mutex<Vec<Vec<u8>>>> = Arc::default();
        let collected = Arc::clone(&messages);
        let channel = Channel::new(move |body| {
            if let InvokeResponseBody::Raw(bytes) = body {
                collected.lock().expect("messages lock").push(bytes);
            }

            Ok(())
        });
        subscribe_frames(app.state(), channel)
            .await
            .expect("subscribe");

        let epoch = start_capture(app.state()).await.expect("start capture");

        wait_for("three frames of every stream", || {
            let messages = messages.lock().expect("messages lock");
            (0..3).all(|stream| messages.iter().filter(|m| m[0] == stream).count() >= 3)
        })
        .await;

        // Stop first so the list no longer changes while it is checked.
        stop_capture(app.state()).await.expect("stop capture");
        unsubscribe_frames(app.state()).await.expect("unsubscribe");

        // The guard must not live across the awaits below.
        {
            let messages = messages.lock().expect("messages lock");
            for message in messages.iter() {
                assert_eq!(message.len(), FRAME_MESSAGE_BYTES);
                assert_eq!(message[1], 0, "reserved byte");

                let stream = message[0];
                let message_epoch = u16::from_le_bytes([message[2], message[3]]);
                let frame_index =
                    u64::from_le_bytes(message[4..FRAME_HEADER_BYTES].try_into().expect("8 bytes"));
                assert!(stream < 3);
                assert_eq!(message_epoch, epoch);

                let expected = reconstruct(&sim::synthetic_frame(stream, frame_index));
                assert_eq!(message[FRAME_HEADER_BYTES..].len(), FRAME_PIXELS);
                assert!(
                    message[FRAME_HEADER_BYTES..] == expected[..],
                    "stream {stream} frame {frame_index} differs from the reference"
                );
            }
        }

        // Events are forwarded asynchronously; wait for stats after `connected`.
        wait_for("a stats event after connected", || {
            let events = events.lock().expect("events lock");
            events
                .iter()
                .position(|e| {
                    event_type(e) == "session" && e["data"]["state"]["kind"] == "connected"
                })
                .is_some_and(|at| events.iter().skip(at).any(|e| event_type(e) == "stats"))
        })
        .await;

        {
            let events = events.lock().expect("events lock");
            let devices_at = events
                .iter()
                .position(|e| {
                    event_type(e) == "devices"
                        && e["data"].as_array().is_some_and(|list| {
                            list.iter().any(|d| d["deviceId"] == device_id.as_str())
                        })
                })
                .expect("a devices event with the simulator");
            let connected_at = events
                .iter()
                .position(|e| {
                    event_type(e) == "session" && e["data"]["state"]["kind"] == "connected"
                })
                .expect("a connected session event");

            // The client may emit idle stats earlier; capture produces more.
            let stats_after = events
                .iter()
                .skip(connected_at)
                .any(|e| event_type(e) == "stats");

            assert!(devices_at < connected_at, "devices before connected");
            assert!(stats_after, "stats after connected");
        }

        disconnect(app.state()).await.expect("disconnect");
        stop_embedded_sim(app.state()).await.expect("stop sim");
    });

    // Mirror the app's exit path: the client needs ownership to shut down.
    let client = app.state::<AppState>().take_client().expect("client");
    let client = Arc::try_unwrap(client).unwrap_or_else(|_| panic!("client still shared"));
    tauri::async_runtime::block_on(client.shutdown());
}
