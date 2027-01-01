//! Tauri backend of the LunaTrack PC app.
//!
//! The app wraps the `client` crate. At startup it opens the client with its
//! state under the app config directory, forwards every `ClientEvent` to the
//! frontend as the `client-event` event (serde form: `{ type, data }`), and
//! exposes the client's operations as commands. Decoded frames travel as raw
//! binary over a channel, see [`frames`].

pub mod calibration;
pub mod commands;
pub mod config;
pub mod frames;
pub mod leap_release;
pub mod profile;
#[cfg(feature = "runtime-selftest")]
mod runtime_selftest;
pub mod settings;
#[cfg(feature = "embedded-sim")]
pub mod sim;
pub mod state;
pub mod steamvr;
pub mod tracking;
pub mod update;
pub mod vr_calibration;
mod vr_log;
pub mod vr_text;
pub mod vrcft;

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use client::{Client, ClientConfig, ClientEvent};
use tauri::{AppHandle, Emitter, Manager, RunEvent, Runtime, WebviewWindow};
use tokio::sync::broadcast::error::RecvError;
use tracing_subscriber::EnvFilter;

use frames::FrameHub;
use state::AppState;

/// Name of the event that carries every `ClientEvent` to the frontend.
pub const CLIENT_EVENT: &str = "client-event";

/// Name of the event that carries the capture profile's state to the frontend.
pub const PROFILE_EVENT: &str = "capture-profile";

/// Filter used when `RUST_LOG` is not set: `info` everywhere, plus `debug` for
/// the `client` crate (every control packet) in debug builds.
fn default_filter() -> &'static str {
    if cfg!(debug_assertions) {
        "info,client=debug"
    } else {
        "info"
    }
}

/// Logs to stderr with uptime timestamps and targets. `RUST_LOG` overrides
/// the default filter, for example `RUST_LOG=client=trace`.
fn init_logging() {
    // An unset or malformed `RUST_LOG` falls back to the default.
    let filter =
        EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new(default_filter()));

    // A second initialisation (tests, embedding) is harmless.
    let _ = tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_timer(tracing_subscriber::fmt::time::uptime())
        .with_target(true)
        .with_writer(std::io::stderr)
        .try_init();
}

/// Starts the client with its state in the app config directory, which is
/// returned too.
async fn start_client(app: &AppHandle) -> Result<(Client, PathBuf), String> {
    let state_dir = app
        .path()
        .app_config_dir()
        .map_err(|error| format!("no config directory: {error}"))?;
    std::fs::create_dir_all(&state_dir)
        .map_err(|error| format!("cannot create {}: {error}", state_dir.display()))?;

    let config = ClientConfig {
        state_dir: state_dir.clone(),
        ..ClientConfig::default()
    };

    let client = Client::start(config)
        .await
        .map_err(|error| format!("cannot start the network client: {error}"))?;

    Ok((client, state_dir))
}

/// Forwards client events to the frontend until the client goes away.
///
/// Public and generic over the runtime so tests can run it on a mock app.
pub fn forward_events<R: Runtime>(app: AppHandle<R>, client: &Client) {
    let mut events = client.subscribe();

    tauri::async_runtime::spawn(async move {
        loop {
            match events.recv().await {
                Ok(event) => emit_event(&app, &event),

                // The UI fell behind; newer events carry the current state.
                Err(RecvError::Lagged(skipped)) => {
                    tracing::warn!("dropped {skipped} client events");
                }
                Err(RecvError::Closed) => break,
            }
        }
    });
}

/// Emits one event; a failure only means the window is gone.
fn emit_event<R: Runtime>(app: &AppHandle<R>, event: &ClientEvent) {
    if let Err(error) = app.emit(CLIENT_EVENT, event) {
        tracing::debug!("cannot emit {CLIENT_EVENT}: {error}");
    }
}

/// Builds the application state, starting the client and its forwarders.
///
/// A client that cannot start (typically the discovery port is taken by another
/// instance) must not crash the app: the error is logged and every command
/// reports it, and `get_build_info` exposes it as `startupError`.
fn build_state(app: &AppHandle) -> AppState {
    // Starting only binds sockets and spawns tasks, so waiting here is brief
    // and guarantees the state exists before the first command.
    let (client, state_dir) = match tauri::async_runtime::block_on(start_client(app)) {
        Ok(started) => started,
        Err(message) => {
            tracing::error!("{message}");
            return AppState::failed(message);
        }
    };

    forward_events(app.clone(), &client);

    // The receiver is taken once; the hub keeps it so frontends can re-subscribe.
    match client.take_frame_receiver() {
        Some(receiver) => AppState::new(client, FrameHub::start(receiver), state_dir),
        None => AppState::new(client, FrameHub::idle(), state_dir),
    }
}

