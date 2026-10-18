//! Embedded simulator commands (feature `embedded-sim`, development only).
//!
//! They host a simulated C5 inside the app so `pnpm tauri:dev:sim` works with
//! no external process. The simulator binds loopback and sends its
//! `DISCOVERY` straight to the client's discovery socket, so no broadcast is
//! needed.

use std::net::{IpAddr, Ipv4Addr, SocketAddr};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager, State};

use crate::commands::{CommandError, CommandResult};
use crate::state::{AppState, lock};

/// File name of the simulator's session store inside the app config directory.
const SESSION_STORE_FILE: &str = "sim-sessions.json";

/// What the UI needs to pair with the simulator.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SimStarted {
    /// The simulated device's key (generated when none was given).
    pub key: String,

    /// The simulator's control socket.
    pub control_addr: String,
}

/// Fault settings as the UI sends them; missing fields stay at zero.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct FaultsArg {
    /// Probability that a data record is not sent.
    pub drop_rate: f64,

    /// Probability that a data record is sent twice.
    pub duplicate_rate: f64,

    /// Probability that a data record swaps with the next one.
    pub reorder_rate: f64,

    /// Probability of a bit flip that the CRC catches.
    pub crc_corrupt_rate: f64,

    /// Probability of a bit flip with a repaired CRC.
    pub bit_flip_rate: f64,

    /// Probability that a control response is not sent.
    pub drop_control_reply_rate: f64,

    /// Ignore all control packets (the device appears to go offline).
    pub silent: bool,
}

impl From<FaultsArg> for sim::FaultConfig {
    fn from(faults: FaultsArg) -> Self {
        Self {
            drop_rate: faults.drop_rate,
            duplicate_rate: faults.duplicate_rate,
            reorder_rate: faults.reorder_rate,
            crc_corrupt_rate: faults.crc_corrupt_rate,
            bit_flip_rate: faults.bit_flip_rate,
            drop_control_reply_rate: faults.drop_control_reply_rate,
            silent: faults.silent,
        }
    }
}

/// The address a local sender should use to reach a socket bound to `addr`:
/// an unspecified bind address is not routable on every platform.
pub fn loopback_target(addr: SocketAddr) -> SocketAddr {
    if addr.ip().is_unspecified() {
        SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), addr.port())
    } else {
        addr
    }
}

/// Starts (or restarts) the simulator and returns its key and control address.
#[tauri::command]
pub async fn start_embedded_sim(
    app: AppHandle,
    state: State<'_, AppState>,
    key: Option<String>,
) -> CommandResult<SimStarted> {
    let client = state.client()?;

    // The session store lives next to the client's own state.
    let dir = app
        .path()
        .app_config_dir()
        .map_err(|error| CommandError(format!("no config directory: {error}")))?;
    std::fs::create_dir_all(&dir)
        .map_err(|error| CommandError(format!("cannot create {}: {error}", dir.display())))?;

    // Release the old instance first so a restart can reuse its resources.
    drop(lock(&state.sim).take());

    let key = key
        .filter(|key| !key.is_empty())
        .unwrap_or_else(sim::generate_key);
    let config = sim::SimConfig {
        key: key.clone(),
        control_bind: (Ipv4Addr::LOCALHOST, 0).into(),
        discovery_target: loopback_target(client.discovery_addr()),
        session_store: Some(dir.join(SESSION_STORE_FILE)),
        log: Some(sim::LogSink(std::sync::Arc::new(|line| {
            tracing::info!(target: "sim", "{line}");
        }))),
        ..sim::SimConfig::default()
    };

    let handle = sim::Simulator::spawn(config).map_err(|error| CommandError(error.to_string()))?;
    let control_addr = handle.control_addr().to_string();
    *lock(&state.sim) = Some(handle);

    Ok(SimStarted { key, control_addr })
}

/// Stops the simulator, if it runs.
#[tauri::command]
pub async fn stop_embedded_sim(state: State<'_, AppState>) -> CommandResult<()> {
    drop(lock(&state.sim).take());

    Ok(())
}

/// Replaces the simulator's fault settings.
#[tauri::command]
pub async fn set_sim_faults(state: State<'_, AppState>, faults: FaultsArg) -> CommandResult<()> {
    match lock(&state.sim).as_ref() {
        Some(handle) => {
            handle.set_faults(faults.into());

            Ok(())
        }
        None => Err(CommandError(
            "the embedded simulator is not running".to_owned(),
        )),
    }
}
