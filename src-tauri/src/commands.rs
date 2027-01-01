//! Tauri commands that the frontend calls with `invoke`.
//!
//! Arguments are camelCase on the JavaScript side. Errors reach the frontend
//! as a short string.

use std::fmt;
use std::path::Path;

use crate::update::{FirmwareFile, read_firmware};
use calib::{
    Calibration, Domain, FilterMode, FilterTuning, JobKind, MonotoneCubic, ParamSpec, Point,
    Preset, normalize_points, param_specs, presets, resolve_params,
};
use client::{
    Client, ClientError, DeviceView, PolicyOutcome, SessionEntryView, SessionView, StatsView,
    StatusView, parse_device_id, parse_session_id,
};
use client::{DeviceInfoView, UpdatePhase};
use protocol::{
    ConfigEntry, ConfigOp, Configure, PARAM_WILDCARD, SessionId, TARGET_GLOBAL, device_param,
};
use serde::Serialize;
use std::collections::BTreeMap;
use std::sync::Arc;
use tauri::State;
use tauri::ipc::{Channel, InvokeResponseBody};
use tauri::{AppHandle, Manager};
use tauri_plugin_dialog::DialogExt;
use tokio::sync::oneshot;

use crate::calibration::{
    CalibrationEdit, CalibrationService, CalibrationStats, InputSource, LayoutInfo, LiveSnapshot,
    PreviewFrame,
};
use crate::config::{
    ConfigDomain, ConfigError, ConfigItem, ConfigKey, ConfigParamSpecs, RestartResult,
};
use crate::leap_release::LeapReleases;
use crate::profile::ProfileView;
use crate::settings::UiSettings;
use crate::state::AppState;
use crate::steamvr::{GazeSource, VrService, VrStatus, VrTest};
use crate::tracking::{
    LandmarksView, RecordingStateView, TrackingService, TrackingStateView, TrackingStatsView,
};
use crate::vr_calibration::{self, VrCalibration};
use crate::vr_text::{GuideText, Text};
use crate::vrcft::{self, VrcftModule};
use tracking::adapter::{ModelKind, TrackingSlot};
use tracking::osc::OutputSettings;
use tracking::store::Processor;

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
        Self(crate::config::error_text(&error))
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
pub async fn set_ui_settings(app: AppHandle, settings: UiSettings) -> CommandResult<UiSettings> {
    // It writes a file, and waits for a save already under way.
    tauri::async_runtime::spawn_blocking(move || app.state::<AppState>().set_ui_settings(settings))
        .await
        .map_err(|error| CommandError(error.to_string()))?
        .map_err(CommandError)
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

/// Pairs with a device using its key and connects. `takeover` ends another
/// PC's connection; the UI sets it only after the user confirms, and the same
/// goes for `allow_plaintext`, for a device with its encryption off.
#[tauri::command]
pub async fn pair(
    state: State<'_, AppState>,
    device_id: String,
    key: String,
    takeover: bool,
    allow_plaintext: bool,
) -> CommandResult<()> {
    let id = parse_id(&device_id)?;
    let client = state.client()?;

    if allow_plaintext {
        Ok(client.pair_without_encryption(id, key, takeover).await?)
    } else {
        Ok(client.pair(id, key, takeover).await?)
    }
}

/// Connects to a paired device with its stored session. `takeover` ends
/// another PC's connection; the UI sets it only after the user confirms.
#[tauri::command]
pub async fn connect(
    state: State<'_, AppState>,
    device_id: String,
    takeover: bool,
) -> CommandResult<()> {
    let id = parse_id(&device_id)?;

    Ok(state.client()?.connect(id, takeover).await?)
}

/// Connects to a device that answered plaintext without requiring encryption,
/// and keeps that choice once connected. The UI calls it only after the user
/// confirms, and sets `takeover` likewise.
#[tauri::command]
pub async fn connect_without_encryption(
    state: State<'_, AppState>,
    device_id: String,
    takeover: bool,
) -> CommandResult<()> {
    let id = parse_id(&device_id)?;

    Ok(state
        .client()?
        .connect_without_encryption(id, takeover)
        .await?)
}

/// Sets and saves `DATA_ENCRYPTION` of the connected device, and what this PC
/// requires from it. `lowering_confirmed` is the user's answer to the question
/// a lowering asks.
#[tauri::command]
pub async fn set_encryption_policy(
    state: State<'_, AppState>,
    policy: u8,
    lowering_confirmed: bool,
) -> CommandResult<PolicyOutcome> {
    Ok(state
        .client()?
        .set_encryption_policy(policy, lowering_confirmed)
        .await?)
}

/// The sessions stored on the connected device.
#[tauri::command]
pub async fn list_sessions(state: State<'_, AppState>) -> CommandResult<Vec<SessionEntryView>> {
    let list = state.client()?.list_sessions().await?;

    Ok(list.iter().map(SessionEntryView::from).collect())
}

/// Removes one session from the connected device, or all but the current one
/// when `session_id` is null.
#[tauri::command]
pub async fn revoke_session(
    state: State<'_, AppState>,
    session_id: Option<String>,
) -> CommandResult<()> {
    let id = match session_id {
        Some(text) => parse_session_id(&text).ok_or_else(|| {
            CommandError(format!(
                "invalid session id {text:?}: expected 16 hexadecimal digits"
            ))
        })?,
        None => SessionId::default(),
    };

    Ok(state.client()?.revoke_session(id).await?)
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

/// Starts capture and returns the new epoch, once the connection's capture
/// profile push is over.
#[tauri::command]
pub async fn start_capture(state: State<'_, AppState>) -> CommandResult<u16> {
    let _gate = state.profiles.gate.read().await;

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
    let _gate = state.profiles.gate.read().await;

    Ok(state.client()?.restart_capture().await?)
}

/// The device's decoded `STATUS` result.
#[tauri::command]
pub async fn get_status(state: State<'_, AppState>) -> CommandResult<StatusView> {
    let status = state.client()?.status().await?;

    Ok(StatusView::from(&status))
}

/// Sends one configure request to the command of `domain`.
async fn configure(
    client: &Client,
    domain: ConfigDomain,
    op: ConfigOp,
    entries: Vec<ConfigEntry>,
) -> Result<Vec<ConfigItem>, ClientError> {
    let request = Configure { op, entries };

    let reply = match domain {
        ConfigDomain::Capture => client.configure_capture(request).await?,
        ConfigDomain::Device => client.configure_device(request).await?,
    };

    Ok(reply.entries.iter().map(ConfigItem::from).collect())
}

/// The client, or the failure as a configure error.
fn config_client(state: &AppState) -> Result<std::sync::Arc<Client>, ConfigError> {
    state.client().map_err(|error| ConfigError {
        reason: "LOCAL".to_owned(),
        detail: None,
        text: error,
    })
}

/// The parameter table, so the UI builds its forms from one source.
#[tauri::command]
pub async fn config_param_specs() -> CommandResult<ConfigParamSpecs> {
    Ok(crate::config::param_specs())
}

/// Every current value of a domain.
#[tauri::command]
pub async fn get_config(
    state: State<'_, AppState>,
    domain: ConfigDomain,
) -> Result<Vec<ConfigItem>, ConfigError> {
    let client = config_client(&state)?;

    if domain == ConfigDomain::Device {
        let entries = vec![
            ConfigEntry::numeric(PARAM_WILDCARD, TARGET_GLOBAL, 0),
            ConfigEntry::text(device_param::DEVICE_NAME, ""),
        ];

        return Ok(configure(&client, domain, ConfigOp::Get, entries).await?);
    }

    // One target per request: the values of all of them exceed one reply.
    let mut items = Vec::new();
    for target in [TARGET_GLOBAL, 0, 1, 2] {
        let entries = vec![ConfigEntry::numeric(PARAM_WILDCARD, target, 0)];

        items.extend(configure(&client, domain, ConfigOp::Get, entries).await?);
    }

    Ok(items)
}

/// The current values of the named entries. `RAW_REG` reads the register its
/// value names.
#[tauri::command]
pub async fn read_config(
    state: State<'_, AppState>,
    domain: ConfigDomain,
    items: Vec<ConfigItem>,
) -> Result<Vec<ConfigItem>, ConfigError> {
    let client = config_client(&state)?;
    let entries = items.into_iter().map(ConfigEntry::from).collect();

    Ok(configure(&client, domain, ConfigOp::Get, entries).await?)
}

/// Applies values, all or none, and returns those now in effect.
#[tauri::command]
pub async fn set_config(
    state: State<'_, AppState>,
    domain: ConfigDomain,
    items: Vec<ConfigItem>,
) -> Result<Vec<ConfigItem>, ConfigError> {
    let client = config_client(&state)?;
    let entries = items.into_iter().map(ConfigEntry::from).collect();

    if domain == ConfigDomain::Device {
        return Ok(configure(&client, domain, ConfigOp::Set, entries).await?);
    }

    // A capture change waits for the connection's profile push, and what the
    // device took becomes this PC's profile.
    let _gate = state.profiles.gate.read().await;
    let reply = client
        .configure_capture(Configure {
            op: ConfigOp::Set,
            entries,
        })
        .await
        .map_err(ConfigError::from)?;

    if state.profiles.adopt_reply(&reply.entries) {
        state.profiles.schedule_auto_save(Arc::clone(&client));
    }

    Ok(reply.entries.iter().map(ConfigItem::from).collect())
}

/// Persists the named values as boot defaults, or the whole domain when `keys`
/// is empty.
#[tauri::command]
pub async fn save_config(
    state: State<'_, AppState>,
    domain: ConfigDomain,
    keys: Vec<ConfigKey>,
) -> Result<(), ConfigError> {
    let client = config_client(&state)?;
    let entries = keys
        .into_iter()
        .map(|key| ConfigEntry::numeric(key.param, key.target, 0))
        .collect();

    configure(&client, domain, ConfigOp::Save, entries).await?;

    Ok(())
}

/// Applies capture values that need capture stopped (crop scale, turbo mode,
/// frame rate target), or that disturb frames (crop window), restarting
/// capture if it runs.
#[tauri::command]
pub async fn set_capture_restarting(
    state: State<'_, AppState>,
    items: Vec<ConfigItem>,
) -> Result<RestartResult, ConfigError> {
    let client = config_client(&state)?;
    let entries = items.into_iter().map(ConfigEntry::from).collect();

    let _gate = state.profiles.gate.read().await;
    let outcome = client.set_capture_restarting(entries).await?;

    if let Ok(reply) = &outcome.set
        && state.profiles.adopt_reply(&reply.entries)
    {
        state.profiles.schedule_auto_save(Arc::clone(&client));
    }

    Ok(outcome.into())
}

/// The capture profile of the connected device: whether it is in effect, and
/// how the device's saved copy compares.
#[tauri::command]
pub async fn get_capture_profile(state: State<'_, AppState>) -> CommandResult<ProfileView> {
    Ok(state.profiles.view())
}

/// Saves the settings in effect on the device as its boot defaults, so they
/// stay with it on another PC. Writes the device's flash.
#[tauri::command]
pub async fn save_capture_profile(state: State<'_, AppState>) -> CommandResult<ProfileView> {
    let client = state.client()?;

    state.profiles.save_to_device(&client).await?;

    Ok(state.profiles.view())
}

/// Turns saving on the device by itself on or off. Turning it on saves what
/// the device does not keep yet.
#[tauri::command]
pub async fn set_capture_auto_save(
    state: State<'_, AppState>,
    enabled: bool,
) -> CommandResult<ProfileView> {
    state.profiles.set_auto_save(enabled);

    if enabled && let Ok(client) = state.client() {
        state.profiles.schedule_auto_save(client);
    }

    Ok(state.profiles.view())
}

/// Sends the profile to the connected device again, after a failed push.
#[tauri::command]
pub async fn sync_capture_profile(state: State<'_, AppState>) -> CommandResult<ProfileView> {
    let client = state.client()?;
    let device = client
        .session()
        .device_id
        .ok_or_else(|| CommandError("no device is connected".to_owned()))?;

    let round = state.profiles.begin(&device);
    state.profiles.push_begun(&client, &device, round).await;

    Ok(state.profiles.view())
}

/// Restarts the device into setup mode, where its own page takes the Wi-Fi
/// credentials. They are never sent over the unencrypted control connection.
#[tauri::command]
pub async fn enter_setup(state: State<'_, AppState>) -> CommandResult<()> {
    Ok(state.client()?.enter_setup().await?)
}

/// Reads the device's identity, uptime, faults and flags.
#[tauri::command]
pub async fn get_device_info(state: State<'_, AppState>) -> CommandResult<DeviceInfoView> {
    Ok(DeviceInfoView::from(&state.client()?.device_info().await?))
}

/// Lets the user pick a firmware file and checks it. `None` when the dialog was
/// closed. The path stays on this side, so the file checked is the one sent.
#[tauri::command]
pub async fn choose_firmware(
    app: AppHandle,
    state: State<'_, AppState>,
) -> CommandResult<Option<FirmwareFile>> {
    let (picked, chosen) = oneshot::channel();
    let mut dialog = app.dialog().file().add_filter("Firmware image", &["bin"]);

    // Modal, so that Update cannot be pressed behind it.
    if let Some(window) = app.get_webview_window("main") {
        dialog = dialog.set_parent(&window);
    }

    dialog.pick_file(move |path| {
        let _ = picked.send(path);
    });

    let Some(path) = chosen.await.ok().flatten() else {
        return Ok(None);
    };
    let path = path.into_path().map_err(|error| error.to_string())?;

    let (file, image) = tauri::async_runtime::spawn_blocking(move || read_firmware(&path))
        .await
        .map_err(|error| error.to_string())??;

    state.update.choose(&file, image)?;

    Ok(Some(file))
}

/// Updates the device to the chosen file on a task of its own, and returns at
/// once. `channel` gets each phase, the last of them final.
#[tauri::command]
pub async fn start_update(
    state: State<'_, AppState>,
    channel: Channel<UpdatePhase>,
) -> CommandResult<()> {
    Ok(state.update.start(state.client()?, channel)?)
}

/// Asks the running update to cancel. Its final phase says how that went.
#[tauri::command]
pub async fn cancel_update(state: State<'_, AppState>) -> CommandResult<()> {
    state.update.cancel();

    Ok(())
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

/// The tunable parameters of every filter mode that has any.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FilterParamSpecs {
    /// Parameters of the smooth filter.
    pub smooth: Vec<ParamSpec>,

    /// Parameters of the predict filter (a superset of smooth).
    pub predict: Vec<ParamSpec>,
}

/// Most points `sample_curve` returns.
const MAX_CURVE_SAMPLES: u32 = 1024;

/// The calibration layout, why an override was ignored (if it was) and the
/// actions the engine cannot run.
#[tauri::command]
pub async fn get_calibration_layout(state: State<'_, AppState>) -> CommandResult<LayoutInfo> {
    Ok(state.calibration().layout_info())
}

/// The current calibration, complete for the layout.
#[tauri::command]
pub async fn get_calibration(state: State<'_, AppState>) -> CommandResult<Calibration> {
    Ok(state.calibration().calibration())
}

/// Applies one edit and returns the whole normalized calibration.
///
/// `persist` defaults to true; a slider sends false while it is dragged.
#[tauri::command]
pub async fn edit_calibration(
    state: State<'_, AppState>,
    edit: CalibrationEdit,
    persist: Option<bool>,
) -> CommandResult<Calibration> {
    Ok(state.calibration().edit(edit, persist.unwrap_or(true))?)
}

/// Parameter descriptions for building the filter fine-tune UI.
#[tauri::command]
pub async fn filter_param_specs() -> CommandResult<FilterParamSpecs> {
    Ok(FilterParamSpecs {
        smooth: param_specs(FilterMode::Smooth),
        predict: param_specs(FilterMode::Predict),
    })
}

/// The concrete parameter values `tuning` means for `mode`, so the UI can
/// show what a strength does.
#[tauri::command]
pub async fn resolve_filter_params(
    mode: FilterMode,
    tuning: FilterTuning,
    fast: Option<bool>,
) -> CommandResult<BTreeMap<String, f32>> {
    Ok(resolve_params(mode, &tuning, fast.unwrap_or(false)))
}

/// Samples the monotone curve through `points` (normalized for `domain`
/// first) at `n` evenly spaced inputs; `n` is clamped to 2..=1024.
#[tauri::command]
pub async fn sample_curve(points: Vec<Point>, domain: Domain, n: u32) -> CommandResult<Vec<Point>> {
    let points = normalize_points(&points, domain);
    let n = n.clamp(2, MAX_CURVE_SAMPLES) as usize;

    Ok(MonotoneCubic::new(&points).sample(domain, n))
}

/// The preset curves offered for `domain`.
#[tauri::command]
pub async fn curve_presets(domain: Domain) -> CommandResult<Vec<Preset>> {
    Ok(presets(domain))
}

/// Sends a live snapshot of `item` to `channel` on every engine tick. A second
/// call replaces the first watcher.
#[tauri::command]
pub async fn watch_calibration(
    state: State<'_, AppState>,
    item: String,
    channel: Channel<LiveSnapshot>,
) -> CommandResult<()> {
    Ok(state.calibration().watch(&item, channel)?)
}

/// Stops the live snapshots; succeeds when nobody watches.
#[tauri::command]
pub async fn unwatch_calibration(state: State<'_, AppState>) -> CommandResult<()> {
    state.calibration().unwatch();

    Ok(())
}

/// Sends the values of the avatar preview to `channel`, at most 30 times a second,
/// and returns their names. A second call replaces the first subscriber.
#[tauri::command]
pub async fn subscribe_preview(
    state: State<'_, AppState>,
    channel: Channel<PreviewFrame>,
) -> CommandResult<Vec<String>> {
    Ok(state.calibration().subscribe_preview(channel))
}

/// Stops the preview frames; succeeds when nobody receives them.
#[tauri::command]
pub async fn unsubscribe_preview(state: State<'_, AppState>) -> CommandResult<()> {
    state.calibration().unsubscribe_preview();

    Ok(())
}

/// Starts a calibration job on `item`; only one job runs at a time.
#[tauri::command]
pub async fn start_calibration_job(
    state: State<'_, AppState>,
    item: String,
    kind: JobKind,
) -> CommandResult<()> {
    Ok(state.calibration().start_job(&item, kind)?)
}

/// Abandons the running job without changing the calibration, and takes down
/// its show in the headset.
#[tauri::command]
pub async fn cancel_calibration_job(
    state: State<'_, AppState>,
    vr: State<'_, VrService>,
) -> CommandResult<()> {
    state.calibration().cancel_job();
    vr.stop_show().await;

    Ok(())
}

/// Begins the step the running job waits with: the user has read what it asks for.
/// Nothing happens when no job waits, such as when the headset's trigger came first.
#[tauri::command]
pub async fn confirm_calibration_step(state: State<'_, AppState>) -> CommandResult<()> {
    state.calibration().confirm_step();

    Ok(())
}

/// Starts a calibration guided in the headset; SteamVR must be connected. `text` is what
/// `auto` and `eyelid` say before each of their steps.
#[tauri::command]
pub async fn start_vr_calibration(
    state: State<'_, AppState>,
    vr: State<'_, VrService>,
    kind: VrCalibration,
    text: Option<GuideText>,
) -> CommandResult<()> {
    let model = state.tracking().eye_model();

    Ok(vr_calibration::start(state.calibration(), &vr, kind, model, text).await?)
}

/// Shows the last VR check's result in the headset for a few seconds, with a text for
/// each eye (left, right).
#[tauri::command]
pub async fn show_vr_check(
    state: State<'_, AppState>,
    vr: State<'_, VrService>,
    texts: [Option<Text>; 2],
) -> CommandResult<()> {
    Ok(vr_calibration::show_check(state.calibration(), &vr, texts).await?)
}

/// Turns the VR preview on or off: the dot grid with each eye's live gaze.
#[tauri::command]
pub async fn set_vr_preview(
    state: State<'_, AppState>,
    vr: State<'_, VrService>,
    on: bool,
) -> CommandResult<VrStatus> {
    let source = on.then(|| {
        let calibration = state.calibration().clone();

        Arc::new(move || calibration.gaze()) as GazeSource
    });

    Ok(vr.preview(source).await)
}

/// Restores `item` to its calibration before the last job.
#[tauri::command]
pub async fn undo_calibration_job(
    state: State<'_, AppState>,
    item: String,
) -> CommandResult<Calibration> {
    Ok(state.calibration().undo_job(&item)?)
}

/// Sets how fast the simulated tracker produces samples (5 to 120 Hz).
#[tauri::command]
pub async fn set_sim_tracker_rate(state: State<'_, AppState>, hz: f32) -> CommandResult<()> {
    Ok(state.calibration().set_sim_rate(hz)?)
}

/// Chooses where the calibration engine's samples come from.
#[tauri::command]
pub async fn set_input_source(
    state: State<'_, AppState>,
    source: InputSource,
) -> CommandResult<()> {
    state.calibration().set_input_source(source);

    Ok(())
}

/// Engine timing figures for the Developer view.
#[tauri::command]
pub async fn get_calibration_stats(state: State<'_, AppState>) -> CommandResult<CalibrationStats> {
    Ok(state.calibration().stats())
}

/// Runs tracking work on a blocking thread, since the store reads files and locks.
/// Its message is the command's error.
async fn tracking_task<T, F>(app: AppHandle, work: F) -> CommandResult<T>
where
    T: Send + 'static,
    F: FnOnce(&TrackingService, &CalibrationService) -> Result<T, String> + Send + 'static,
{
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();

        work(state.tracking(), state.calibration())
    })
    .await
    .map_err(|error| CommandError(error.to_string()))?
    .map_err(CommandError)
}