/// Tells the UI about the capture profile, and pushes it on every connection.
/// Once a device runs its profile, the crops kept for it come into effect; a
/// device that has none takes the current ones.
fn watch_profiles(app: &AppHandle, state: &AppState) {
    let emitter = app.clone();
    state
        .profiles
        .set_notify(Arc::new(move |view: &profile::ProfileView| {
            if let Err(error) = emitter.emit(PROFILE_EVENT, view) {
                tracing::debug!("cannot emit {PROFILE_EVENT}: {error}");
            }
        }));

    let handle = app.clone();
    state.profiles.set_on_pushed(Arc::new(move |device: &str| {
        // A connection could in theory beat the end of setup; the next one applies them.
        let Some(state) = handle.try_state::<AppState>() else {
            return;
        };
        let settings = state.ui_settings();

        match state.profiles.crops(device) {
            Some(crops) if crops != settings.camera_crops => {
                // Only the crops: the user may be changing another setting now.
                let changed = state.change_ui_settings(|current| settings::UiSettings {
                    camera_crops: crops,
                    ..current
                });

                if let Err(error) = changed {
                    tracing::warn!(%error, "cannot apply the device's crops");
                }
            }
            Some(_) => {}
            None => state.profiles.keep_crops(device, settings.camera_crops),
        }
    }));

    if let Ok(client) = state.client() {
        profile::watch(client, Arc::clone(&state.profiles));
    }
}

/// How long the frontend gets to show the window before the backend does.
const SHOW_WINDOW_FALLBACK: Duration = Duration::from_secs(3);

/// Shows the window if the frontend has not after [`SHOW_WINDOW_FALLBACK`].
///
/// The window starts hidden so the user never sees an unpainted frame, and the
/// frontend shows it once it has mounted. If the frontend fails to load, this
/// keeps the app from running invisibly with no way to close it.
fn show_window_fallback<R: Runtime>(window: WebviewWindow<R>) {
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(SHOW_WINDOW_FALLBACK).await;

        if matches!(window.is_visible(), Ok(false))
            && let Err(error) = window.show()
        {
            tracing::warn!("cannot show the main window: {error}");
        }
    });
}

/// Best-effort shutdown of the client and the simulator when the app exits.
fn shutdown(app: &AppHandle) {
    let state = app.state::<AppState>();

    #[cfg(feature = "embedded-sim")]
    drop(state::lock(&state.sim).take());

    state.tracking().shutdown();
    app.state::<steamvr::VrService>().shutdown();

    // Shutdown needs ownership; if a command still holds the client, dropping
    // our reference lets the client's `Drop` stop its tasks instead.
    if let Some(client) = state.take_client()
        && let Ok(client) = Arc::try_unwrap(client)
    {
        tauri::async_runtime::block_on(client.shutdown());
    }
}

