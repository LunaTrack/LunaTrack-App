//! The SteamVR connection, kept on a thread of its own.
//!
//! OpenVR's interfaces belong to the thread that connected, so one thread owns
//! the [`Vr`] and the commands send it requests. While connected it also polls
//! the runtime's events, so a SteamVR that closes is let go of promptly.
//!
//! Besides the developer test, the thread plays the calibration's shows: a
//! choreography of dot, ring and trail over the backdrop, started at a given
//! moment so the calibration job that collects the samples runs on the same clock.

use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use serde::Serialize;
use tokio::sync::oneshot;
use vr::sequence::{Frame, Look, Phase, Sequence, Sweep, Timing};
use vr::{Angles, Availability, Status, Vr};

use crate::state::lock;

/// How often a connected thread polls SteamVR's events.
const POLL_INTERVAL: Duration = Duration::from_millis(50);

/// How often an animating thread draws: about the rate of a 90 Hz headset.
const FRAME_INTERVAL: Duration = Duration::from_millis(11);

/// How often a disconnected thread checks whether SteamVR is running, to connect.
const AUTO_CONNECT_INTERVAL: Duration = Duration::from_secs(3);

/// How long after SteamVR closes the thread waits before checking again, so it
/// doesn't catch a SteamVR still on its way out (and start it again).
const AUTO_CONNECT_AFTER_QUIT: Duration = Duration::from_secs(10);

/// How often the eye positions are read again, for drivers that don't announce a
/// new eye distance.
const EYE_REFRESH: Duration = Duration::from_secs(1);

/// The dot grid: ±25° by ±18° and half of that on the axes. The calibration and
/// the test both use it.
pub const GRID: [(f32, f32); 13] = [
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

/// How long a finished show stays before it is taken down, so the last dot
/// doesn't vanish the moment its capture ends.
const SHOW_END_HOLD: Duration = Duration::from_millis(300);

/// The overlay ids the shows use.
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

    /// Whether the app connects by itself whenever SteamVR runs. A disconnect by
    /// the user turns it off until the next connect.
    pub auto_connect: bool,

    /// Where the left and right eye sit in head space, in meters, while connected.
    /// The calibration aims each eye's dot target with them.
    #[serde(skip)]
    pub eyes: Option<[[f32; 3]; 2]>,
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
            auto_connect: true,
            eyes: None,
        }
    }
}

/// What the thread draws over time.
#[derive(Debug, Clone, PartialEq)]
pub enum Show {
    /// Dots that glide from point to point, each with a closing ring.
    Dots(Sequence),

    /// One dot that sweeps around in a spiral.
    Sweep(Sweep),

    /// Shows one after another, each from its time (seconds after the start). Between
    /// two, the earlier one holds its last dot.
    Chain(Vec<(f32, Show)>),
}

impl Show {
    /// The dot calibration's choreography over [`GRID`], from the middle.
    pub fn grid() -> Sequence {
        let points = GRID
            .iter()
            .map(|&(yaw, pitch)| Angles::new(yaw, pitch))
            .collect();

        Sequence::new(
            points,
            Angles::default(),
            Timing::default(),
            Look::default(),
        )
    }

    fn frame(&self, t: f32) -> Frame {
        match self {
            Self::Dots(sequence) => sequence.frame(t),
            Self::Sweep(sweep) => sweep.frame(t),
            Self::Chain(parts) => {
                let current = parts
                    .iter()
                    .rev()
                    .find(|(from, _)| t >= *from)
                    .or(parts.first());

                match current {
                    Some((from, show)) => show.frame(t - from),
                    None => Sequence::new(
                        Vec::new(),
                        Angles::default(),
                        Timing::default(),
                        Look::default(),
                    )
                    .frame(t),
                }
            }
        }
    }

    fn duration_s(&self) -> f32 {
        match self {
            Self::Dots(sequence) => sequence.duration_s(),
            Self::Sweep(sweep) => sweep.duration_s,
            Self::Chain(parts) => parts
                .last()
                .map_or(0.0, |(from, show)| from + show.duration_s()),
        }
    }

    /// The dot's size, and the largest ring any part starts with, which is what the
    /// ring overlays are readied for.
    fn look(&self) -> Look {
        match self {
            Self::Dots(sequence) => sequence.look,
            Self::Sweep(_) => Look::default(),
            Self::Chain(parts) => {
                let looks: Vec<Look> = parts.iter().map(|(_, show)| show.look()).collect();

                Look {
                    dot_deg: looks
                        .first()
                        .map_or(Look::default().dot_deg, |look| look.dot_deg),
                    ring_start_deg: looks
                        .iter()
                        .map(|look| look.ring_start_deg)
                        .fold(0.0, f32::max),
                }
            }
        }
    }
}

