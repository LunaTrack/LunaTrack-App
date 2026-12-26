//! C5 discovery: listens for `DISCOVERY`, sends `PROBE`, and hands out nonces.
//!
//! Two sockets are read. The discovery socket is bound to the shared discovery
//! port and receives the broadcasts. `PROBE`s go out from a second socket on an
//! ephemeral port, and the C5's unicast answer (sent to the probe's source)
//! comes back there. Several PC instances on one machine share the discovery
//! port, and the OS delivers a unicast datagram to only one of them, so an
//! answer sent to the shared port could reach the wrong instance. Entries not
//! heard from for a while are dropped. A handshake needs a nonce from a recent
//! `DISCOVERY`; [`Discovery::fresh_offer`] returns one, probing if necessary.

use std::collections::HashMap;
use std::io::ErrorKind;
use std::net::SocketAddr;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use protocol::{Auth, C2S, DeviceId, Nonce, S2C, decode_s2c, encode_c2s};
use tokio::net::UdpSocket;
use tokio::sync::watch;
use tokio::task::JoinHandle;
use tokio::time::timeout;

use crate::error::ClientError;
use crate::packets;
use crate::util::{MAX_DATAGRAM_BYTES, Shutdown, lock};

/// How often the table is checked for expired entries.
const PRUNE_INTERVAL: Duration = Duration::from_millis(500);

/// Longest wait between two probes while waiting for a fresh `DISCOVERY`.
const REPROBE_INTERVAL: Duration = Duration::from_millis(300);

/// A C5 heard on the network.
#[derive(Clone, Debug)]
pub struct DiscoveredDevice {
    /// Stable device id.
    pub device_id: DeviceId,

    /// Name announced in the `DISCOVERY`.
    pub name: String,

    /// Source of the `DISCOVERY`, which is the C5 control endpoint.
    pub addr: SocketAddr,

    /// Whether the C5 currently serves a PC.
    pub active: bool,

    /// When the latest `DISCOVERY` arrived.
    pub last_seen: Instant,

    /// Nonce of the latest `DISCOVERY`.
    pub nonce: Nonce,

    /// Set once the nonce has been used or refused (`STALE_NONCE`); cleared by
    /// the next `DISCOVERY`.
    pub nonce_spent: bool,

    /// The latest `DISCOVERY` arrived on the discovery socket, so the device is
    /// announcing itself; an answer to our `PROBE` arrives on the probe socket.
    pub announced: bool,
}

/// What changed in a device, for the change counter.
fn visible_change(old: &DiscoveredDevice, new: &DiscoveredDevice) -> bool {
    old.name != new.name || old.addr != new.addr || old.active != new.active
}

/// Shared state of the discovery task.
struct Table {
    devices: HashMap<DeviceId, DiscoveredDevice>,
}

/// The discovery sockets and their table.
pub struct Discovery {
    probe_socket: Arc<UdpSocket>,
    local_addr: SocketAddr,
    probe_target: SocketAddr,
    table: Arc<Mutex<Table>>,
    heard: Arc<watch::Sender<u64>>,
    changes: Arc<watch::Sender<u64>>,
    probe_txid: AtomicU32,
}

impl Discovery {
    /// Binds the discovery and probe sockets and starts the receive task.
    pub(crate) fn start(
        bind: SocketAddr,
        probe_target: SocketAddr,
        expiry: Duration,
        shutdown: Shutdown,
    ) -> Result<(Self, JoinHandle<()>), ClientError> {
        let socket = bind_socket(bind).map_err(|e| ClientError::Io(format!("discovery: {e}")))?;
        let local_addr = socket
            .local_addr()
            .map_err(|e| ClientError::Io(format!("discovery: {e}")))?;
        let socket = Arc::new(socket);

        // The probe socket is private to this instance: same interface, any free port.
        let probe_bind = SocketAddr::new(bind.ip(), 0);
        let probe_socket = bind_probe_socket(probe_bind)
            .map_err(|e| ClientError::Io(format!("probe socket: {e}")))?;
        let probe_socket = Arc::new(probe_socket);

        let table = Arc::new(Mutex::new(Table {
            devices: HashMap::new(),
        }));
        let heard = Arc::new(watch::channel(0).0);
        let changes = Arc::new(watch::channel(0).0);

        let task = tokio::spawn(run(
            socket,
            Arc::clone(&probe_socket),
            Arc::clone(&table),
            Arc::clone(&heard),
            Arc::clone(&changes),
            expiry,
            shutdown,
        ));

        let discovery = Self {
            probe_socket,
            local_addr,
            probe_target,
            table,
            heard,
            changes,
            probe_txid: AtomicU32::new(1),
        };

        Ok((discovery, task))
    }

    /// The bound address (port 0 resolved).
    pub fn local_addr(&self) -> SocketAddr {
        self.local_addr
    }