/// Runs the application.
#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    #[cfg(feature = "runtime-selftest")]
    if runtime_selftest::run_if_requested() {
        return;
    }

    init_logging();

    let builder = tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        // Only the frontend's own handler opens links, so the plugin adds no script for it.
        .plugin(
            tauri_plugin_opener::Builder::new()
                .open_js_links_on_click(false)
                .build(),
        )
        .setup(|app| {
            let state = build_state(app.handle());

            match app.path().app_local_data_dir() {
                // Models live outside the roaming config folder, which holds only settings.
                Ok(dir) => state
                    .tracking()
                    .start(dir.join("models"), state.calibration()),
                Err(error) => {
                    tracing::error!(
                        "cannot find the app data folder, so tracking stays off: {error}"
                    );
                }
            }

            // Ticks reach the OSC sender from the first tick on, so it goes in before the engine starts.
            state
                .calibration()
                .set_output_sink(state.tracking().output_sink());

            // The engine runs for the whole process, also when the client failed.
            let source = state.tracking().source(state.calibration().epoch());
            state.calibration().spawn(Box::new(source));
            watch_profiles(app.handle(), &state);
            app.manage(state);

            let vr_log = app.path().app_config_dir().ok();
            app.manage(steamvr::VrService::new(
                vr_log.map(|dir| dir.join(vr_log::FILE_NAME)),
            ));

            if let Some(window) = app.get_webview_window("main") {
                show_window_fallback(window);
            }

            Ok(())
        });

    #[cfg(not(feature = "embedded-sim"))]
    let builder = builder.invoke_handler(tauri::generate_handler![
        commands::get_build_info,
        commands::list_devices,
        commands::get_session,
        commands::get_stats,
        commands::probe,
        commands::pair,
        commands::connect,
        commands::disconnect,
        commands::forget,
        commands::set_auto_connect,
        commands::start_capture,
        commands::stop_capture,
        commands::restart_capture,
        commands::get_status,
        commands::config_param_specs,
        commands::get_config,
        commands::read_config,
        commands::set_config,
        commands::save_config,
        commands::set_capture_restarting,
        commands::get_capture_profile,
        commands::save_capture_profile,
        commands::set_capture_auto_save,
        commands::sync_capture_profile,
        commands::enter_setup,
        commands::connect_without_encryption,
        commands::set_encryption_policy,
        commands::list_sessions,
        commands::revoke_session,
        commands::get_device_info,
        commands::choose_firmware,
        commands::start_update,
        commands::cancel_update,
        commands::get_network_info,
        commands::get_ui_settings,
        commands::set_ui_settings,
        commands::subscribe_frames,
        commands::unsubscribe_frames,
        commands::subscribe_landmarks,
        commands::unsubscribe_landmarks,
        commands::get_recording_state,
        commands::start_recording,
        commands::stop_recording,
        commands::start_replay,
        commands::stop_replay,
        commands::get_calibration_layout,
        commands::get_calibration,
        commands::edit_calibration,
        commands::filter_param_specs,
        commands::resolve_filter_params,
        commands::sample_curve,
        commands::curve_presets,
        commands::watch_calibration,
        commands::unwatch_calibration,
        commands::subscribe_preview,
        commands::unsubscribe_preview,
        commands::start_calibration_job,
        commands::confirm_calibration_step,
        commands::start_vr_calibration,
        commands::show_vr_check,
        commands::set_vr_preview,
        commands::cancel_calibration_job,
        commands::undo_calibration_job,
        commands::set_sim_tracker_rate,
        commands::set_input_source,
        commands::get_calibration_stats,
        commands::get_tracking_state,
        commands::get_tracking_stats,
        commands::import_model,
        commands::download_leap_model,
        commands::remove_model,
        commands::select_model,
        commands::select_cheek_model,
        commands::set_slot_options,
        commands::set_tracking_paused,
        commands::set_output_settings,
        commands::get_vrcft_module,
        commands::enable_vrcft_eyes,
        commands::get_vr_status,
        commands::connect_vr,
        commands::disconnect_vr,
        commands::set_vr_test,
    ]);

    #[cfg(feature = "embedded-sim")]
    let builder = builder.invoke_handler(tauri::generate_handler![
        commands::get_build_info,
        commands::list_devices,
        commands::get_session,
        commands::get_stats,
        commands::probe,
        commands::pair,
        commands::connect,
        commands::disconnect,
        commands::forget,
        commands::set_auto_connect,
        commands::start_capture,
        commands::stop_capture,
        commands::restart_capture,
        commands::get_status,
        commands::config_param_specs,
        commands::get_config,
        commands::read_config,
        commands::set_config,
        commands::save_config,
        commands::set_capture_restarting,
        commands::get_capture_profile,
        commands::save_capture_profile,
        commands::set_capture_auto_save,
        commands::sync_capture_profile,
        commands::enter_setup,
        commands::connect_without_encryption,
        commands::set_encryption_policy,
        commands::list_sessions,
        commands::revoke_session,
        commands::get_device_info,
        commands::choose_firmware,
        commands::start_update,
        commands::cancel_update,
        commands::get_network_info,
        commands::get_ui_settings,
        commands::set_ui_settings,
        commands::subscribe_frames,
        commands::unsubscribe_frames,
        commands::subscribe_landmarks,
        commands::unsubscribe_landmarks,
        commands::get_recording_state,
        commands::start_recording,
        commands::stop_recording,
        commands::start_replay,
        commands::stop_replay,
        commands::get_calibration_layout,
        commands::get_calibration,
        commands::edit_calibration,
        commands::filter_param_specs,
        commands::resolve_filter_params,
        commands::sample_curve,
        commands::curve_presets,
        commands::watch_calibration,
        commands::unwatch_calibration,
        commands::subscribe_preview,
        commands::unsubscribe_preview,
        commands::start_calibration_job,
        commands::confirm_calibration_step,
        commands::start_vr_calibration,
        commands::show_vr_check,
        commands::set_vr_preview,
        commands::cancel_calibration_job,
        commands::undo_calibration_job,
        commands::set_sim_tracker_rate,
        commands::set_input_source,
        commands::get_calibration_stats,
        commands::get_tracking_state,
        commands::get_tracking_stats,
        commands::import_model,
        commands::download_leap_model,
        commands::remove_model,
        commands::select_model,
        commands::select_cheek_model,
        commands::set_slot_options,
        commands::set_tracking_paused,
        commands::set_output_settings,
        commands::get_vrcft_module,
        commands::enable_vrcft_eyes,
        commands::get_vr_status,
        commands::connect_vr,
        commands::disconnect_vr,
        commands::set_vr_test,
        sim::start_embedded_sim,
        sim::stop_embedded_sim,
        sim::set_sim_faults,
    ]);

    builder
        .build(tauri::generate_context!())
        .expect("error while running tauri application")
        .run(|app, event| {
            if let RunEvent::Exit = event {
                shutdown(app);
            }
        });
}
