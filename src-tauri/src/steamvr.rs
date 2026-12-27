//! The SteamVR connection, kept on a thread of its own.
//!
//! OpenVR's interfaces belong to the thread that connected, so one thread owns
//! the [`Vr`] and the commands send it requests. While connected it also polls
//! the runtime's events, so a SteamVR that closes is let go of promptly.
//!
//! Besides the developer test, the thread plays the calibration's shows: a
//! choreography of dot, ring and trail over the backdrop, started at a given
//! moment so the calibration job that collects the samples runs on the same clock.
//! It also shows a check's result for a few seconds, and the preview: the dot grid
//! with each eye's live gaze over it.

use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use calib::GazeCheck;
use serde::Serialize;
use tokio::sync::oneshot;
use vr::sequence::{Frame, Look, Phase, Sequence, Sweep, Timing};
use vr::{Angles, Availability, DISTANCE_M, Status, Vr, VrError, geometry, image};

use crate::state::lock;
use crate::vr_log::{Outage, VrLog};

/// How often a connected thread polls SteamVR's events.
const POLL_INTERVAL: Duration = Duration::from_millis(50);

/// How often an animating thread draws: about the rate of a 90 Hz headset.
const FRAME_INTERVAL: Duration = Duration::from_millis(11);

/// How often a disconnected thread checks whether SteamVR is running, to connect.
const AUTO_CONNECT_INTERVAL: Duration = Duration::from_secs(3);

/// How long after SteamVR closes the thread waits before checking again, so it
/// doesn't catch a SteamVR still on its way out (and start it again).
const AUTO_CONNECT_AFTER_QUIT: Duration = Duration::from_secs(10);

/// The most images one set-up uploads, with some to spare: the eyelid calibration's 32
/// (backdrop, 11 rings, intro, countdown, captions, dot and trail) on a new connection.
const SETUP_UPLOADS: u32 = 40;

/// SteamVR takes a fixed number of uploads per connection ([`vr::UPLOADS_PER_CONNECTION`]).
/// With fewer than this left the thread connects again while nothing shows, so a set-up
/// rarely has to wait for it.
const IDLE_UPLOADS: u32 = 100;

/// How often the log sums up the overlay calls while something is drawn.
const STATS_INTERVAL: Duration = Duration::from_secs(60);

/// A turn of the loop that takes this long is logged: drawing is a few quick calls, so SteamVR
/// kept it waiting. At most one is logged per [`SLOW_TURN_REPEAT`].
const SLOW_TURN: Duration = Duration::from_millis(100);
const SLOW_TURN_REPEAT: Duration = Duration::from_secs(1);

/// How often the eye positions are read again, for drivers that don't announce a
/// new eye distance.
const EYE_REFRESH: Duration = Duration::from_secs(1);

/// The dot grid: ±25° by ±18°, half of that on the axes, and the four half-way
/// corners last. The calibration and the test both use it.
///
/// The half-way corners give the outer rows something between their ends, so a fit
/// with terms that bend along a row isn't pinned by three dots alone, and an offline
/// fit can leave them out to compare with the first 13.
pub const GRID: [(f32, f32); 17] = [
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
    (12.5, -9.0),
    (12.5, 9.0),
    (-12.5, 9.0),
    (-12.5, -9.0),
];

/// Colors of the app's default palette (`src/palettes.css`): the backdrop is `--night`,
/// the dot `--star` and the ring `--moon`. They stay the same whatever palette the user
/// picks, so the light the eyes adapt to doesn't differ from one calibration to the next.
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

/// The trail's color: `--ink-dim`, a soft grey of that palette.
const TRAIL_COLOR: [u8; 3] = [0xa2, 0x9e, 0xb3];

/// Each eye's color in the preview and a check's result (left, right): `--star`
/// and `--moon`, as the app draws the eyes.
const EYE_COLORS: [[u8; 3]; 2] = [DOT_COLOR, RING_COLOR];

