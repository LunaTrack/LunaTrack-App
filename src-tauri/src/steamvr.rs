//! The SteamVR connection, kept on a thread of its own.
//!
//! OpenVR's interfaces belong to the thread that connected, so one thread owns
//! the [`Vr`] and the commands send it requests. While connected it also polls
//! the runtime's events, so a SteamVR that closes is let go of promptly.
//!
//! Besides the developer test, the thread plays the calibration's shows: a
//! choreography of dot, ring and trail, started at a given moment so the calibration
//! job that collects the samples runs on the same clock. A guided show follows its job
//! instead ([`Guide`]): before each step a card says what to do until the user pulls a
//! controller's trigger, or confirms in the app, and then the step's choreography runs.
//! The thread also shows a check's result for a few seconds, and the preview: the dot
//! grid with each eye's live gaze over it.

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
use crate::vr_text::{CardText, FADE_OUT, MAX_CARD_LINES, Row, Text, Texts, stack};

/// How often a connected thread polls SteamVR's events.
const POLL_INTERVAL: Duration = Duration::from_millis(50);

/// How often an animating thread draws: about the rate of a 90 Hz headset.
const FRAME_INTERVAL: Duration = Duration::from_millis(11);

/// How often a disconnected thread checks whether SteamVR is running, to connect.
const AUTO_CONNECT_INTERVAL: Duration = Duration::from_secs(3);

/// How long after SteamVR closes the thread waits before checking again, so it
/// doesn't catch a SteamVR still on its way out (and start it again).
const AUTO_CONNECT_AFTER_QUIT: Duration = Duration::from_secs(10);

/// The most images one set-up uploads: the gaze calibration's on a new connection, which
/// are the backdrop, 11 rings, dot and trail, four full cards and the prompt.
const SETUP_UPLOADS: u32 = 14 + 4 * (1 + MAX_CARD_LINES as u32) + 1;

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

/// Where a check's result sits, one row per eye.
const RESULT_PITCH_DEG: f32 = 24.0;

/// A guided step's card, around the middle of the view: the title in `--star`, the lines
/// below it in `--moon`, and the prompt, a filled `--star` button. The gaps are between
/// the pictures, which leave some room around their letters.
const CARD_PITCH_DEG: f32 = 0.0;
const CARD_LINES_GAP_DEG: f32 = 1.0;
const CARD_PROMPT_GAP_DEG: f32 = 2.0;

/// Where a step's title goes on showing under the dot, and how much smaller than on
/// the card.
const CAPTION_PITCH_DEG: f32 = -6.0;
const CAPTION_SCALE: f32 = 0.7;

/// The overlay id of the prompt all cards share.
const PROMPT: &str = "prompt";

/// One step of a guided show.
#[derive(Debug, Clone, PartialEq)]
pub struct GuideStep {
    /// What the card says before the step.
    pub text: CardText,

    /// What plays once the step begins.
    pub show: Show,

    /// Whether the card's title stays under the dot during the step.
    pub caption: bool,
}

/// Where the job a guided show follows is.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GuideAt {
    /// The current step, counted from 0.
    pub index: usize,

    /// When it began, or `None` while the user reads its card.
    pub started: Option<Instant>,
}

/// The job a guided show follows. The VR thread asks every frame, so the headset can't
/// disagree with the job about which step runs, whoever confirmed it.
pub trait Guide: Send + Sync {
    /// Where the job is, or `None` once it is over.
    fn at(&self) -> Option<GuideAt>;

    /// The user pulled a trigger at the card showing.
    fn confirm(&self);

    /// The headset can't show the rest, so the job has no use going on.
    fn lost(&self);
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
        }
    }

    fn duration_s(&self) -> f32 {
        match self {
            Self::Dots(sequence) => sequence.duration_s(),
            Self::Sweep(sweep) => sweep.duration_s,
        }
    }

    /// The dot's size, and the ring it starts with.
    fn look(&self) -> Look {
        match self {
            Self::Dots(sequence) => sequence.look,
            Self::Sweep(_) => Look::default(),
        }
    }

    /// Draws the show `t` seconds in. Each part draws even when another failed.
    fn draw(&self, vr: &mut Vr, t: f32) -> [Result<(), VrError>; 3] {
        let frame = self.frame(t);
        let dot_deg = self.look().dot_deg;

        // A finished show holds its last dot without a trail.
        let tail = if frame.phase == Phase::Done {
            frame.at
        } else {
            frame.tail
        };
        let ring = match frame.ring_deg {
            Some(size) => vr.show_ring(RING, frame.at, size, RING_RIM_DEG, RING_COLOR),
            None => vr.hide(RING),
        };

        [
            vr.show_dot(DOT, frame.at, dot_deg, DOT_COLOR),
            ring,
            vr.show_trail(
                TRAIL,
                tail,
                frame.at,
                TRAIL_WIDTH_SHARE * dot_deg,
                TRAIL_COLOR,
                TRAIL_ALPHA,
            ),
        ]
    }
}