/// A show being played.
struct Playing {
    show: Show,

    /// When its time 0 is; may be ahead, and then it waits at its start.
    start: Instant,

    /// The test loops; a calibration's show ends.
    looping: bool,
}

/// A request to the VR thread, with where its answer goes.
enum Request {
    Connect(oneshot::Sender<()>),
    Disconnect(oneshot::Sender<()>),
    Test(VrTest, oneshot::Sender<()>),
    Play(Show, Instant, bool, oneshot::Sender<()>),
    StopShow(oneshot::Sender<()>),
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

    /// Plays `show` with its time 0 at `start`, in place of the test, over the
    /// backdrop or over the scene. Fails when not connected or the overlays can't be
    /// set up.
    pub async fn play(&self, show: Show, start: Instant, backdrop: bool) -> Result<(), String> {
        let status = self
            .ask(|done| Request::Play(show, start, backdrop, done))
            .await;

        match (status.connected, status.error) {
            (false, _) => Err("SteamVR isn't connected".to_owned()),
            (true, Some(error)) => Err(error),
            (true, None) => Ok(()),
        }
    }

    /// Takes down the show being played, if any.
    pub async fn stop_show(&self) {
        self.ask(Request::StopShow).await;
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

/// The thread's side: the connection, the test and the show it plays.
struct Worker {
    status: Arc<Mutex<VrStatus>>,
    vr: Option<Vr>,
    test: VrTest,
    playing: Option<Playing>,
    last_eye_check: Instant,

    /// Whether to connect by itself whenever SteamVR runs, and when to look next.
    auto_connect: bool,
    next_check: Instant,
}

impl Worker {
    fn new(status: Arc<Mutex<VrStatus>>) -> Self {
        Self {
            status,
            vr: None,
            test: VrTest::Off,
            playing: None,
            last_eye_check: Instant::now(),
            auto_connect: true,
            next_check: Instant::now(),
        }
    }

    /// Handles requests until told to stop or the service is gone.
    fn run(mut self, requests: Receiver<Request>) {
        loop {
            // Idle, the thread only waits; connected, it wakes to poll and draw too.
            let request = if self.vr.is_some() {
                let wait = if self.playing.is_some() {
                    FRAME_INTERVAL
                } else {
                    POLL_INTERVAL
                };

                match requests.recv_timeout(wait) {
                    Ok(request) => Some(request),
                    Err(RecvTimeoutError::Timeout) => None,
                    Err(RecvTimeoutError::Disconnected) => break,
                }
            } else if self.auto_connect {
                // Disconnected, it wakes now and then to see whether SteamVR runs.
                let wait = self.next_check.saturating_duration_since(Instant::now());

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
                    self.set_auto_connect(true);
                    self.connect();
                    let _ = done.send(());
                }
                Some(Request::Disconnect(done)) => {
                    self.set_auto_connect(false);
                    self.disconnect(None);
                    let _ = done.send(());
                }
                Some(Request::Test(test, done)) => {
                    self.start_test(test);
                    let _ = done.send(());
                }
                Some(Request::Play(show, start, backdrop, done)) => {
                    self.play(show, start, backdrop);
                    let _ = done.send(());
                }
                Some(Request::StopShow(done)) => {
                    if self
                        .playing
                        .as_ref()
                        .is_some_and(|playing| !playing.looping)
                    {
                        self.start_test(VrTest::Off);
                    }
                    let _ = done.send(());
                }
                Some(Request::Stop) => break,
                None => {}
            }

            if self.vr.is_none() && self.auto_connect && Instant::now() >= self.next_check {
                self.next_check = Instant::now() + AUTO_CONNECT_INTERVAL;
                self.connect_if_running();
            }

            self.tick();
        }

        self.disconnect(None);
    }

    /// Connects, starting SteamVR if it isn't running.
    fn connect(&mut self) {
        if self.vr.is_some() {
            return;
        }

        match Vr::connect() {
            Ok(vr) => self.connected(vr),
            Err(error) => {
                tracing::warn!("{error}");
                self.update(|status| status.error = Some(error.to_string()));
            }
        }
    }

    /// Connects when SteamVR is running, and does nothing when it isn't.
    fn connect_if_running(&mut self) {
        match Vr::connect_if_running() {
            Ok(Some(vr)) => self.connected(vr),
            Ok(None) => {}
            Err(error) => {
                // Checked every few seconds, so a lasting failure is logged once.
                let message = error.to_string();
                let new = lock(&self.status).error.as_deref() != Some(message.as_str());

                if new {
                    tracing::warn!("{message}");
                    self.update(|status| status.error = Some(message));
                }
            }
        }
    }

    fn connected(&mut self, vr: Vr) {
        let ipd_mm = vr.eye_distance() * 1000.0;
        let eyes = vr.eye_positions();

        tracing::info!("connected to SteamVR, eyes {ipd_mm:.1} mm apart");
        self.vr = Some(vr);
        self.last_eye_check = Instant::now();

        // The UI reads the runtime only while disconnected, and the automatic connect
        // can come before its first read, so a connection says what it proves.
        self.update(|status| {
            status.runtime = VrRuntime::Installed;
            status.hmd_present = true;
            status.connected = true;
            status.ipd_mm = Some(ipd_mm);
            status.eyes = Some(eyes);
            status.error = None;
        });
        self.start_test(self.test);
    }

    fn set_auto_connect(&mut self, on: bool) {
        self.auto_connect = on;
        self.next_check = Instant::now() + AUTO_CONNECT_INTERVAL;
        self.update(|status| status.auto_connect = on);
    }

    /// Drops the connection, keeping `error` for the UI.
    fn disconnect(&mut self, error: Option<String>) {
        if self.vr.take().is_some() {
            tracing::info!("disconnected from SteamVR");
        }

        self.test = VrTest::Off;
        self.playing = None;
        self.update(|status| {
            status.connected = false;
            status.ipd_mm = None;
            status.eyes = None;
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
                self.next_check = Instant::now() + AUTO_CONNECT_AFTER_QUIT;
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
            let eyes = vr.eye_positions();

            tracing::info!("eye distance now {ipd_mm:.1} mm");
            self.update(|status| {
                status.ipd_mm = Some(ipd_mm);
                status.eyes = Some(eyes);
            });
        }

        self.draw();
    }

    /// Switches to `test`, setting up what stays still while it runs. A
    /// calibration's show stops.
    fn start_test(&mut self, test: VrTest) {
        self.test = test;
        self.playing = None;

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
                // Starting from the last point makes the loop's wrap one more glide.
                let grid = Show::grid();
                let last = *grid.points().last().expect("the grid has points");
                let grid = Sequence::new(grid.points().to_vec(), last, grid.timing, grid.look);

                Self::set_stage(vr, &grid.look, true).map(|()| {
                    self.playing = Some(Playing {
                        show: Show::Dots(grid),
                        start: Instant::now(),
                        looping: true,
                    });
                })
            }
        };

        self.update(|status| {
            status.test = test;
            status.error = result.err().map(|error| error.to_string());
        });

        self.draw();
    }