/// The size of an eye's gaze dot in the preview and a check's result, in degrees.
const GAZE_DOT_DEG: f32 = 1.2;

/// A target marker: a ring in `--ink-dim`, this wide, with the ring's rim.
const MARKER_DEG: f32 = 2.4;

/// How long a check's result stays in the headset.
const CHECK_RESULT_TIME: Duration = Duration::from_secs(6);

/// Where a check's result line sits, and how many degrees a font pixel takes.
const TEXT_PITCH_DEG: f32 = 24.0;
const TEXT_PIXEL_DEG: f32 = 0.2;

/// The intro before a show: where the title, the lines below it and the countdown
/// sit, and how many degrees a font pixel takes in each.
const INTRO_TITLE_PITCH_DEG: f32 = 10.0;
const INTRO_TITLE_PIXEL_DEG: f32 = 0.22;
const INTRO_LINE_PITCH_DEG: f32 = 5.5;
const INTRO_LINE_STEP_DEG: f32 = 2.0;
const INTRO_LINE_PIXEL_DEG: f32 = 0.15;
const INTRO_COUNT_PITCH_DEG: f32 = -5.0;
const INTRO_COUNT_PIXEL_DEG: f32 = 0.6;

/// Where a show's captions sit (below the dot straight ahead), and how many degrees
/// a font pixel takes.
const CAPTION_PITCH_DEG: f32 = -6.0;
const CAPTION_PIXEL_DEG: f32 = 0.2;

/// Text shown on the backdrop before a show starts, over a countdown to its start.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Intro {
    pub title: String,
    pub lines: Vec<String>,
}

/// A line shown under the dot while a show plays, from `from_s` seconds after its
/// start until the next caption's time or the show's end.
#[derive(Debug, Clone, PartialEq)]
pub struct Caption {
    pub from_s: f32,
    pub text: String,
}

/// What the preview reads each frame: each eye's gaze (left, right) in output
/// units, `None` for an eye not tracked, and the gaze full scale in degrees.
pub type GazeSource = Arc<dyn Fn() -> ([Option<[f32; 2]>; 2], f32) + Send + Sync>;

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

    /// Whether the preview is on.
    pub preview: bool,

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
            preview: false,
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

    /// The intro's overlays until the show starts, if it has one.
    intro: Option<IntroOverlays>,

    /// The captions' overlays, if the show has any.
    captions: Option<CaptionOverlays>,
}

/// A show's captions, loaded when the show is set up.
struct CaptionOverlays {
    /// Each caption's start (seconds into the show), id and width in degrees.
    lines: Vec<(f32, String, f32)>,

    /// The index of the caption showing.
    showing: Option<usize>,
}

impl CaptionOverlays {
    /// Loads, without showing, the overlays of `captions`, sorted by their start.
    fn load(vr: &mut Vr, captions: &[Caption]) -> Result<Self, vr::VrError> {
        let mut sorted: Vec<&Caption> = captions.iter().collect();
        sorted.sort_by(|a, b| a.from_s.total_cmp(&b.from_s));

        let mut lines = Vec::with_capacity(sorted.len());
        for (i, caption) in sorted.into_iter().enumerate() {
            let id = format!("caption.{i}");
            let width =
                image::text_width_px(caption.text.chars().count()) as f32 * CAPTION_PIXEL_DEG;

            vr.load_image(&id, &image::text(&[(&caption.text, RING_COLOR)]))?;
            lines.push((caption.from_s, id, width));
        }

        Ok(Self {
            lines,
            showing: None,
        })
    }

