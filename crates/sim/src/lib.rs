//! A fake ESP32-C5 for testing the PC application before hardware exists.
//!
//! The simulator is the server (C5) side of `spec/v2/CONTROL_UDP.md` plus a
//! camera data source in the `spec/v2/DATA_RECORD.md` format:
//!
//! - it broadcasts `DISCOVERY` while idle and answers `PROBE`;
//! - it pairs by device key, persists sessions, authenticates every control
//!   packet and enforces the replay window;
//! - on `START_CAPTURE` it streams three synthetic cameras (see
//!   [`synthetic_frame`]) through [`codec::StreamEncoder`], with optional
//!   fault injection ([`FaultConfig`]) and optional record encryption
//!   (`DATA_ENCRYPTION`);
//! - a camera can be made dead and brought back ([`CameraBehavior`],
//!   [`SimHandle::set_camera`]): it sends nothing, and `STATUS`,
//!   `CAMERA_RECONNECT` and `CAMERA_FAULT` report it the way the AG32 does;
//! - it keeps the parameters of both configure domains, answers `STATUS`,
//!   `DEVICE_INFO`, `DEVICE_ACTION` and the firmware update (TCP upload,
//!   self-test after `REBOOT`), and sends `LOG` and `EVENT` messages.
//!
//! It uses plain `std::net::UdpSocket` and two threads (control and data), so
//! it needs no async runtime. Secrets (nonces, session ids, connection ids)
//! come from the OS-seeded CSPRNG; only the fault injection is seeded and
//! reproducible.
//!
//! ```no_run
//! use sim::{SimConfig, Simulator};
//!
//! let handle = Simulator::spawn(SimConfig::default())?;
//! println!("control socket on {}", handle.control_addr());
//! handle.shutdown();
//! # Ok::<(), sim::SimError>(())
//! ```

mod config;
mod control;
mod data;
mod params;
mod shared;
mod store;
mod synth;
pub mod timing;
mod update;

use std::net::{SocketAddr, UdpSocket};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::thread::{self, JoinHandle};

pub use config::{
    CameraBehavior, DEFAULT_CONTROL_PORT, DEFAULT_DEVICE_ID, DEFAULT_DISCOVERY_PORT,
    DEFAULT_FIRMWARE, DEFAULT_TEST_KEY, FaultConfig, LogSink, SimConfig, SimError, UpdateOutcome,
    generate_key, parse_device_id,
};
pub use shared::SimStats;
pub use store::{SESSION_CAPACITY, SessionStore};
pub use synth::synthetic_frame;

use control::Server;
use shared::{Shared, lock};

/// Entry point: starts a simulator.
pub struct Simulator;

impl Simulator {
    /// Validates `config`, binds the control socket, opens the session store
    /// and starts the control and data threads.
    pub fn spawn(config: SimConfig) -> Result<SimHandle, SimError> {
        config.validate()?;

        let store = SessionStore::open(config.session_store.clone())?;

        let socket = UdpSocket::bind(config.control_bind).map_err(SimError::Socket)?;
        socket.set_broadcast(true).map_err(SimError::Socket)?;
        // The control loop polls instead of using a read timeout: on Windows a
        // datagram that arrives as SO_RCVTIMEO expires can be lost.
        socket.set_nonblocking(true).map_err(SimError::Socket)?;
        let control_addr = socket.local_addr().map_err(SimError::Socket)?;

        let shared = Arc::new(Shared::new(
            config.faults,
            config.cameras,
            config.log.clone(),
        ));

        let server = Server::new(&config, socket, Arc::clone(&shared), store);
        let control = thread::Builder::new()
            .name("sim-control".into())
            .spawn(move || server.run())
            .map_err(SimError::Thread)?;

        let data_shared = Arc::clone(&shared);
        let (fps, seed) = (config.fps, config.seed);
        let data = thread::Builder::new()
            .name("sim-data".into())
            .spawn(move || data::run(data_shared, fps, seed))
            .map_err(|e| {
                // The control thread is already running; stop it before failing.
                shared.shutdown.store(true, Ordering::Relaxed);
                SimError::Thread(e)
            })?;

        Ok(SimHandle {
            shared,
            control_addr,
            threads: vec![control, data],
        })
    }
}

/// Handle to a running simulator. Dropping it stops the simulator.
pub struct SimHandle {
    shared: Arc<Shared>,
    control_addr: SocketAddr,
    threads: Vec<JoinHandle<()>>,
}

impl SimHandle {
    /// The bound control address (port 0 resolved). For a wildcard bind the IP
    /// is the unspecified address; connect through loopback or a real address.
    pub fn control_addr(&self) -> SocketAddr {
        self.control_addr
    }

    /// Replaces the fault settings; takes effect for the next packet or record.
    /// Rates are clamped to `0.0..=1.0`.
    pub fn set_faults(&self, faults: FaultConfig) {
        *lock(&self.shared.faults) = faults.sanitized();
    }

    /// Changes how a camera (0 to 2) behaves, like pulling its cable
    /// ([`CameraBehavior::NoFrames`]) or plugging it back in
    /// ([`CameraBehavior::Working`]). An index outside 0-2 is ignored.
    pub fn set_camera(&self, camera: usize, behavior: CameraBehavior) {
        if let Some(entry) = lock(&self.shared.cameras).get_mut(camera) {
            *entry = behavior;
        }
    }

    /// Sends `event` to the connected PC, for notices the simulator has no
    /// other reason to send, such as a change from another connection.
    pub fn send_event(&self, event: protocol::Event) {
        lock(&self.shared.events).push(event);
    }

    /// Pushes `chunk` to the connected PC with `LOG_DATA`, as the C5 does with
    /// its stored logs. The simulator keeps none, so `LOG_READ` and
    /// `LOG_DELIVERED` still answer as if there were nothing.
    pub fn push_log_chunk(&self, chunk: protocol::LogChunk) {
        lock(&self.shared.log_chunks).push(chunk);
    }

    /// Snapshot of the counters and live state.
    pub fn stats(&self) -> SimStats {
        lock(&self.shared.stats).clone()
    }

    /// Stops and joins the threads.
    pub fn shutdown(self) {
        drop(self);
    }
}

impl Drop for SimHandle {
    fn drop(&mut self) {
        self.shared.shutdown.store(true, Ordering::Relaxed);

        for thread in self.threads.drain(..) {
            // A panicked worker has nothing left to clean up.
            let _ = thread.join();
        }
    }
}