    /// Starts a calibration's `show` at `start`, in place of the test.
    fn play(&mut self, show: Show, start: Instant, backdrop: bool) {
        self.test = VrTest::Off;
        self.playing = None;

        let Some(vr) = &mut self.vr else {
            return;
        };

        let look = show.look();
        let result = vr
            .hide_all()
            .and_then(|()| Self::set_stage(vr, &look, backdrop));

        if result.is_ok() {
            self.playing = Some(Playing {
                show,
                start,
                looping: false,
            });
        }

        self.update(|status| {
            status.test = VrTest::Off;
            status.error = result.err().map(|error| error.to_string());
        });

        self.draw();
    }

    /// Shows the backdrop, or not, and readies the ring's sizes for a show with `look`.
    fn set_stage(vr: &mut Vr, look: &Look, backdrop: bool) -> Result<(), vr::VrError> {
        let stage = if backdrop {
            vr.show_backdrop(BACKDROP_COLOR)
        } else {
            vr.hide_backdrop()
        };

        stage.and_then(|()| {
            vr.preload_ring(
                RING,
                look.dot_deg,
                look.ring_start_deg,
                RING_RIM_DEG,
                RING_COLOR,
            )
        })
    }

    /// Draws the show at this moment. A test loops; a calibration's show is taken
    /// down a moment after it ends.
    fn draw(&mut self) {
        let (Some(vr), Some(playing)) = (&mut self.vr, &self.playing) else {
            return;
        };

        let duration = playing.show.duration_s();
        let now = Instant::now();
        let elapsed = now.saturating_duration_since(playing.start).as_secs_f32();

        let t = if playing.looping && duration > 0.0 {
            elapsed % duration
        } else {
            elapsed
        };

        if !playing.looping
            && now > playing.start + Duration::from_secs_f32(duration) + SHOW_END_HOLD
        {
            self.playing = None;

            if let Err(error) = vr.hide_all() {
                self.update(|status| status.error = Some(error.to_string()));
            }

            return;
        }

        let frame = playing.show.frame(t);
        let dot_deg = playing.show.look().dot_deg;

        // A finished show holds its last dot without a trail.
        let tail = if frame.phase == Phase::Done {
            frame.at
        } else {
            frame.tail
        };
        let frame = Frame { tail, ..frame };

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