    /// Shows the caption of show time `t`, changing only what changed.
    fn show(&mut self, vr: &mut Vr, t: f32) -> Result<(), vr::VrError> {
        let current = self.lines.iter().rposition(|(from, _, _)| t >= *from);

        if current == self.showing {
            return Ok(());
        }

        if let Some(old) = self.showing.take() {
            vr.hide(&self.lines[old].1)?;
        }
        if let Some(index) = current {
            let (_, id, width) = &self.lines[index];

            vr.place_image(id, Angles::new(0.0, CAPTION_PITCH_DEG), *width)?;
        }
        self.showing = current;

        Ok(())
    }
}

/// An intro's overlays, loaded when the show is set up.
struct IntroOverlays {
    /// The title and the lines: id, where, and width in degrees.
    text: Vec<(String, Angles, f32)>,

    /// The width of each countdown number's overlay, `count.1` first.
    counts: Vec<f32>,

    /// The number showing, once the intro shows.
    showing: Option<u32>,
}

impl IntroOverlays {
    /// Loads, without showing, the overlays of `intro` and of the numbers up to `seconds`.
    fn load(vr: &mut Vr, intro: &Intro, seconds: u32) -> Result<Self, vr::VrError> {
        let mut text = Vec::new();
        let rows = std::iter::once((
            &intro.title,
            INTRO_TITLE_PITCH_DEG,
            INTRO_TITLE_PIXEL_DEG,
            DOT_COLOR,
        ))
        .chain(intro.lines.iter().enumerate().map(|(i, line)| {
            let pitch = INTRO_LINE_PITCH_DEG - i as f32 * INTRO_LINE_STEP_DEG;

            (line, pitch, INTRO_LINE_PIXEL_DEG, RING_COLOR)
        }));

        for (i, (line, pitch, pixel_deg, color)) in rows.enumerate() {
            let id = format!("intro.{i}");
            let width = image::text_width_px(line.chars().count()) as f32 * pixel_deg;

            vr.load_image(&id, &image::text(&[(line, color)]))?;
            text.push((id, Angles::new(0.0, pitch), width));
        }

        let counts = (1..=seconds.max(1))
            .map(|n| {
                let number = n.to_string();

                vr.load_image(&format!("count.{n}"), &image::text(&[(&number, DOT_COLOR)]))
                    .map(|()| image::text_width_px(number.len()) as f32 * INTRO_COUNT_PIXEL_DEG)
            })
            .collect::<Result<_, _>>()?;

        Ok(Self {
            text,
            counts,
            showing: None,
        })
    }

    /// Shows the text and the number `left`, changing only what changed.
    fn show(&mut self, vr: &mut Vr, left: u32) -> Result<(), vr::VrError> {
        let left = left.clamp(1, self.counts.len() as u32);

        if self.showing == Some(left) {
            return Ok(());
        }

        if self.showing.is_none() {
            for (id, at, width) in &self.text {
                vr.place_image(id, *at, *width)?;
            }
        }

        let width = self.counts[left as usize - 1];
        vr.place_image(
            &format!("count.{left}"),
            Angles::new(0.0, INTRO_COUNT_PITCH_DEG),
            width,
        )?;

        if let Some(old) = self.showing.replace(left) {
            vr.hide(&format!("count.{old}"))?;
        }

        Ok(())
    }

    /// Takes the intro down.
    fn hide(&self, vr: &mut Vr) -> Result<(), vr::VrError> {
        self.text.iter().try_for_each(|(id, _, _)| vr.hide(id))?;

        match self.showing {
            Some(n) => vr.hide(&format!("count.{n}")),
            None => Ok(()),
        }
    }
}

/// A request to the VR thread, with where its answer goes.
enum Request {
    Connect(oneshot::Sender<()>),
    Disconnect(oneshot::Sender<()>),
    Test(VrTest, oneshot::Sender<()>),
    Play(Box<PlayRequest>, oneshot::Sender<()>),
    StopShow(oneshot::Sender<()>),
    Preview(Option<GazeSource>, oneshot::Sender<()>),
    ShowCheck(Box<[Option<GazeCheck>; 2]>, f32, oneshot::Sender<()>),
    Stop,
}