/// The tracking models, their slots, and the output settings.
#[tauri::command]
pub async fn get_tracking_state(app: AppHandle) -> CommandResult<TrackingStateView> {
    tracking_task(app, |tracking, _| Ok(tracking.state())).await
}

/// Sends each camera's landmarks to `channel` as they change. A second call replaces
/// the first subscriber.
#[tauri::command]
pub async fn subscribe_landmarks(
    state: State<'_, AppState>,
    channel: Channel<Vec<LandmarksView>>,
) -> CommandResult<()> {
    state.tracking().subscribe_landmarks(channel);

    Ok(())
}

/// Stops sending landmarks. Succeeds when nobody is subscribed.
#[tauri::command]
pub async fn unsubscribe_landmarks(state: State<'_, AppState>) -> CommandResult<()> {
    state.tracking().unsubscribe_landmarks();

    Ok(())
}

/// The last recording and replay, and where recordings go.
#[tauri::command]
pub async fn get_recording_state(state: State<'_, AppState>) -> CommandResult<RecordingStateView> {
    Ok(state.tracking().recording_state())
}

/// Starts recording raw frames of `cameras` (streams 0 to 2) to a new file named after
/// `name`, for at most `max_seconds`. `sensor` is kept in the file as it is.
#[tauri::command]
pub async fn start_recording(
    app: AppHandle,
    name: String,
    cameras: Vec<u8>,
    max_seconds: u32,
    sensor: serde_json::Value,
) -> CommandResult<RecordingStateView> {
    tracking_task(app, move |tracking, _| {
        tracking.start_recording(&name, cameras, max_seconds, sensor)
    })
    .await
}