    /// All devices heard recently, ordered by id.
    pub fn snapshot(&self) -> Vec<DiscoveredDevice> {
        let mut devices: Vec<_> = lock(&self.table).devices.values().cloned().collect();
        devices.sort_by_key(|d| d.device_id.0);

        devices
    }

    /// The device `id`, if heard recently.
    pub fn get(&self, id: &DeviceId) -> Option<DiscoveredDevice> {
        lock(&self.table).devices.get(id).cloned()
    }

    /// A counter that moves on every `DISCOVERY` received.
    pub fn subscribe_heard(&self) -> watch::Receiver<u64> {
        self.heard.subscribe()
    }

    /// A counter that moves when a device appears, disappears or changes its
    /// name, address or `active` flag.
    pub fn subscribe_changes(&self) -> watch::Receiver<u64> {
        self.changes.subscribe()
    }

    /// Marks the nonce of `id` as used so the next handshake asks for a new one.
    pub fn spend_nonce(&self, id: &DeviceId) {
        if let Some(device) = lock(&self.table).devices.get_mut(id) {
            device.nonce_spent = true;
        }
    }

    /// Takes a name learned over the connection: a connected C5 does not
    /// broadcast, so the table would keep showing the old one.
    pub fn rename(&self, id: &DeviceId, name: &str) {
        let mut table = lock(&self.table);
        let Some(device) = table.devices.get_mut(id) else {
            return;
        };

        if device.name != name {
            name.clone_into(&mut device.name);
            drop(table);
            self.changes.send_modify(|n| *n += 1);
        }
    }

    /// Drops the entry of `id`, so only a new `DISCOVERY` brings it back.
    ///
    /// Used when a connection is lost: the old `active` flag says nothing
    /// about who holds the device now.
    pub fn forget(&self, id: &DeviceId) {
        if lock(&self.table).devices.remove(id).is_some() {
            self.changes.send_modify(|n| *n += 1);
        }
    }

    /// Broadcasts a `PROBE` to the configured probe target; every C5 answers.
    pub async fn probe(&self) -> Result<(), ClientError> {
        self.probe_at(self.probe_target, DeviceId::default()).await
    }

    /// Sends a `PROBE` for `filter` (all zero matches any) to `target`.
    pub async fn probe_at(&self, target: SocketAddr, filter: DeviceId) -> Result<(), ClientError> {
        let txid = self.probe_txid.fetch_add(1, Ordering::Relaxed).max(1);
        let datagram = encode_c2s(
            &C2S::Probe {
                device_filter: filter,
            },
            1,
            txid,
            Auth::None,
        )
        .map_err(|e| ClientError::Protocol(e.to_string()))?;

        self.probe_socket
            .send_to(&datagram, target)
            .await
            .map_err(|e| ClientError::Io(format!("probe: {e}")))?;
        packets::sent(target, &datagram);

        Ok(())
    }

    /// Returns the device `id` with a nonce no older than `max_age`.
    ///
    /// If the latest `DISCOVERY` is too old, spent, or missing, `PROBE`s go to
    /// the device's known address, to every address in `hints` and to the probe
    /// target, repeatedly, until a fresh `DISCOVERY` arrives or `wait` passes.
    pub async fn fresh_offer(
        &self,
        id: DeviceId,
        max_age: Duration,
        wait: Duration,
        hints: &[SocketAddr],
    ) -> Result<DiscoveredDevice, ClientError> {
        let deadline = Instant::now() + wait;
        let mut heard = self.heard.subscribe();

        loop {
            let known = self.get(&id);
            if let Some(device) = &known
                && !device.nonce_spent
                && device.last_seen.elapsed() <= max_age
            {
                return Ok(device.clone());
            }

            // Ask again, everywhere the device might be.
            let mut targets: Vec<SocketAddr> = known.map(|d| d.addr).into_iter().collect();
            targets.extend_from_slice(hints);
            targets.push(self.probe_target);
            targets.sort();
            targets.dedup();
            for target in targets {
                // A failed probe is retried on the next round.
                let _ = self.probe_at(target, id).await;
            }

            let Some(left) = deadline.checked_duration_since(Instant::now()) else {
                return Err(ClientError::DeviceNotFound);
            };

            // A new DISCOVERY wakes the loop early.
            let _ = timeout(left.min(REPROBE_INTERVAL), heard.changed()).await;
        }
    }
}

/// Creates the discovery socket: broadcast enabled, address reuse so several
/// listeners can share the port, non-blocking for tokio.
fn bind_socket(bind: SocketAddr) -> std::io::Result<UdpSocket> {
    let domain = socket2::Domain::for_address(bind);
    let socket = socket2::Socket::new(domain, socket2::Type::DGRAM, None)?;

    socket.set_reuse_address(true)?;
    socket.set_broadcast(true)?;
    socket.bind(&bind.into())?;
    socket.set_nonblocking(true)?;

    UdpSocket::from_std(socket.into())
}

