//! A UDP relay between a client and a simulator on the control path.
//!
//! The client learns the control address from the source of `DISCOVERY`, so
//! the simulator broadcasts to the relay's back socket and the relay forwards
//! it from its front socket. The client then handshakes with the front
//! address, and everything it sends there is passed to the simulator. The
//! relay records every session reply, can damage the next ones and can
//! re-inject any datagram, which the client sees as coming from the device.
//! Camera records bypass it (they go to the data port the client announced).

use std::net::{SocketAddr, UdpSocket};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

use protocol::{S2C, TRAILER_BYTES, decode_s2c};

/// How a [`Relay`] damages a datagram.
#[derive(Clone, Copy, Debug)]
pub enum Tamper {
    /// Flips a bit of the authentication tag (the datagram's last byte).
    Tag,

    /// Flips a bit of the last body byte and keeps the old tag.
    Body,
}

/// Which simulator-to-client datagrams a pending tamper applies to.
pub type Selector = fn(&S2C) -> bool;

/// A tamper order: how, which datagrams, and how many are left.
struct TamperOrder {
    how: Tamper,
    select: Selector,
    left: u32,
}

/// State shared by the relay's threads and the test.
struct Shared {
    stop: AtomicBool,
    sim: Mutex<Option<SocketAddr>>,
    client_discovery: SocketAddr,
    client_control: Mutex<Option<SocketAddr>>,
    recorded: Mutex<Vec<Vec<u8>>>,
    tamper: Mutex<Option<TamperOrder>>,
    tampered: AtomicU64,
    to_sim: AtomicU64,
}

/// A relay for the control path; see the module documentation.
pub struct Relay {
    front: Arc<UdpSocket>,
    back: Arc<UdpSocket>,
    shared: Arc<Shared>,
    threads: Vec<JoinHandle<()>>,
}

impl Relay {
    /// Starts a relay that forwards `DISCOVERY` to the client's `discovery_port`.
    pub fn start(discovery_port: u16) -> Self {
        let bind = || {
            let socket = UdpSocket::bind("127.0.0.1:0").expect("bind relay socket");
            socket
                .set_read_timeout(Some(Duration::from_millis(20)))
                .expect("relay read timeout");

            Arc::new(socket)
        };
        let (front, back) = (bind(), bind());

        let shared = Arc::new(Shared {
            stop: AtomicBool::new(false),
            sim: Mutex::new(None),
            client_discovery: SocketAddr::from(([127, 0, 0, 1], discovery_port)),
            client_control: Mutex::new(None),
            recorded: Mutex::new(Vec::new()),
            tamper: Mutex::new(None),
            tampered: AtomicU64::new(0),
            to_sim: AtomicU64::new(0),
        });

        let threads = vec![
            std::thread::spawn({
                let (front, back, shared) = (front.clone(), back.clone(), shared.clone());
                move || client_to_sim(&front, &back, &shared)
            }),
            std::thread::spawn({
                let (front, back, shared) = (front.clone(), back.clone(), shared.clone());
                move || sim_to_client(&front, &back, &shared)
            }),
        ];

        Self {
            front,
            back,
            shared,
            threads,
        }
    }

    /// The address the client must treat as the device (probe target).
    pub fn front_addr(&self) -> SocketAddr {
        self.front.local_addr().expect("front address")
    }

    /// The address the simulator must broadcast `DISCOVERY` to.
    pub fn back_addr(&self) -> SocketAddr {
        self.back.local_addr().expect("back address")
    }

    /// Tells the relay where the simulator listens.
    pub fn set_sim(&self, addr: SocketAddr) {
        *self.shared.sim.lock().expect("relay lock") = Some(addr);
    }

    /// Session replies seen so far, oldest first, as the simulator sent them.
    pub fn recorded(&self) -> Vec<Vec<u8>> {
        self.shared.recorded.lock().expect("relay lock").clone()
    }

    /// Recorded replies whose decoded message satisfies `select`.
    pub fn recorded_where(&self, select: Selector) -> Vec<Vec<u8>> {
        self.recorded()
            .into_iter()
            .filter(|d| decode_s2c(d).is_ok_and(|m| select(&m.message)))
            .collect()
    }

    /// Damages the next `count` replies matching `select`, then forwards them.
    pub fn tamper_next(&self, how: Tamper, select: Selector, count: u32) {
        *self.shared.tamper.lock().expect("relay lock") = Some(TamperOrder {
            how,
            select,
            left: count,
        });
    }

    /// Replies damaged so far.
    pub fn tampered(&self) -> u64 {
        self.shared.tampered.load(Ordering::Relaxed)
    }

    /// Datagrams the client sent to the device so far (probes included).
    pub fn to_sim(&self) -> u64 {
        self.shared.to_sim.load(Ordering::Relaxed)
    }

    /// Sends `datagram` to the client's control socket as if the device had.
    pub fn inject(&self, datagram: &[u8]) {
        let target = *self.shared.client_control.lock().expect("relay lock");
        let target = target.expect("the client has not sent anything yet");
        self.front.send_to(datagram, target).expect("inject");
    }
}

impl Drop for Relay {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::Relaxed);
        for thread in self.threads.drain(..) {
            let _ = thread.join();
        }
    }
}

/// Client to simulator: everything the client sends to the front socket.
fn client_to_sim(front: &UdpSocket, back: &UdpSocket, shared: &Shared) {
    let mut buf = [0u8; 2048];

    while !shared.stop.load(Ordering::Relaxed) {
        // Timeouts and Windows' ICMP "connection reset" are not errors here.
        let Ok((len, src)) = front.recv_from(&mut buf) else {
            continue;
        };

        // Probes come from the discovery socket; their answers go back there.
        if src.port() != shared.client_discovery.port() {
            *shared.client_control.lock().expect("relay lock") = Some(src);
        }

        let sim = *shared.sim.lock().expect("relay lock");
        if let Some(sim) = sim {
            let _ = back.send_to(&buf[..len], sim);
            shared.to_sim.fetch_add(1, Ordering::Relaxed);
        }
    }
}

/// Simulator to client: `DISCOVERY` to the discovery port, the rest recorded
/// and sent to the control socket.
fn sim_to_client(front: &UdpSocket, back: &UdpSocket, shared: &Shared) {
    let mut buf = [0u8; 2048];

    while !shared.stop.load(Ordering::Relaxed) {
        let Ok((len, _)) = back.recv_from(&mut buf) else {
            continue;
        };
        let mut datagram = buf[..len].to_vec();
        let Ok(decoded) = decode_s2c(&datagram) else {
            continue;
        };

        if matches!(decoded.message, S2C::Discovery { .. }) {
            let _ = front.send_to(&datagram, shared.client_discovery);

            continue;
        }

        // The recording keeps the genuine bytes, whatever is forwarded.
        shared
            .recorded
            .lock()
            .expect("relay lock")
            .push(datagram.clone());

        {
            let mut order = shared.tamper.lock().expect("relay lock");
            if let Some(o) = order
                .as_mut()
                .filter(|o| o.left > 0 && (o.select)(&decoded.message))
            {
                match o.how {
                    Tamper::Tag => datagram[len - 1] ^= 0x01,
                    Tamper::Body => datagram[len - TRAILER_BYTES - 1] ^= 0x01,
                }
                o.left -= 1;
                shared.tampered.fetch_add(1, Ordering::Relaxed);
            }
        }

        let target = *shared.client_control.lock().expect("relay lock");
        if let Some(target) = target {
            let _ = front.send_to(&datagram, target);
        }
    }
}