/// Ends the recording, once its file is written out.
#[tauri::command]
pub async fn stop_recording(app: AppHandle) -> CommandResult<RecordingStateView> {
    tracking_task(app, |tracking, _| Ok(tracking.stop_recording())).await
}

/// Lets the user pick a recording and plays it to the models in place of the live
/// frames. `None` when the dialog was closed.
#[tauri::command]
pub async fn start_replay(
    app: AppHandle,
    looping: bool,
) -> CommandResult<Option<RecordingStateView>> {
    let (picked, chosen) = oneshot::channel();
    let mut dialog = app
        .dialog()
        .file()
        .add_filter("LunaTrack recording", &[tracking::recording::EXTENSION]);

    let folder = app.state::<AppState>().tracking().recordings_dir();
    if folder.is_dir() {
        dialog = dialog.set_directory(folder);
    }
    if let Some(window) = app.get_webview_window("main") {
        dialog = dialog.set_parent(&window);
    }

    dialog.pick_file(move |path| {
        let _ = picked.send(path);
    });

    let Some(path) = chosen.await.ok().flatten() else {
        return Ok(None);
    };
    let path = path
        .into_path()
        .map_err(|error| CommandError(error.to_string()))?;

    let preview = app.state::<AppState>().frames.replay_preview();
    let state = tracking_task(app, move |tracking, _| {
        tracking.start_replay(&path, looping, preview)
    })
    .await?;

    Ok(Some(state))
}

