//! The SteamVR connection, kept on a thread of its own.
//!
//! OpenVR's interfaces belong to the thread that connected, so one thread owns
//! the [`Vr`] and the commands send it requests. While connected it also polls
//! the runtime's events, so a SteamVR that closes is let go of promptly.

use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use serde::Serialize;
use tokio::sync::oneshot;
use vr::sequence::{Look, Sequence, Timing};
use vr::{Angles, Availability, Status, Vr};

use crate::state::lock;

/// How often a connected thread polls SteamVR's events.
const POLL_INTERVAL: Duration = Duration::from_millis(50);

/// How often an animating thread draws: about the rate of a 90 Hz headset.
const FRAME_INTERVAL: Duration = Duration::from_millis(11);

/// How often the eye positions are read again, for drivers that don't announce a
/// new eye distance.
const EYE_REFRESH: Duration = Duration::from_secs(1);

/// The test grid: ±25° by ±18° and half of that on the axes, as the dot
/// calibration will use.
const GRID: [(f32, f32); 13] = [
    (0.0, 0.0),
    (-25.0, 18.0),
    (0.0, 18.0),
    (25.0, 18.0),
    (-25.0, 0.0),
    (25.0, 0.0),
    (-25.0, -18.0),
    (0.0, -18.0),
    (25.0, -18.0),
    (-12.5, 0.0),
    (12.5, 0.0),
    (0.0, 9.0),
    (0.0, -9.0),
];

/// Colors from the app's theme (`src/app.css`): the backdrop is `--night`, the dot
/// `--star` and the ring `--moon`.
const BACKDROP_COLOR: [u8; 3] = [0x1c, 0x1a, 0x2a];
const DOT_COLOR: [u8; 3] = [0xec, 0xd9, 0xa6];
const RING_COLOR: [u8; 3] = [0xcd, 0xc2, 0xda];

/// The ring's rim, in degrees; it stays this wide while the ring shrinks.
const RING_RIM_DEG: f32 = 0.25;

/// The overlay ids the test uses.
const DOT: &str = "dot";
const RING: &str = "ring";
const TRAIL: &str = "trail";

/// The trail behind a moving dot: a line from the dot back to a point that follows
/// it more slowly (`Timing::trail_factor`), narrowing and fading toward that end.
/// Purely a look, tuned by eye.
/// The trail's width at the dot, as a share of the dot's size, and its opacity there.
const TRAIL_WIDTH_SHARE: f32 = 0.8;
const TRAIL_ALPHA: f32 = 0.5;

/// The trail's color: `--ink-dim`, a soft grey of the theme.
const TRAIL_COLOR: [u8; 3] = [0xa2, 0x9e, 0xb3];

/// What the test overlay shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum VrTest {
    /// Nothing.
    Off,

    /// One dot straight ahead.
    Center,

    /// The grid calibration's choreography on the backdrop, over and over.
    Grid,
}

/// Whether SteamVR can be used at all.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum VrRuntime {
    /// The OpenVR library didn't load.
    Unsupported,

    /// SteamVR isn't installed.
    Missing,

    /// SteamVR is installed.
    Installed,
}

/// The state the UI shows.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VrStatus {
    pub runtime: VrRuntime,

    /// OpenVR's guess that a headset is plugged in, made without connecting.
    pub hmd_present: bool,

    pub connected: bool,

    /// The distance between the eyes SteamVR reports, while connected.
    pub ipd_mm: Option<f32>,

    /// What the test overlay shows.
    pub test: VrTest,

    /// Why the last connect or overlay call failed, until the next one succeeds.
    pub error: Option<String>,
}

impl Default for VrStatus {
    fn default() -> Self {
        Self {
            runtime: VrRuntime::Unsupported,
            hmd_present: false,
            connected: false,
            ipd_mm: None,
            test: VrTest::Off,
            error: None,
        }
    }
}

/// A request to the VR thread, with where its answer goes.
enum Request {
    Connect(oneshot::Sender<()>),
    Disconnect(oneshot::Sender<()>),
    Test(VrTest, oneshot::Sender<()>),
    Stop,
}

/// The SteamVR connection and its thread.
pub struct VrService {
    requests: Sender<Request>,
    status: Arc<Mutex<VrStatus>>,
    thread: Mutex<Option<JoinHandle<()>>>,
}