/// Creates the probe socket: broadcast enabled, no address reuse (the port is
/// this instance's own), non-blocking for tokio.
fn bind_probe_socket(bind: SocketAddr) -> std::io::Result<UdpSocket> {
    let domain = socket2::Domain::for_address(bind);
    let socket = socket2::Socket::new(domain, socket2::Type::DGRAM, None)?;

    socket.set_broadcast(true)?;
    socket.bind(&bind.into())?;
    socket.set_nonblocking(true)?;

    UdpSocket::from_std(socket.into())
}

/// Receive loop: records every valid `DISCOVERY` from either socket and
/// expires old entries.
async fn run(
    socket: Arc<UdpSocket>,
    probe_socket: Arc<UdpSocket>,
    table: Arc<Mutex<Table>>,
    heard: Arc<watch::Sender<u64>>,
    changes: Arc<watch::Sender<u64>>,
    expiry: Duration,
    mut shutdown: Shutdown,
) {
    let mut buf = vec![0u8; MAX_DATAGRAM_BYTES];
    let mut probe_buf = vec![0u8; MAX_DATAGRAM_BYTES];
    let mut prune = tokio::time::interval(PRUNE_INTERVAL);
    prune.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);

    loop {
        tokio::select! {
            () = shutdown.wait() => return,

            _ = prune.tick() => {
                // Entries are removed under the lock and logged after it.
                let expired: Vec<DiscoveredDevice> = {
                    let mut table = lock(&table);
                    let ids: Vec<DeviceId> = table
                        .devices
                        .iter()
                        .filter(|(_, d)| d.last_seen.elapsed() >= expiry)
                        .map(|(id, _)| *id)
                        .collect();

                    ids.iter().filter_map(|id| table.devices.remove(id)).collect()
                };
                for device in &expired {
                    tracing::info!(
                        device = %device.device_id.short(),
                        name = %device.name,
                        silent_ms = device.last_seen.elapsed().as_millis() as u64,
                        "device expired (no DISCOVERY)"
                    );
                }
                if !expired.is_empty() {
                    changes.send_modify(|n| *n += 1);
                }
            }

            received = socket.recv_from(&mut buf) => {
                if let Some((len, src)) = accept(received).await {
                    record(&buf[..len], src, true, &table, &heard, &changes);
                }
            }

            received = probe_socket.recv_from(&mut probe_buf) => {
                if let Some((len, src)) = accept(received).await {
                    record(&probe_buf[..len], src, false, &table, &heard, &changes);
                }
            }
        }
    }
}

/// Unwraps a receive result; errors are logged or skipped and give `None`.
async fn accept(received: std::io::Result<(usize, SocketAddr)>) -> Option<(usize, SocketAddr)> {
    match received {
        Ok(received) => Some(received),

        // Windows reports an ICMP "port unreachable" from an earlier probe as
        // a receive error; it is not a failure.
        Err(e) if e.kind() == ErrorKind::ConnectionReset => None,

        Err(e) => {
            tracing::warn!("discovery receive failed: {e}");
            tokio::time::sleep(Duration::from_millis(50)).await;
            None
        }
    }
}

/// Records one datagram if it is a valid `DISCOVERY`. `announced` tells
/// whether it came in on the discovery socket rather than the probe socket.
fn record(
    datagram: &[u8],
    src: SocketAddr,
    announced: bool,
    table: &Mutex<Table>,
    heard: &watch::Sender<u64>,
    changes: &watch::Sender<u64>,
) {
    let len = datagram.len();
    let decoded = match decode_s2c(datagram) {
        Ok(decoded) => decoded,
        Err(error) => {
            packets::dropped_with(src, len, "decode error", error);
            return;
        }
    };
    packets::received(src, &decoded, len);
    let S2C::Discovery {
        device_id,
        nonce,
        active,
        name,
    } = decoded.message
    else {
        packets::dropped(src, len, "not a DISCOVERY");
        return;
    };

    let entry = DiscoveredDevice {
        device_id,
        name,
        addr: src,
        active,
        last_seen: Instant::now(),
        nonce,
        nonce_spent: false,
        announced,
    };
    let changed = {
        let mut table = lock(table);
        let old = table.devices.get(&device_id);
        let changed = old.is_none_or(|old| visible_change(old, &entry));

        // Only the first sighting is lifecycle news; the rest is the 1 Hz beat.
        if old.is_none() {
            tracing::info!(
                device = %device_id.short(),
                addr = %src,
                name = %entry.name,
                active,
                "device discovered"
            );
        }
        table.devices.insert(device_id, entry);

        changed
    };

    if changed {
        changes.send_modify(|n| *n += 1);
    }
    heard.send_modify(|n| *n += 1);
}
