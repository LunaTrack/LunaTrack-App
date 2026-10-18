//! Command arguments and errors, plus commands run against a mock Tauri app
//! (no webview, no display).

use std::net::Ipv4Addr;
use std::path::Path;

use client::{Client, ClientConfig};
use facial_v2_pc_lib::commands::{
    CommandError, get_build_info, get_network_info, list_devices, parse_id, to_hex,
};
use facial_v2_pc_lib::frames::FrameHub;
use facial_v2_pc_lib::state::AppState;
use tauri::Manager;
use tauri::test::{MockRuntime, mock_app};

/// A mock app with a client on loopback and ephemeral ports, state in `dir`.
fn app_with_client(dir: &Path) -> tauri::App<MockRuntime> {
    let app = mock_app();
    let config = ClientConfig {
        discovery_bind: (Ipv4Addr::LOCALHOST, 0).into(),
        probe_target: (Ipv4Addr::LOCALHOST, 9).into(),
        state_dir: dir.to_path_buf(),
        ..ClientConfig::default()
    };
    let client = tauri::async_runtime::block_on(Client::start(config)).expect("client starts");
    app.manage(AppState::new(client, FrameHub::idle(), dir.to_path_buf()));

    app
}

#[test]
fn device_id_arguments_are_validated() {
    // Property: only 16 hex digits are accepted; the error says what was expected.
    let id = parse_id("53494dc500000001").expect("valid id");
    assert_eq!(client::format_device_id(&id), "53494dc500000001");

    for bad in ["", "53494dc5", "zz494dc500000001", "53494dc5000000010"] {
        let error = parse_id(bad).expect_err("must be rejected");
        assert!(error.to_string().contains("16 hexadecimal digits"));
    }
}

#[test]
fn errors_serialize_as_plain_strings() {
    // Property: invoke rejects with a bare string, not an object.
    let json = serde_json::to_value(CommandError("boom".to_owned())).expect("serialize");

    assert_eq!(json, "boom");
}

#[test]
fn status_bytes_are_hex_encoded() {
    // Property: two lower-case digits per byte, no separators.
    assert_eq!(to_hex(&[0x00, 0xab, 0x7f]), "00ab7f");
    assert_eq!(to_hex(&[]), "");
}

#[test]
fn commands_answer_through_a_mock_app() {
    // Property: commands reach the managed client and return its data.
    let dir = std::env::temp_dir().join(format!("facial_v2_pc_test_{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("temp dir");
    let app = app_with_client(&dir);

    let devices = tauri::async_runtime::block_on(list_devices(app.state())).expect("devices");
    let info = tauri::async_runtime::block_on(get_network_info(app.state())).expect("info");
    let build = tauri::async_runtime::block_on(get_build_info(app.state())).expect("build");

    assert!(devices.is_empty());
    assert_ne!(info.data_port, 0);
    assert!(build.startup_error.is_none());
    assert_eq!(build.embedded_sim, cfg!(feature = "embedded-sim"));

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn failed_startup_is_reported_by_commands() {
    // Property: a missing client yields the startup message, not a panic.
    let app = mock_app();
    app.manage(AppState::failed("port in use".to_owned()));

    let list = tauri::async_runtime::block_on(list_devices(app.state()));
    let build = tauri::async_runtime::block_on(get_build_info(app.state())).expect("build");

    assert_eq!(list.expect_err("no client").to_string(), "port in use");
    assert_eq!(build.startup_error.as_deref(), Some("port in use"));
}