impl Default for VrService {
    fn default() -> Self {
        Self::new()
    }
}

impl VrService {
    /// Starts the thread, idle until asked to connect.
    pub fn new() -> Self {
        let (requests, received) = mpsc::channel();
        let status = Arc::new(Mutex::new(VrStatus::default()));

        let shared = status.clone();
        let thread = std::thread::Builder::new()
            .name("vr".to_owned())
            .spawn(move || Worker::new(shared).run(received))
            .map_err(|error| tracing::error!("cannot start the VR thread: {error}"))
            .ok();

        Self {
            requests,
            status,
            thread: Mutex::new(thread),
        }
    }

    /// The current state, with SteamVR's availability checked again while disconnected.
    pub fn status(&self) -> VrStatus {
        let mut status = lock(&self.status);

        if !status.connected {
            (status.runtime, status.hmd_present) = match vr::availability() {
                Availability::Unsupported(_) => (VrRuntime::Unsupported, false),
                Availability::NoRuntime => (VrRuntime::Missing, false),
                Availability::Installed { hmd_present } => (VrRuntime::Installed, hmd_present),
            };
        }

        status.clone()
    }

    /// Connects, starting SteamVR if needed; the error is in the status.
    pub async fn connect(&self) -> VrStatus {
        self.ask(Request::Connect).await
    }

    /// Lets go of SteamVR and its overlays.
    pub async fn disconnect(&self) -> VrStatus {
        self.ask(Request::Disconnect).await
    }

    /// Switches the test overlay.
    pub async fn test(&self, test: VrTest) -> VrStatus {
        self.ask(|done| Request::Test(test, done)).await
    }

    /// Disconnects and ends the thread, for app exit.
    pub fn shutdown(&self) {
        let _ = self.requests.send(Request::Stop);

        if let Some(thread) = lock(&self.thread).take() {
            let _ = thread.join();
        }
    }

    /// Sends a request and waits until the thread handled it.
    async fn ask(&self, request: impl FnOnce(oneshot::Sender<()>) -> Request) -> VrStatus {
        let (done, handled) = oneshot::channel();

        if self.requests.send(request(done)).is_ok() {
            let _ = handled.await;
        }

        self.status()
    }
}

/// The thread's side: the connection and the test it shows.
struct Worker {
    status: Arc<Mutex<VrStatus>>,
    vr: Option<Vr>,
    test: VrTest,

    /// The grid's choreography and when it started.
    grid: Sequence,
    started: Instant,

    last_eye_check: Instant,
}

impl Worker {
    fn new(status: Arc<Mutex<VrStatus>>) -> Self {
        let points: Vec<Angles> = GRID
            .iter()
            .map(|&(yaw, pitch)| Angles::new(yaw, pitch))
            .collect();

        // Starting from the last point makes the loop's wrap one more glide.
        let start = *points.last().expect("the grid has points");

        Self {
            status,
            vr: None,
            test: VrTest::Off,
            grid: Sequence::new(points, start, Timing::default(), Look::default()),
            started: Instant::now(),
            last_eye_check: Instant::now(),
        }
    }

    /// Handles requests until told to stop or the service is gone.
    fn run(mut self, requests: Receiver<Request>) {
        loop {
            // Idle, the thread only waits; connected, it wakes to poll and draw too.
            let request = if self.vr.is_some() {
                let wait = if self.test == VrTest::Grid {
                    FRAME_INTERVAL
                } else {
                    POLL_INTERVAL
                };

                match requests.recv_timeout(wait) {
                    Ok(request) => Some(request),
                    Err(RecvTimeoutError::Timeout) => None,
                    Err(RecvTimeoutError::Disconnected) => break,
                }
            } else {
                match requests.recv() {
                    Ok(request) => Some(request),
                    Err(_) => break,
                }
            };

            match request {
                Some(Request::Connect(done)) => {
                    self.connect();
                    let _ = done.send(());
                }
                Some(Request::Disconnect(done)) => {
                    self.disconnect(None);
                    let _ = done.send(());
                }
                Some(Request::Test(test, done)) => {
                    self.start_test(test);
                    let _ = done.send(());
                }
                Some(Request::Stop) => break,
                None => {}
            }

            self.tick();
        }

        self.disconnect(None);
    }

