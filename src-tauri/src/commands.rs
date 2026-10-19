//! Tauri commands that the frontend calls with `invoke`.
//!
//! Arguments are camelCase on the JavaScript side. Errors reach the frontend
//! as a short string.

use std::fmt;

use client::{DeviceView, SessionView, StatsView, parse_device_id};
use serde::Serialize;
use tauri::State;
use tauri::ipc::{Channel, InvokeResponseBody};

use crate::settings::UiSettings;
use crate::state::AppState;

/// A command failure. It serializes to its message so `invoke` rejects with a
/// plain string.
#[derive(Debug, PartialEq, Eq, Serialize)]
#[serde(transparent)]
pub struct CommandError(pub String);

impl fmt::Display for CommandError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl From<client::ClientError> for CommandError {
    fn from(error: client::ClientError) -> Self {
        Self(error.to_string())
    }
}

impl From<String> for CommandError {
    fn from(message: String) -> Self {
        Self(message)
    }
}

/// Result type of every command.
pub type CommandResult<T> = Result<T, CommandError>;

/// Network addresses and the data port, for showing the user where the app
/// listens.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NetworkInfo {
    /// Address the app receives `DISCOVERY` on.
    pub discovery_addr: String,

    /// Address of the control socket.
    pub control_addr: String,

    /// UDP port the camera data is sent to.
    pub data_port: u16,
}

/// What this build can do and whether the client is running.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BuildInfo {
    /// The embedded simulator commands exist in this build.
    pub embedded_sim: bool,

    /// Crate version.
    pub version: &'static str,

    /// Why the client could not start (for example, the discovery port is
    /// taken by another instance), or `None` when it is running.
    pub startup_error: Option<String>,
}

/// Parses a device id argument (16 hex digits) into the protocol type.
pub fn parse_id(text: &str) -> CommandResult<protocol::DeviceId> {
    parse_device_id(text).ok_or_else(|| {
        CommandError(format!(
            "invalid device id {text:?}: expected 16 hexadecimal digits"
        ))
    })
}

/// Build flags and startup health; works even when the client is down.
#[tauri::command]
pub async fn get_build_info(state: State<'_, AppState>) -> CommandResult<BuildInfo> {
    Ok(BuildInfo {
        embedded_sim: cfg!(feature = "embedded-sim"),
        version: env!("CARGO_PKG_VERSION"),
        startup_error: state.startup_error().map(str::to_owned),
    })
}

/// The display preferences; works even when the client is down.
#[tauri::command]
pub async fn get_ui_settings(state: State<'_, AppState>) -> CommandResult<UiSettings> {
    Ok(state.ui_settings())
}

/// Stores the display preferences and returns them as normalized (clamped
/// scale, supported locale).
#[tauri::command]
pub async fn set_ui_settings(
    state: State<'_, AppState>,
    settings: UiSettings,
) -> CommandResult<UiSettings> {
    Ok(state.set_ui_settings(settings)?)
}

/// Discovered and paired devices.
#[tauri::command]
pub async fn list_devices(state: State<'_, AppState>) -> CommandResult<Vec<DeviceView>> {
    Ok(state.client()?.devices())
}

/// The current session state.
#[tauri::command]
pub async fn get_session(state: State<'_, AppState>) -> CommandResult<SessionView> {
    Ok(state.client()?.session())
}

/// The current counters.
#[tauri::command]
pub async fn get_stats(state: State<'_, AppState>) -> CommandResult<StatsView> {
    Ok(state.client()?.stats())
}

/// Broadcasts a `PROBE` so devices announce themselves right away.
#[tauri::command]
pub async fn probe(state: State<'_, AppState>) -> CommandResult<()> {
    Ok(state.client()?.probe().await?)
}

/// Pairs with a device using its key and connects.
#[tauri::command]
pub async fn pair(state: State<'_, AppState>, device_id: String, key: String) -> CommandResult<()> {
    let id = parse_id(&device_id)?;

    Ok(state.client()?.pair(id, key).await?)
}

/// Connects to a paired device with its stored session.
#[tauri::command]
pub async fn connect(state: State<'_, AppState>, device_id: String) -> CommandResult<()> {
    let id = parse_id(&device_id)?;

    Ok(state.client()?.connect(id).await?)
}

/// Ends the current connection.
#[tauri::command]
pub async fn disconnect(state: State<'_, AppState>) -> CommandResult<()> {
    Ok(state.client()?.disconnect().await?)
}

/// Removes a device's stored session.
#[tauri::command]
pub async fn forget(state: State<'_, AppState>, device_id: String) -> CommandResult<()> {
    let id = parse_id(&device_id)?;

    Ok(state.client()?.forget(id).await?)
}

/// Enables or disables automatic connection to a paired device.
#[tauri::command]
pub async fn set_auto_connect(
    state: State<'_, AppState>,
    device_id: String,
    enabled: bool,
) -> CommandResult<()> {
    let id = parse_id(&device_id)?;

    Ok(state.client()?.set_auto_connect(id, enabled).await?)
}

/// Starts capture and returns the new epoch.
#[tauri::command]
pub async fn start_capture(state: State<'_, AppState>) -> CommandResult<u16> {
    Ok(state.client()?.start_capture().await?)
}

/// Stops capture.
#[tauri::command]
pub async fn stop_capture(state: State<'_, AppState>) -> CommandResult<()> {
    Ok(state.client()?.stop_capture().await?)
}

/// Restarts capture and returns the new epoch.
#[tauri::command]
pub async fn restart_capture(state: State<'_, AppState>) -> CommandResult<u16> {
    Ok(state.client()?.restart_capture().await?)
}

/// The device's status bytes as lower-case hex (the layout is not specified yet).
#[tauri::command]
pub async fn get_status(state: State<'_, AppState>) -> CommandResult<String> {
    let bytes = state.client()?.status().await?;

    Ok(to_hex(&bytes))
}

/// Where the app listens, for display and troubleshooting.
#[tauri::command]
pub async fn get_network_info(state: State<'_, AppState>) -> CommandResult<NetworkInfo> {
    let client = state.client()?;

    Ok(NetworkInfo {
        discovery_addr: client.discovery_addr().to_string(),
        control_addr: client.control_addr().to_string(),
        data_port: client.data_port(),
    })
}

/// Sends decoded frames to `channel` as raw binary messages (layout in
/// [`crate::frames`]). A second call replaces the first subscriber.
#[tauri::command]
pub async fn subscribe_frames(
    state: State<'_, AppState>,
    channel: Channel<InvokeResponseBody>,
) -> CommandResult<()> {
    state.frames.subscribe(channel);

    Ok(())
}

/// Stops frame delivery; later frames are discarded until `subscribe_frames`
/// is called again. Succeeds when nobody is subscribed.
#[tauri::command]
pub async fn unsubscribe_frames(state: State<'_, AppState>) -> CommandResult<()> {
    state.frames.unsubscribe();

    Ok(())
}

/// Lower-case hex of `bytes`, two digits per byte.
pub fn to_hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}