/// A show being played against the clock.
struct Playing {
    show: Show,

    /// When its time 0 is.
    start: Instant,

    /// The test loops; a calibration's show ends.
    looping: bool,
}

/// Draws the texts that change at `now`.
fn draw_texts(vr: &mut Vr, texts: &mut Texts, now: Instant) -> Result<(), VrError> {
    texts.draw(now, |row, alpha| match alpha {
        Some(alpha) => {
            let at = Angles::new(0.0, row.pitch_deg);

            vr.place_image(&row.id, at, row.width_deg, alpha)
        }
        None => vr.hide(&row.id),
    })
}

/// What a guided show has in the headset.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Scene {
    /// The card of a step.
    Card(usize),

    /// A step's show.
    Step(usize),

    /// Nothing but the backdrop: the job is over.
    Over,
}

/// A step of a guided show, set up.
struct GuidedStep {
    /// The title, the lines and the prompt.
    card: Vec<Row>,

    show: Show,

    /// The title again, under the dot, for a step that keeps it.
    caption: Option<Row>,
}

/// A guided show being played.
struct Guided {
    guide: Arc<dyn Guide>,
    steps: Vec<GuidedStep>,

    /// What is up now, once anything is.
    scene: Option<Scene>,

    /// The cards and captions on their way in and out.
    texts: Texts,

    /// When the last step's dot began to fade, while it does.
    dot_leaving: Option<Instant>,

    /// Whether a trigger was pulled at the last look, so one pull counts once.
    trigger: bool,

    /// When the job was first seen to be over.
    over: Option<Instant>,
}

impl Guided {
    /// Loads, without showing, the text overlays of `steps` and the `prompt`.
    fn load(
        vr: &mut Vr,
        steps: Vec<GuideStep>,
        prompt: &Text,
        guide: Arc<dyn Guide>,
    ) -> Result<Self, VrError> {
        vr.load_image(PROMPT, &prompt.image(DOT_COLOR))?;

        let mut loaded = Vec::with_capacity(steps.len());
        for (
            index,
            GuideStep {
                text,
                show,
                caption,
            },
        ) in steps.into_iter().enumerate()
        {
            let mut rows = Vec::with_capacity(text.lines.len() + 2);

            for (row, line) in std::iter::once(&text.title).chain(&text.lines).enumerate() {
                let id = format!("card.{index}.{row}");
                let color = if row == 0 { DOT_COLOR } else { RING_COLOR };
                let gap = if row == 1 { CARD_LINES_GAP_DEG } else { 0.0 };

                vr.load_image(&id, &line.image(color))?;
                rows.push((id, line, gap));
            }
            rows.push((PROMPT.to_owned(), prompt, CARD_PROMPT_GAP_DEG));

            let heights: Vec<(f32, f32)> = rows
                .iter()
                .map(|(_, text, gap)| (text.height_deg(), *gap))
                .collect();
            let card: Vec<Row> = rows
                .into_iter()
                .zip(stack(&heights, CARD_PITCH_DEG))
                .map(|((id, text, _), pitch_deg)| Row {
                    id,
                    pitch_deg,
                    width_deg: text.width_deg(),
                })
                .collect();

            // An overlay of its own, since the card's title still fades out elsewhere when
            // the caption comes in.
            let caption = if caption {
                let id = format!("caption.{index}");
                vr.load_image(&id, &text.title.image(DOT_COLOR))?;

                Some(Row {
                    id,
                    pitch_deg: CAPTION_PITCH_DEG,
                    width_deg: text.title.width_deg() * CAPTION_SCALE,
                })
            } else {
                None
            };

            loaded.push(GuidedStep {
                card,
                show,
                caption,
            });
        }

        Ok(Self {
            guide,
            steps: loaded,
            scene: None,
            texts: Texts::default(),
            dot_leaving: None,

            // A trigger already pulled doesn't confirm the first card.
            trigger: true,
            over: None,
        })
    }