    fn connect(&mut self) {
        if self.vr.is_some() {
            return;
        }

        match Vr::connect() {
            Ok(vr) => {
                let ipd_mm = vr.eye_distance() * 1000.0;

                tracing::info!("connected to SteamVR, eyes {ipd_mm:.1} mm apart");
                self.vr = Some(vr);
                self.last_eye_check = Instant::now();
                self.update(|status| {
                    status.connected = true;
                    status.ipd_mm = Some(ipd_mm);
                    status.error = None;
                });
                self.start_test(self.test);
            }
            Err(error) => {
                tracing::warn!("{error}");
                self.update(|status| status.error = Some(error.to_string()));
            }
        }
    }

    /// Drops the connection, keeping `error` for the UI.
    fn disconnect(&mut self, error: Option<String>) {
        if self.vr.take().is_some() {
            tracing::info!("disconnected from SteamVR");
        }

        self.test = VrTest::Off;
        self.update(|status| {
            status.connected = false;
            status.ipd_mm = None;
            status.test = VrTest::Off;
            if error.is_some() {
                status.error = error;
            }
        });
    }

    /// Polls events, follows the eye distance and draws the next frame.
    fn tick(&mut self) {
        let Some(vr) = &mut self.vr else {
            return;
        };

        let mut eyes_changed = match vr.poll() {
            Status::Quit => {
                tracing::info!("SteamVR is closing");
                self.disconnect(None);
                return;
            }
            Status::EyesChanged => true,
            Status::Running => false,
        };

        if self.last_eye_check.elapsed() >= EYE_REFRESH {
            self.last_eye_check = Instant::now();
            eyes_changed |= vr.refresh_eyes();
        }

        if eyes_changed {
            let ipd_mm = vr.eye_distance() * 1000.0;

            tracing::info!("eye distance now {ipd_mm:.1} mm");
            self.update(|status| status.ipd_mm = Some(ipd_mm));
        }

        if self.test == VrTest::Grid {
            self.draw_grid();
        }
    }

    /// Switches to `test`, setting up what stays still while it runs.
    fn start_test(&mut self, test: VrTest) {
        self.test = test;
        self.started = Instant::now();

        let Some(vr) = &mut self.vr else {
            return;
        };

        let result = match test {
            VrTest::Off => vr.hide_all(),
            VrTest::Center => vr
                .hide_backdrop()
                .and_then(|()| vr.hide(RING))
                .and_then(|()| vr.hide(TRAIL))
                .and_then(|()| {
                    vr.show_dot(DOT, Angles::default(), Look::default().dot_deg, DOT_COLOR)
                }),
            VrTest::Grid => {
                let look = self.grid.look;

                vr.show_backdrop(BACKDROP_COLOR).and_then(|()| {
                    vr.preload_ring(
                        RING,
                        look.dot_deg,
                        look.ring_start_deg,
                        RING_RIM_DEG,
                        RING_COLOR,
                    )
                })
            }
        };

        self.update(|status| {
            status.test = test;
            status.error = result.err().map(|error| error.to_string());
        });

        if test == VrTest::Grid {
            self.draw_grid();
        }
    }

    /// Draws the grid's choreography at this moment, looping.
    fn draw_grid(&mut self) {
        let Some(vr) = &mut self.vr else {
            return;
        };

        let duration = self.grid.duration_s();
        let t = self.started.elapsed().as_secs_f32() % duration;
        let frame = self.grid.frame(t);
        let dot_deg = self.grid.look.dot_deg;

        // Each part draws even when another failed, and the first error shows.
        let ring = match frame.ring_deg {
            Some(size) => vr.show_ring(RING, frame.at, size, RING_RIM_DEG, RING_COLOR),
            None => vr.hide(RING),
        };
        let results = [
            vr.show_dot(DOT, frame.at, dot_deg, DOT_COLOR),
            ring,
            vr.show_trail(
                TRAIL,
                frame.tail,
                frame.at,
                TRAIL_WIDTH_SHARE * dot_deg,
                TRAIL_COLOR,
                TRAIL_ALPHA,
            ),
        ];

        // Errors only: clearing it every frame would hide one from a frame ago.
        if let Some(Err(error)) = results.into_iter().find(Result::is_err) {
            self.update(|status| status.error = Some(error.to_string()));
        }
    }

    fn update(&self, change: impl FnOnce(&mut VrStatus)) {
        change(&mut lock(&self.status));
    }
}