/// Ends the replay; live frames reach the models and the page again.
#[tauri::command]
pub async fn stop_replay(app: AppHandle) -> CommandResult<RecordingStateView> {
    tracking_task(app, |tracking, _| Ok(tracking.stop_replay())).await
}

/// Timings of both tracking slots.
#[tauri::command]
pub async fn get_tracking_stats(state: State<'_, AppState>) -> CommandResult<TrackingStatsView> {
    Ok(state.tracking().stats())
}

/// Lets the user pick an ONNX file and imports it as `kind`. `None` when the dialog
/// was closed.
#[tauri::command]
pub async fn import_model(
    app: AppHandle,
    kind: ModelKind,
) -> CommandResult<Option<TrackingStateView>> {
    let (picked, chosen) = oneshot::channel();
    let mut dialog = app.dialog().file().add_filter("ONNX model", &["onnx"]);

    // Modal, so that the import can't be started again behind the dialog.
    if let Some(window) = app.get_webview_window("main") {
        dialog = dialog.set_parent(&window);
    }

    dialog.pick_file(move |path| {
        let _ = picked.send(path);
    });

    let Some(path) = chosen.await.ok().flatten() else {
        return Ok(None);
    };
    let path = path
        .into_path()
        .map_err(|error| CommandError(error.to_string()))?;

    let state = tracking_task(app, move |tracking, calibration| {
        tracking.import(&path, kind, calibration)
    })
    .await?;

    Ok(Some(state))
}