    /// Changes what is up to `scene`, whose texts come in once the last ones have gone;
    /// nothing when it is up already.
    fn set_scene(&mut self, scene: Scene, now: Instant) {
        if self.scene == Some(scene) {
            return;
        }

        let rows = match scene {
            Scene::Card(index) => self.steps[index].card.as_slice(),
            Scene::Step(index) => self.steps[index].caption.as_slice(),
            Scene::Over => &[],
        };
        let wait = if self.scene.is_some() {
            FADE_OUT
        } else {
            Duration::ZERO
        };
        self.texts.change(rows, now, wait);

        // A step draws its dot itself; anywhere else the last one's goes.
        self.dot_leaving = match scene {
            Scene::Step(_) => None,
            Scene::Card(_) | Scene::Over => Some(now),
        };
        self.scene = Some(scene);
    }

    /// Draws what is on its way at `now`: the texts, and a finished step's dot, which
    /// fades with its ring as the texts do.
    fn draw_changes(&mut self, vr: &mut Vr, now: Instant) -> [Result<(), VrError>; 2] {
        let texts = draw_texts(vr, &mut self.texts, now);

        let dot = match self.dot_leaving {
            Some(since) if now < since + FADE_OUT => {
                let left = 1.0 - (now - since).as_secs_f32() / FADE_OUT.as_secs_f32();

                vr.hide(TRAIL)
                    .and(vr.fade(DOT, left))
                    .and(vr.fade(RING, left))
            }
            Some(_) => {
                let hidden = vr.hide(DOT).and(vr.hide(RING));
                if hidden.is_ok() {
                    self.dot_leaving = None;
                }

                hidden
            }
            None => Ok(()),
        };

        [texts, dot]
    }
}

/// A request to the VR thread, with where its answer goes.
enum Request {
    Connect(oneshot::Sender<()>),
    Disconnect(oneshot::Sender<()>),
    Test(VrTest, oneshot::Sender<()>),
    Play(Box<PlayRequest>, oneshot::Sender<()>),
    Guide(Box<GuideRequest>, oneshot::Sender<()>),
    StopShow(oneshot::Sender<()>),
    Preview(Option<GazeSource>, oneshot::Sender<()>),
    ShowCheck(Box<CheckRequest>, oneshot::Sender<()>),
    Stop,
}

/// What [`VrService::play`] asks for.
struct PlayRequest {
    show: Show,
    start: Instant,
    backdrop: bool,
}

/// What [`VrService::guide`] asks for.
struct GuideRequest {
    steps: Vec<GuideStep>,
    prompt: Text,
    guide: Arc<dyn Guide>,
}

/// What [`VrService::show_check`] asks for.
struct CheckRequest {
    checks: [Option<GazeCheck>; 2],
    texts: [Option<Text>; 2],
    full_scale: f32,
}

/// A check's result while it shows.
struct CheckShown {
    /// Each eye's text, fading in.
    texts: Texts,

    /// When it is taken down.
    until: Instant,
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
    /// backdrop or over the scene. Fails when not connected or the overlays can't be
    /// set up.
    pub async fn play(&self, show: Show, start: Instant, backdrop: bool) -> Result<(), String> {
        let request = PlayRequest {
            show,
            start,
            backdrop,
        };

        self.ask_to_show(|done| Request::Play(Box::new(request), done))
            .await
    }