/// What [`VrService::play`] asks for.
struct PlayRequest {
    show: Show,
    start: Instant,
    backdrop: bool,
    intro: Option<Intro>,
    captions: Vec<Caption>,
}

/// The SteamVR connection and its thread.
pub struct VrService {
    requests: Sender<Request>,
    status: Arc<Mutex<VrStatus>>,
    thread: Mutex<Option<JoinHandle<()>>>,
}

impl Default for VrService {
    fn default() -> Self {
        Self::new(None)
    }
}

impl VrService {
    /// Starts the thread, idle until asked to connect. Its diagnostics go to the file
    /// `log`, if given.
    pub fn new(log: Option<PathBuf>) -> Self {
        let (requests, received) = mpsc::channel();
        let status = Arc::new(Mutex::new(VrStatus::default()));

        let shared = status.clone();
        let thread = std::thread::Builder::new()
            .name("vr".to_owned())
            .spawn(move || Worker::new(shared, VrLog::open(log.as_deref())).run(received))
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
    /// backdrop or over the scene. An `intro` shows until `start`, with the seconds
    /// left counted down, and `captions` under the dot while it plays. Fails when not
    /// connected or the overlays can't be set up.
    pub async fn play(
        &self,
        show: Show,
        start: Instant,
        backdrop: bool,
        intro: Option<Intro>,
        captions: Vec<Caption>,
    ) -> Result<(), String> {
        let request = PlayRequest {
            show,
            start,
            backdrop,
            intro,
            captions,
        };
        let status = self
            .ask(|done| Request::Play(Box::new(request), done))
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

    /// Turns the preview on with where it reads the gaze, or off with `None`. It
    /// replaces the test and any show.
    pub async fn preview(&self, source: Option<GazeSource>) -> VrStatus {
        self.ask(|done| Request::Preview(source, done)).await
    }

    /// Shows each eye's (left, right) check result for a few seconds: the check dots,
    /// where the gaze landed and the median miss. `full_scale` is the gaze full scale
    /// in degrees.
    pub async fn show_check(
        &self,
        checks: [Option<GazeCheck>; 2],
        full_scale: f32,
    ) -> Result<(), String> {
        let status = self
            .ask(|done| Request::ShowCheck(Box::new(checks), full_scale, done))
            .await;

        match (status.connected, status.error) {
            (false, _) => Err("SteamVR isn't connected".to_owned()),
            (true, Some(error)) => Err(error),
            (true, None) => Ok(()),
        }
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

    /// The preview's gaze while it is on.
    preview: Option<GazeSource>,

    /// When a check's result is taken down, while one shows.
    check_until: Option<Instant>,

    /// Whether to connect by itself whenever SteamVR runs, and when to look next.
    auto_connect: bool,
    next_check: Instant,

    log: VrLog,
    outage: Outage,

    /// When the overlay calls were last summed up, and a slow turn last logged.
    last_stats: Instant,
    last_slow_turn: Option<Instant>,
}

impl Worker {
    fn new(status: Arc<Mutex<VrStatus>>, log: VrLog) -> Self {
        Self {
            status,
            vr: None,
            test: VrTest::Off,
            playing: None,
            last_eye_check: Instant::now(),
            preview: None,
            check_until: None,
            auto_connect: true,
            next_check: Instant::now(),
            log,
            outage: Outage::default(),
            last_stats: Instant::now(),
            last_slow_turn: None,
        }
    }

    /// Handles requests until told to stop or the service is gone.
    fn run(mut self, requests: Receiver<Request>) {
        loop {
            // Idle, the thread only waits; connected, it wakes to poll and draw too.
            let request = if self.vr.is_some() {
                let wait = if self.playing.is_some() || self.preview.is_some() {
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

            let started = Instant::now();
            let was_connected = self.vr.is_some();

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
                Some(Request::Play(request, done)) => {
                    self.play(*request);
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
                Some(Request::Preview(source, done)) => {
                    self.set_preview(source);
                    let _ = done.send(());
                }
                Some(Request::ShowCheck(checks, full_scale, done)) => {
                    self.show_check(&checks, full_scale);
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

            // Connecting takes long by itself, so only a turn connected throughout counts.
            if was_connected {
                self.log_turn(started.elapsed());
            }

            if self.shows_nothing() {
                self.make_room(IDLE_UPLOADS);
            }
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
                self.log.warn(&error.to_string());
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
                    self.log.warn(&message);
                    self.update(|status| status.error = Some(message));
                }
            }
        }
    }

    fn connected(&mut self, vr: Vr) {
        let ipd_mm = vr.eye_distance() * 1000.0;
        let eyes = vr.eye_positions();

        self.log
            .info(&format!("connected to SteamVR, eyes {ipd_mm:.1} mm apart"));
        self.vr = Some(vr);
        self.last_stats = Instant::now();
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

    /// Whether nothing is in the headset or about to be.
    fn shows_nothing(&self) -> bool {
        self.test == VrTest::Off
            && self.playing.is_none()
            && self.preview.is_none()
            && self.check_until.is_none()
    }

    /// Connects again when fewer than `needed` uploads are left. Every overlay goes, so
    /// call it only before setting something up.
    fn make_room(&mut self, needed: u32) {
        let Some(left) = self.vr.as_ref().map(Vr::uploads_left) else {
            return;
        };
        if left >= needed {
            return;
        }

        self.log_stats();
        let started = Instant::now();

        // The old connection goes first: there is one per process.
        self.vr = None;

        match Vr::connect_if_running() {
            Ok(Some(vr)) => {
                let ipd_mm = vr.eye_distance() * 1000.0;
                let eyes = vr.eye_positions();

                self.vr = Some(vr);
                self.last_stats = Instant::now();
                self.last_eye_check = Instant::now();
                self.update(|status| {
                    status.ipd_mm = Some(ipd_mm);
                    status.eyes = Some(eyes);
                });
                self.log.info(&format!(
                    "connected again in {} ms, with {left} uploads left before",
                    started.elapsed().as_millis()
                ));
            }
            Ok(None) => {
                self.log.info("SteamVR was gone when connecting again");
                self.next_check = Instant::now() + AUTO_CONNECT_AFTER_QUIT;
                self.disconnect(None);
            }
            Err(error) => {
                self.log.warn(&format!("cannot connect again: {error}"));
                self.next_check = Instant::now() + AUTO_CONNECT_INTERVAL;
                self.disconnect(Some(error.to_string()));
            }
        }
    }

    fn set_auto_connect(&mut self, on: bool) {
        self.auto_connect = on;
        self.next_check = Instant::now() + AUTO_CONNECT_INTERVAL;
        self.update(|status| status.auto_connect = on);
    }

    /// Drops the connection, keeping `error` for the UI.
    fn disconnect(&mut self, error: Option<String>) {
        if self.vr.is_some() {
            if let Some(line) = self
                .outage
                .end(Instant::now(), "disconnected while failing,")
            {
                self.log.warn(&line);
            }
            self.log_stats();
            self.vr = None;
            self.log.info("disconnected from SteamVR");
        }

        self.test = VrTest::Off;
        self.playing = None;
        self.preview = None;
        self.check_until = None;
        self.update(|status| {
            status.connected = false;
            status.ipd_mm = None;
            status.eyes = None;
            status.test = VrTest::Off;
            status.preview = false;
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
                self.log.info("SteamVR is closing");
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
        self.stop_all();
        if test != VrTest::Off {
            self.make_room(SETUP_UPLOADS);
        }
        self.test = test;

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
                        intro: None,
                        captions: None,
                    });
                })
            }
        };

        let error = self.set_up(&format!("test {test:?}"), result);
        if error.is_some() {
            self.test = VrTest::Off;
        }

        let test = self.test;
        self.update(|status| {
            status.test = test;
            status.error = error;
        });

        self.draw();
    }

    /// Starts a calibration's show at its start, after its intro, in place of the test.
    fn play(&mut self, request: PlayRequest) {
        self.stop_all();
        self.make_room(SETUP_UPLOADS);

        let Some(vr) = &mut self.vr else {
            return;
        };

        let PlayRequest {
            show,
            start,
            backdrop,
            intro,
            captions,
        } = request;
        let look = show.look();
        let seconds = start
            .saturating_duration_since(Instant::now())
            .as_secs_f32()
            .ceil() as u32;
        let result = vr
            .hide_all()
            .and_then(|()| Self::set_stage(vr, &look, backdrop))
            .and_then(|()| {
                intro
                    .map(|intro| IntroOverlays::load(vr, &intro, seconds))
                    .transpose()
            })
            .and_then(|intro| {
                let captions = (!captions.is_empty())
                    .then(|| CaptionOverlays::load(vr, &captions))
                    .transpose()?;

                Ok((intro, captions))
            });

        let what = if backdrop {
            "show on the backdrop"
        } else {
            "show over the scene"
        };
        let result = result.map(|(intro, captions)| {
            self.playing = Some(Playing {
                show,
                start,
                looping: false,
                intro,
                captions,
            });
        });

        let error = self.set_up(what, result);
        self.update(|status| status.error = error);
        self.draw();
    }

    /// Forgets the test, the show, the preview and a check's result, without taking
    /// their overlays down; whatever comes next does that.
    fn stop_all(&mut self) {
        if let Some(line) = self.outage.end(Instant::now(), "stopped while failing,") {
            self.log.warn(&line);
        }

        self.test = VrTest::Off;
        self.playing = None;
        self.preview = None;
        self.check_until = None;
        self.update(|status| {
            status.test = VrTest::Off;
            status.preview = false;
        });
    }

    /// Turns the preview on (`Some`) or off: the grid's markers stay put and each
    /// eye's dot follows its gaze, drawn every frame.
    fn set_preview(&mut self, source: Option<GazeSource>) {
        self.stop_all();
        if source.is_some() {
            self.make_room(SETUP_UPLOADS);
        }

        let Some(vr) = &mut self.vr else {
            return;
        };

        let on = source.is_some();
        let result = vr.hide_all().and_then(|()| {
            if !on {
                return Ok(());
            }

            vr.show_backdrop(BACKDROP_COLOR)?;
            let marker = marker_image();

            GRID.iter().enumerate().try_for_each(|(i, &(yaw, pitch))| {
                vr.show_image(
                    &format!("mark.{i}"),
                    &marker,
                    Angles::new(yaw, pitch),
                    MARKER_DEG,
                )
            })
        });

        if result.is_ok() {
            self.preview = source;
        }

        let error = self.set_up(if on { "preview" } else { "preview off" }, result);
        self.update(|status| {
            status.preview = on && error.is_none();
            status.error = error;
        });
        self.draw();
    }

    /// Shows a check's result: a marker on each check dot, each eye's dots where its
    /// gaze landed, and each eye's median miss above. It is taken down after
    /// [`CHECK_RESULT_TIME`].
    fn show_check(&mut self, checks: &[Option<GazeCheck>; 2], full_scale: f32) {
        self.stop_all();
        self.make_room(SETUP_UPLOADS);

        let Some(vr) = &mut self.vr else {
            return;
        };

        let eyes = vr.eye_positions();
        let result = (|| {
            vr.hide_all()?;
            vr.show_backdrop(BACKDROP_COLOR)?;

            // The dots were shown to both eyes, so either eye's targets place them.
            let marker = marker_image();
            let targets: Vec<Angles> = checks
                .iter()
                .zip(eyes)
                .find_map(|(check, eye)| {
                    check.as_ref().map(|check| {
                        check
                            .dots
                            .iter()
                            .map(|dot| seen_at(eye, dot.target, full_scale))
                            .collect()
                    })
                })
                .unwrap_or_default();

            for (i, &target) in targets.iter().enumerate() {
                vr.show_image(&format!("mark.{i}"), &marker, target, MARKER_DEG)?;
            }

            let mut spans = Vec::new();
            for (index, (check, eye)) in checks.iter().zip(eyes).enumerate() {
                let Some(check) = check else {
                    continue;
                };
                let (side, letter) = [("left", "L"), ("right", "R")][index];

                for (i, dot) in check.dots.iter().enumerate() {
                    let at = seen_at(eye, dot.got, full_scale);

                    vr.show_dot(&format!("{side}.{i}"), at, GAZE_DOT_DEG, EYE_COLORS[index])?;
                }

                if !spans.is_empty() {
                    spans.push(("   ".to_owned(), TRAIL_COLOR));
                }
                spans.push((
                    format!("{letter} {:.1}°", check.median_deg),
                    EYE_COLORS[index],
                ));
            }

            let spans: Vec<(&str, [u8; 3])> = spans
                .iter()
                .map(|(text, color)| (text.as_str(), *color))
                .collect();
            let chars = spans.iter().map(|(text, _)| text.chars().count()).sum();
            let width = image::text_width_px(chars) as f32 * TEXT_PIXEL_DEG;

            vr.show_image(
                "text",
                &image::text(&spans),
                Angles::new(0.0, TEXT_PITCH_DEG),
                width,
            )
        })();

        if result.is_ok() {
            self.check_until = Some(Instant::now() + CHECK_RESULT_TIME);
        }

        let error = self.set_up("check result", result);
        self.update(|status| status.error = error);
    }

    /// Moves each eye's preview dot to its gaze, or hides it while that eye isn't
    /// tracked.
    fn draw_preview(&mut self) {
        let (Some(vr), Some(source)) = (&mut self.vr, &self.preview) else {
            return;
        };

        let (gaze, full_scale) = source();
        let eyes = vr.eye_positions();
        let results = [0, 1].map(|index| {
            let id = ["gaze.left", "gaze.right"][index];

            match gaze[index] {
                Some(value) => {
                    let at = seen_at(eyes[index], value, full_scale);

                    vr.show_dot(id, at, GAZE_DOT_DEG, EYE_COLORS[index])
                }
                None => vr.hide(id),
            }
        });

        self.drawn(results);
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
        if self.preview.is_some() {
            self.draw_preview();
            return;
        }

        if let (Some(vr), Some(until)) = (&mut self.vr, self.check_until)
            && Instant::now() >= until
        {
            self.check_until = None;

            if let Err(error) = vr.hide_all() {
                self.drawn([Err(error)]);
            }
        }

        let (Some(vr), Some(playing)) = (&mut self.vr, &mut self.playing) else {
            return;
        };

        let duration = playing.show.duration_s();
        let now = Instant::now();

        // Until the show starts its intro shows, without the dot; then it goes.
        if let Some(intro) = &mut playing.intro {
            let result = if now < playing.start {
                let left = playing.start.duration_since(now).as_secs_f32().ceil() as u32;

                intro.show(vr, left)
            } else {
                let hidden = intro.hide(vr);
                playing.intro = None;

                hidden
            };

            if let Err(error) = result {
                self.drawn([Err(error)]);
                return;
            }
            if now < playing.start {
                return;
            }
        }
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

            if let Some(line) = self.outage.end(now, "the show ended while failing,") {
                self.log.warn(&line);
            }
            if let Err(error) = vr.hide_all() {
                self.drawn([Err(error)]);
            }

            return;
        }

        let caption = playing
            .captions
            .as_mut()
            .map_or(Ok(()), |captions| captions.show(vr, t));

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
            caption,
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

        self.drawn(results);
    }

    /// Finishes setting up `what`: logs how it went and what it took, and takes down what
    /// a failed one already showed, above all the backdrop, which would leave the wearer
    /// in the dark. Returns the error for the status.
    fn set_up(&mut self, what: &str, result: Result<(), VrError>) -> Option<String> {
        let error = result.err().map(|error| error.to_string());
        let load = self.load();

        match &error {
            Some(error) => {
                self.log
                    .warn(&format!("{what} failed to set up: {error}; {load}"));

                if let Some(Err(error)) = self.vr.as_mut().map(Vr::hide_all) {
                    self.log.warn(&format!("cannot take it down: {error}"));
                }
            }
            None => self.log.info(&format!("{what} set up; {load}")),
        }

        error
    }

    /// Takes in a frame's results: the first error shows in the status, where it stays
    /// (clearing it on the next good frame would hide it), and the log follows how long
    /// drawing fails.
    fn drawn<const N: usize>(&mut self, results: [Result<(), VrError>; N]) {
        let errors: Vec<String> = results
            .into_iter()
            .filter_map(|result| result.err().map(|error| error.to_string()))
            .collect();
        let now = Instant::now();

        if errors.is_empty() {
            if let Some(line) = self.outage.end(now, "drawing works again") {
                self.log.info(&line);
            }
            return;
        }

        if let Some(line) = self.outage.failed(now, &errors.join("; ")) {
            let load = self.load();

            self.log.warn(&format!("{line}; {load}"));
        }
        self.update(|status| status.error = errors.into_iter().next());
    }

    /// How busy the overlays are, for a log line.
    fn load(&self) -> String {
        match &self.vr {
            Some(vr) => format!(
                "{} overlays, {} uploads left",
                vr.overlay_count(),
                vr.uploads_left()
            ),
            None => "not connected".to_owned(),
        }
    }

    /// Logs a turn of the loop (a request and a frame) that took too long, and sums the
    /// overlay calls up now and then.
    fn log_turn(&mut self, took: Duration) {
        if took >= SLOW_TURN
            && self
                .last_slow_turn
                .is_none_or(|last| last.elapsed() >= SLOW_TURN_REPEAT)
        {
            self.last_slow_turn = Some(Instant::now());
            self.log.warn(&format!(
                "the VR thread was held up for {} ms",
                took.as_millis()
            ));
            self.log_stats();
        }

        if self.last_stats.elapsed() >= STATS_INTERVAL {
            self.log_stats();
        }
    }

    /// Logs the overlay calls since the last time, if there were any.
    fn log_stats(&mut self) {
        let Some(vr) = &self.vr else {
            return;
        };
        let stats = vr.take_stats();
        let span = self.last_stats.elapsed().as_secs_f32();

        self.last_stats = Instant::now();
        if let Some((name, slowest)) = stats.slowest {
            self.log.info(&format!(
                "in {span:.0} s: {} overlay calls, {} uploads, {} failed, slowest {name} {:.1} ms",
                stats.calls,
                stats.uploads,
                stats.failures,
                slowest.as_secs_f32() * 1000.0
            ));
        }
    }

    fn update(&self, change: impl FnOnce(&mut VrStatus)) {
        change(&mut lock(&self.status));
    }
}

/// A target marker's image: a ring with the ring's rim at [`MARKER_DEG`].
fn marker_image() -> image::Image {
    image::ring(image::ring_rim_px(RING_RIM_DEG / MARKER_DEG), TRAIL_COLOR)
}

/// Where the head sees what the eye at `eye` looks at with gaze `gaze`, in output
/// units of the full scale `full_scale` degrees, on a dot's distance.
fn seen_at(eye: [f32; 3], gaze: [f32; 2], full_scale: f32) -> Angles {
    let angles = Angles::new(gaze[0] * full_scale, gaze[1] * full_scale);

    geometry::seen_from(eye, angles, DISTANCE_M)
}