/// Downloads the newest LunaTrack-LEAP release and makes it the eye model.
#[tauri::command]
pub async fn download_leap_model(app: AppHandle) -> CommandResult<TrackingStateView> {
    tracking_task(app, |tracking, calibration| {
        tracking.download_leap(&LeapReleases::default(), calibration)
    })
    .await
}

/// Forgets a stored model and clears the slot that ran it.
#[tauri::command]
pub async fn remove_model(app: AppHandle, id: String) -> CommandResult<TrackingStateView> {
    tracking_task(app, move |tracking, _| tracking.remove(&id)).await
}

/// Chooses the model of a slot, or empties it with `null`.
#[tauri::command]
pub async fn select_model(
    app: AppHandle,
    slot: TrackingSlot,
    id: Option<String>,
) -> CommandResult<TrackingStateView> {
    tracking_task(app, move |tracking, calibration| {
        tracking.select(slot, id.as_deref(), calibration)
    })
    .await
}

/// Chooses the second face model that reads one-sided cheek puffs, or none with `null`.
#[tauri::command]
pub async fn select_cheek_model(
    app: AppHandle,
    id: Option<String>,
) -> CommandResult<TrackingStateView> {
    tracking_task(app, move |tracking, _| tracking.select_cheek(id.as_deref())).await
}