    /// Plays `steps` on the backdrop as `guide` goes through them, in place of the test:
    /// each step's card over `prompt` while it waits, then its show. Fails when not
    /// connected or the overlays can't be set up.
    pub async fn guide(
        &self,
        steps: Vec<GuideStep>,
        prompt: Text,
        guide: Arc<dyn Guide>,
    ) -> Result<(), String> {
        let request = GuideRequest {
            steps,
            prompt,
            guide,
        };

        self.ask_to_show(|done| Request::Guide(Box::new(request), done))
            .await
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
    /// where the gaze landed and, above them, that eye's text. `full_scale` is the gaze
    /// full scale in degrees.
    pub async fn show_check(
        &self,
        checks: [Option<GazeCheck>; 2],
        texts: [Option<Text>; 2],
        full_scale: f32,
    ) -> Result<(), String> {
        let request = CheckRequest {
            checks,
            texts,
            full_scale,
        };

        self.ask_to_show(|done| Request::ShowCheck(Box::new(request), done))
            .await
    }

    /// Disconnects and ends the thread, for app exit.
    pub fn shutdown(&self) {
        let _ = self.requests.send(Request::Stop);

        if let Some(thread) = lock(&self.thread).take() {
            let _ = thread.join();
        }
    }

    /// Like [`Self::ask`], for a request that shows something: fails when it doesn't.
    async fn ask_to_show(
        &self,
        request: impl FnOnce(oneshot::Sender<()>) -> Request,
    ) -> Result<(), String> {
        let status = self.ask(request).await;

        match (status.connected, status.error) {
            (false, _) => Err("SteamVR isn't connected".to_owned()),
            (true, Some(error)) => Err(error),
            (true, None) => Ok(()),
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
    guided: Option<Guided>,
    last_eye_check: Instant,

    /// The preview's gaze while it is on.
    preview: Option<GazeSource>,

    /// When a check's result is taken down, while one shows.
    check: Option<CheckShown>,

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
            guided: None,
            last_eye_check: Instant::now(),
            preview: None,
            check: None,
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
                let animating = self.playing.is_some()
                    || self.guided.is_some()
                    || self.preview.is_some()
                    || self
                        .check
                        .as_ref()
                        .is_some_and(|check| check.texts.moving());
                let wait = if animating {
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
                Some(Request::Guide(request, done)) => {
                    self.start_guided(*request);
                    let _ = done.send(());
                }
                Some(Request::StopShow(done)) => {
                    let a_show = self
                        .playing
                        .as_ref()
                        .is_some_and(|playing| !playing.looping);

                    if a_show || self.guided.is_some() {
                        self.start_test(VrTest::Off);
                    }
                    let _ = done.send(());
                }
                Some(Request::Preview(source, done)) => {
                    self.set_preview(source);
                    let _ = done.send(());
                }
                Some(Request::ShowCheck(request, done)) => {
                    self.show_check(&request);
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
            && self.guided.is_none()
            && self.preview.is_none()
            && self.check.is_none()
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
        self.end_guided();
        self.preview = None;
        self.check = None;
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

    /// Starts a calibration's show at its start, in place of the test.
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
        } = request;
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

        let what = if backdrop {
            "show on the backdrop"
        } else {
            "show over the scene"
        };
        let error = self.set_up(what, result);
        self.update(|status| status.error = error);
        self.draw();
    }

    /// Starts a guided show at the step its job is at, in place of the test.
    fn start_guided(&mut self, request: GuideRequest) {
        self.stop_all();
        self.make_room(SETUP_UPLOADS);

        let Some(vr) = &mut self.vr else {
            return;
        };

        let GuideRequest {
            steps,
            prompt,
            guide,
        } = request;

        // The rings are readied for the largest any step starts with.
        let look = steps
            .iter()
            .map(|step| step.show.look())
            .reduce(|a, b| Look {
                ring_start_deg: a.ring_start_deg.max(b.ring_start_deg),
                ..a
            })
            .unwrap_or_default();
        let result = vr
            .hide_all()
            .and_then(|()| Self::set_stage(vr, &look, true))
            .and_then(|()| Guided::load(vr, steps, &prompt, guide))
            .map(|guided| self.guided = Some(guided));

        let error = self.set_up("guided show", result);
        self.update(|status| status.error = error);
        self.draw();
    }

    /// Forgets the guided show, if any, and lets its job know. A job that is over
    /// already takes no note of it.
    fn end_guided(&mut self) {
        if let Some(guided) = self.guided.take() {
            guided.guide.lost();
        }
    }

    /// Forgets the test, the show, the preview and a check's result, without taking
    /// their overlays down; whatever comes next does that.
    fn stop_all(&mut self) {
        if let Some(line) = self.outage.end(Instant::now(), "stopped while failing,") {
            self.log.warn(&line);
        }

        self.test = VrTest::Off;
        self.playing = None;
        self.end_guided();
        self.preview = None;
        self.check = None;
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
    /// gaze landed, and each eye's text above, in its color. It is taken down after
    /// [`CHECK_RESULT_TIME`].
    fn show_check(&mut self, request: &CheckRequest) {
        let CheckRequest {
            checks,
            texts,
            full_scale,
        } = request;
        let full_scale = *full_scale;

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

            for (index, (check, eye)) in checks.iter().zip(eyes).enumerate() {
                let Some(check) = check else {
                    continue;
                };
                let side = ["left", "right"][index];

                for (i, dot) in check.dots.iter().enumerate() {
                    let at = seen_at(eye, dot.got, full_scale);

                    vr.show_dot(&format!("{side}.{i}"), at, GAZE_DOT_DEG, EYE_COLORS[index])?;
                }
            }

            let rows: Vec<(usize, &Text)> = texts
                .iter()
                .enumerate()
                .filter_map(|(index, text)| text.as_ref().map(|text| (index, text)))
                .collect();
            let heights: Vec<(f32, f32)> = rows
                .iter()
                .map(|(_, text)| (text.height_deg(), 0.0))
                .collect();

            let mut result = Vec::with_capacity(rows.len());
            for (&(index, text), pitch_deg) in rows.iter().zip(stack(&heights, RESULT_PITCH_DEG)) {
                let id = format!("result.{index}");
                vr.load_image(&id, &text.image(EYE_COLORS[index]))?;

                result.push(Row {
                    id,
                    pitch_deg,
                    width_deg: text.width_deg(),
                });
            }

            Ok(result)
        })();

        let result = result.map(|rows| {
            let now = Instant::now();
            let mut texts = Texts::default();
            texts.change(&rows, now, Duration::ZERO);

            self.check = Some(CheckShown {
                texts,
                until: now + CHECK_RESULT_TIME,
            });
        });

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

        if let (Some(vr), Some(check)) = (&mut self.vr, &mut self.check) {
            let now = Instant::now();

            let drawn = if now >= check.until {
                self.check = None;
                vr.hide_all()
            } else {
                draw_texts(vr, &mut check.texts, now)
            };
            if drawn.is_err() {
                self.drawn([drawn]);
            }
        }

        if self.guided.is_some() {
            self.draw_guided();
            return;
        }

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

            if let Some(line) = self.outage.end(now, "the show ended while failing,") {
                self.log.warn(&line);
            }
            if let Err(error) = vr.hide_all() {
                self.drawn([Err(error)]);
            }

            return;
        }

        let results = playing.show.draw(vr, t);

        self.drawn(results);
    }

    /// Draws where a guided show's job is: the card of the step it waits with, where a
    /// pulled trigger confirms it, or the running step's show. A moment after the job is
    /// over everything goes.
    fn draw_guided(&mut self) {
        let (Some(vr), Some(guided)) = (&mut self.vr, &mut self.guided) else {
            return;
        };
        let now = Instant::now();

        let Some(at) = guided.guide.at().filter(|at| at.index < guided.steps.len()) else {
            if now < *guided.over.get_or_insert(now) + SHOW_END_HOLD {
                guided.set_scene(Scene::Over, now);

                let changes = guided.draw_changes(vr, now);
                self.drawn(changes);

                return;
            }

            let hidden = vr.hide_all();
            self.guided = None;

            if let Some(line) = self.outage.end(now, "the show ended while failing,") {
                self.log.warn(&line);
            }
            if hidden.is_err() {
                self.drawn([hidden]);
            }

            return;
        };

        match at.started {
            None => {
                guided.set_scene(Scene::Card(at.index), now);

                let changes = guided.draw_changes(vr, now);
                let trigger = vr.trigger_pressed();

                if trigger && !guided.trigger {
                    guided.guide.confirm();
                }
                guided.trigger = trigger;

                self.drawn(changes);
            }
            Some(started) => {
                guided.set_scene(Scene::Step(at.index), now);

                let [texts, _] = guided.draw_changes(vr, now);
                let t = now.saturating_duration_since(started).as_secs_f32();
                let [dot, ring, trail] = guided.steps[at.index].show.draw(vr, t);

                // A trigger still pulled when the next card shows doesn't confirm it.
                guided.trigger = true;

                self.drawn([texts, dot, ring, trail]);
            }
        }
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