/// Sets where a slot's model runs and how many CPU threads it uses.
#[tauri::command]
pub async fn set_slot_options(
    app: AppHandle,
    slot: TrackingSlot,
    processor: Processor,
    cpu_threads: u32,
) -> CommandResult<TrackingStateView> {
    tracking_task(app, move |tracking, _| {
        tracking.set_options(slot, processor, cpu_threads)
    })
    .await
}

/// Pauses the tracking models, or runs them again. Everything else goes on.
#[tauri::command]
pub async fn set_tracking_paused(app: AppHandle, paused: bool) -> CommandResult<TrackingStateView> {
    tracking_task(app, move |tracking, _| Ok(tracking.set_paused(paused))).await
}

/// Sets where calibrated values are sent over OSC, and whether they are.
#[tauri::command]
pub async fn set_output_settings(
    app: AppHandle,
    output: OutputSettings,
) -> CommandResult<TrackingStateView> {
    tracking_task(app, move |tracking, _| tracking.set_output(output)).await
}

/// Runs work on the folder of VRCFaceTracking's modules on a blocking thread, since it
/// reads and writes files there.
async fn modules_task<F>(app: AppHandle, work: F) -> CommandResult<VrcftModule>
where
    F: FnOnce(&Path) -> Result<VrcftModule, String> + Send + 'static,
{
    let data_dir = app.path().data_dir().map_err(|error| error.to_string())?;

    tauri::async_runtime::spawn_blocking(move || work(&vrcft::modules_dir(&data_dir)))
        .await
        .map_err(|error| CommandError(error.to_string()))?
        .map_err(CommandError)
}

/// Whether VRCFaceTracking's Babble module takes eye data.
#[tauri::command]
pub async fn get_vrcft_module(app: AppHandle) -> CommandResult<VrcftModule> {
    modules_task(app, |modules| Ok(vrcft::read_module(modules))).await
}

/// Turns eye data on in the settings of the Babble module. VRCFaceTracking notices when
/// it starts the next time.
#[tauri::command]
pub async fn enable_vrcft_eyes(app: AppHandle) -> CommandResult<VrcftModule> {
    modules_task(app, vrcft::enable_eyes).await
}

/// Whether SteamVR is there and connected.
#[tauri::command]
pub async fn get_vr_status(vr: State<'_, VrService>) -> CommandResult<VrStatus> {
    Ok(vr.status())
}

/// Connects to SteamVR as an overlay app, starting it if needed. A failure is in
/// the status's `error`.
#[tauri::command]
pub async fn connect_vr(vr: State<'_, VrService>) -> CommandResult<VrStatus> {
    Ok(vr.connect().await)
}

/// Lets go of SteamVR and removes the overlays.
#[tauri::command]
pub async fn disconnect_vr(vr: State<'_, VrService>) -> CommandResult<VrStatus> {
    Ok(vr.disconnect().await)
}

/// Switches the developer test overlay.
#[tauri::command]
pub async fn set_vr_test(vr: State<'_, VrService>, test: VrTest) -> CommandResult<VrStatus> {
    Ok(vr.test(test).await)
}
