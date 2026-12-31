//! Head-locked SteamVR overlays: dots and images at chosen angles from the eyes.
//!
//! The app talks to SteamVR through Valve's `openvr_api.dll`, loaded at run
//! time, as an overlay app: it draws nothing of its own and never takes the
//! headset from a game. Every overlay hangs off the HMD, so it stays at the same
//! angle however the head turns, which is what eye calibration needs.
//!
//! A [`Vr`] is the one connection. It is bound to the thread that made it:
//! OpenVR's interfaces are meant for one thread, so the app keeps it on a thread
//! of its own.

mod ffi;
pub mod geometry;
pub mod image;
pub mod sequence;

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::ffi::CString;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::marker::PhantomData;
use std::path::PathBuf;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

pub use ffi::Matrix34;
pub use geometry::Angles;
pub use image::Image;

use ffi::{Api, ControllerState, Event, Overlay, System};

/// How far away overlays hang, in meters. Far enough that the eyes barely
/// converge, near enough that the eye offset still shows (see [`Vr::eye_angles`]).
pub const DISTANCE_M: f32 = 2.0;

/// Why VR isn't there or a call failed.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum VrError {
    #[error("cannot load the OpenVR library: {0}")]
    Library(String),

    #[error("SteamVR is not installed")]
    NoRuntime,

    #[error("already connected to SteamVR")]
    AlreadyConnected,

    #[error("cannot connect to SteamVR: {0}")]
    Init(String),

    #[error("SteamVR overlay error: {0}")]
    Overlay(String),
}

/// What a check without connecting finds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Availability {
    /// The OpenVR library didn't load; VR can't work in this build.
    Unsupported(String),

    /// The library loaded, but SteamVR isn't installed.
    NoRuntime,

    /// SteamVR is installed. A headset may or may not be plugged in; OpenVR only
    /// guesses that without connecting.
    Installed { hmd_present: bool },
}

/// The folder holding the DLL, if a test or example chose one.
static LIBRARY_DIR: OnceLock<PathBuf> = OnceLock::new();

/// Loads the DLL from `dir` instead of the executable's folder, for tests and
/// examples, which run from where cargo puts them. Call it before anything
/// else here; later calls change nothing.
pub fn set_library_dir(dir: impl Into<PathBuf>) {
    let _ = LIBRARY_DIR.set(dir.into());
}

/// The process's one copy of the library, loaded on first use.
fn api() -> Result<&'static Api, VrError> {
    static API: OnceLock<Result<Api, String>> = OnceLock::new();

    API.get_or_init(|| {
        let dir = match LIBRARY_DIR.get() {
            Some(dir) => dir.clone(),
            None => std::env::current_exe()
                .map_err(|error| error.to_string())?
                .parent()
                .ok_or("the executable has no folder")?
                .to_path_buf(),
        };

        Api::load(&dir)
    })
    .as_ref()
    .map_err(|message| VrError::Library(message.clone()))
}

/// Checks for SteamVR without connecting, so without starting it.
pub fn availability() -> Availability {
    match api() {
        Err(error) => Availability::Unsupported(error.to_string()),

        // SAFETY: both only read the registry and the runtime path file.
        Ok(api) if unsafe { (api.is_runtime_installed)() } => Availability::Installed {
            hmd_present: unsafe { (api.is_hmd_present)() },
        },
        Ok(_) => Availability::NoRuntime,
    }
}

/// Set while a [`Vr`] exists: OpenVR has one connection per process.
static CONNECTED: AtomicBool = AtomicBool::new(false);

/// What [`Vr::poll`] found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    /// Still connected, nothing new.
    Running,

    /// The eye distance changed; [`Vr::eye_positions`] has the new one.
    EyesChanged,

    /// SteamVR is closing; drop the [`Vr`] now.
    Quit,
}

/// How far away each kind of overlay hangs, in meters.
///
/// SteamVR depth-tests overlays against each other, transparent pixels included.
/// Two overlays at the same distance but different directions are tilted against
/// each other and cut through each other, which cut a moving dot in half. So each
/// kind gets its own distance, the dot nearest, and keeps its angular size there.
mod depth {
    pub const DOT: f32 = super::DISTANCE_M;
    pub const TRAIL: f32 = DOT + 0.02;
    pub const RING: f32 = DOT + 0.04;
    pub const IMAGE: f32 = DOT + 0.1;
    pub const BACKDROP: f32 = 3.0;
}

/// How wide the backdrop is, in degrees. Wider than any headset's field of view,
/// so its edges never show.
const BACKDROP_WIDTH_DEG: f32 = 150.0;

/// The draw order of each kind of overlay: higher is drawn on top.
mod sort {
    pub const BACKDROP: u32 = 0;
    pub const IMAGE: u32 = 1;
    pub const RING: u32 = 2;
    pub const TRAIL: u32 = 3;
    pub const DOT: u32 = 4;
}

/// What an overlay's image is, so a call that only moves it doesn't upload it again.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Content {
    Dot([u8; 3]),
    Fill([u8; 3]),
    /// The color and the rim width in pixels of the ring image.
    Ring([u8; 3], u32),
    Trail([u8; 3]),
    /// The hash of the image's size and pixels.
    Image(u64),
}

impl Content {
    fn of(image: &Image) -> Self {
        let mut hasher = DefaultHasher::new();
        image.hash(&mut hasher);

        Self::Image(hasher.finish())
    }
}

/// One overlay we made, by its id.
struct Shown {
    handle: u64,
    content: Option<Content>,

    /// How opaque it is, so a dot drawn every frame doesn't set the same again.
    alpha: f32,
}

/// A trail shorter than this, in degrees, isn't drawn.
const MIN_TRAIL_DEG: f32 = 0.02;

/// Eye positions closer than this (meters) count as unchanged.
const EYE_EPSILON_M: f32 = 1e-4;

/// How many images SteamVR takes over one connection.
///
/// Its client library sets a memory block aside for each `SetOverlayRaw` and refuses
/// once 201 are out ("Refusing to create memory block because 201 blocks are already
/// outstanding" in `vrclient_<app>.txt`), with `VROverlayError_RequestFailed`. Measured
/// with SteamVR 2.19.7: the blocks never come back, whether the overlay is shown,
/// hidden, cleared or destroyed, and however slowly they are used. Only a new
/// connection starts over.
pub const UPLOADS_PER_CONNECTION: u32 = 201;

/// What the overlay calls did since the last [`Vr::take_stats`], for diagnosis.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CallStats {
    pub calls: u64,
    pub uploads: u64,
    pub failures: u64,

    /// The call that took longest, and how long.
    pub slowest: Option<(&'static str, Duration)>,
}

/// The connection to SteamVR and the overlays it holds.
pub struct Vr {
    api: &'static Api,
    system: System,
    overlay: Overlay,
    shown: HashMap<String, Shown>,

    /// For a ring id, the overlay of the rim width it shows now (see [`Self::show_ring`]).
    ring_variants: HashMap<String, String>,

    /// Where each eye sits in head space (left, right), in meters.
    eyes: [[f32; 3]; 2],

    stats: RefCell<CallStats>,

    /// See [`Self::uploads_left`].
    uploads_left: Cell<u32>,

    /// OpenVR's interfaces are for the thread that connected.
    _one_thread: PhantomData<*const ()>,
}

impl Vr {
    /// Connects as an overlay app. Starts SteamVR if it isn't running.
    pub fn connect() -> Result<Self, VrError> {
        let api = api()?;

        // SAFETY: reads the registry and the runtime path file only.
        if !unsafe { (api.is_runtime_installed)() } {
            return Err(VrError::NoRuntime);
        }

        if CONNECTED.swap(true, Ordering::SeqCst) {
            return Err(VrError::AlreadyConnected);
        }

        Self::start(api).inspect_err(|_| CONNECTED.store(false, Ordering::SeqCst))
    }

    /// Connects as an overlay app only when SteamVR is already running; `None` when
    /// it isn't, and then nothing is started.
    ///
    /// An overlay app's connect starts SteamVR, so a background connect, which
    /// fails without a running SteamVR, checks first and is let go of again.
    pub fn connect_if_running() -> Result<Option<Self>, VrError> {
        let api = api()?;

        // SAFETY: reads the registry and the runtime path file only.
        if !unsafe { (api.is_runtime_installed)() } {
            return Ok(None);
        }

        if CONNECTED.swap(true, Ordering::SeqCst) {
            return Err(VrError::AlreadyConnected);
        }

        let mut error = ffi::NO_ERROR;

        // SAFETY: as in `start`; a background app never starts the runtime.
        unsafe { (api.init)(&mut error, ffi::APPLICATION_BACKGROUND, std::ptr::null()) };
        if error != ffi::NO_ERROR {
            CONNECTED.store(false, Ordering::SeqCst);

            return Ok(None);
        }

        // SAFETY: the background init above succeeded.
        unsafe { (api.shutdown)() };

        Self::start(api)
            .map(Some)
            .inspect_err(|_| CONNECTED.store(false, Ordering::SeqCst))
    }

    /// The part of [`Self::connect`] after the checks.
    fn start(api: &'static Api) -> Result<Self, VrError> {
        let mut error = ffi::NO_ERROR;

        // SAFETY: a place for the error and no startup info, as `VR_Init` passes.
        unsafe { (api.init)(&mut error, ffi::APPLICATION_OVERLAY, std::ptr::null()) };
        if error != ffi::NO_ERROR {
            return Err(VrError::Init(api.init_error_message(error)));
        }

        // From here on a failure must shut the runtime down again.
        let tables = (|| {
            let system = api
                .table(ffi::SYSTEM_TABLE)
                .map_err(|error| VrError::Init(api.init_error_message(error)))?;
            let overlay = api
                .table(ffi::OVERLAY_TABLE)
                .map_err(|error| VrError::Init(api.init_error_message(error)))?;

            // SAFETY: the tables of exactly these versions.
            unsafe { Ok((System::new(system), Overlay::new(overlay))) }
        })();

        let (system, overlay) = match tables {
            Ok((Ok(system), Ok(overlay))) => (system, overlay),
            Ok((Err(message), _) | (_, Err(message))) => {
                // SAFETY: init succeeded above.
                unsafe { (api.shutdown)() };
                return Err(VrError::Init(message));
            }
            Err(error) => {
                // SAFETY: init succeeded above.
                unsafe { (api.shutdown)() };
                return Err(error);
            }
        };

        let [major, minor, build] = ffi::SDK_VERSION;

        // SAFETY: an entry of a live table. The SDK version only informs the
        // runtime, and its result changes nothing for an overlay app.
        let _ = unsafe { (system.set_sdk_version)(major, minor, build) };

        let mut vr = Self {
            api,
            system,
            overlay,
            shown: HashMap::new(),
            ring_variants: HashMap::new(),
            eyes: [[0.0; 3]; 2],
            stats: RefCell::default(),
            uploads_left: Cell::new(UPLOADS_PER_CONNECTION),
            _one_thread: PhantomData,
        };
        vr.refresh_eyes();

        Ok(vr)
    }

    /// Where the left and right eye sit in head space, in meters.
    pub fn eye_positions(&self) -> [[f32; 3]; 2] {
        self.eyes
    }

    /// The distance between the eyes, in meters.
    pub fn eye_distance(&self) -> f32 {
        let [left, right] = self.eyes;

        (0..3)
            .map(|k| (right[k] - left[k]).powi(2))
            .sum::<f32>()
            .sqrt()
    }

    /// Reads the eye positions again; true when they moved.
    ///
    /// SteamVR announces a new eye distance with an event, which [`Self::poll`]
    /// handles, but not every headset driver sends it, so call this now and then too.
    pub fn refresh_eyes(&mut self) -> bool {
        // SAFETY: an entry of a live table.
        let eyes = [0, 1].map(|eye| geometry::position(&unsafe { (self.system.eye_to_head)(eye) }));
        let moved = eyes
            .iter()
            .flatten()
            .zip(self.eyes.iter().flatten())
            .any(|(new, old)| (new - old).abs() > EYE_EPSILON_M);

        self.eyes = eyes;
        moved
    }

    /// The angles each eye (left, right) sees a dot at `at` from the head under.
    pub fn eye_angles(&self, at: Angles) -> [Angles; 2] {
        let target = geometry::point(at, DISTANCE_M);

        self.eyes.map(|eye| geometry::angles_from(eye, target))
    }

    /// What the overlay calls did since this was last asked.
    pub fn take_stats(&self) -> CallStats {
        self.stats.take()
    }

    /// How many more images this connection takes, of [`UPLOADS_PER_CONNECTION`]; none
    /// once SteamVR refused one. Near the end, drop the [`Vr`] and connect again.
    pub fn uploads_left(&self) -> u32 {
        self.uploads_left.get()
    }

    /// How many overlays exist now.
    pub fn overlay_count(&self) -> usize {
        self.shown.len()
    }

    /// Whether the headset is connected right now.
    pub fn hmd_connected(&self) -> bool {
        // SAFETY: an entry of a live table.
        unsafe { (self.system.is_connected)(ffi::HMD) }
    }

    /// Whether the trigger of any controller is pulled right now.
    ///
    /// The game under the overlays sees the pull too: an overlay app can't keep it.
    pub fn trigger_pressed(&self) -> bool {
        let size = size_of::<ControllerState>() as u32;

        (0..ffi::MAX_DEVICES).any(|device| {
            let mut state = ControllerState::default();

            // SAFETY: entries of a live table, with a buffer of the size it is told. A
            // slot without a device has another class.
            unsafe {
                (self.system.device_class)(device) == ffi::CLASS_CONTROLLER
                    && (self.system.controller_state)(device, &mut state, size)
                    && state.buttons_pressed & ffi::TRIGGER_MASK != 0
            }
        })
    }

    /// Handles the runtime's events. Call it often, at least a few times a second.
    pub fn poll(&mut self) -> Status {
        let mut event = Event::default();
        let size = size_of::<Event>() as u32;
        let mut status = Status::Running;

        // SAFETY: an entry of a live table, with a buffer of the size it is told.
        while unsafe { (self.system.poll_next_event)(&mut event, size) } {
            match event.event_type {
                ffi::EVENT_QUIT => {
                    // SAFETY: as above. SteamVR waits for this before it closes.
                    unsafe { (self.system.acknowledge_quit)() };
                    return Status::Quit;
                }
                ffi::EVENT_IPD_CHANGED if self.refresh_eyes() => status = Status::EyesChanged,
                _ => {}
            }
        }

        status
    }

    /// Shows a dot of `color` at `at`, `size_deg` across. Made on first use.
    pub fn show_dot(
        &mut self,
        id: &str,
        at: Angles,
        size_deg: f32,
        color: [u8; 3],
    ) -> Result<(), VrError> {
        let handle = self.prepare(id, sort::DOT, Content::Dot(color), || image::dot(color))?;

        self.set_alpha(id, 1.0)?;
        self.place(id, handle, at, size_deg, depth::DOT, 0.0)
    }

    /// Shows a trail behind a moving dot: a line of `color` from `tail` to `head`
    /// that is `width_deg` wide and `alpha` opaque at the head and narrows and fades
    /// to nothing at the tail. A trail shorter than it is wide fades with its length.
    ///
    /// One image serves every length: the overlay stretches it with its texel
    /// aspect, so a moving trail uploads nothing.
    pub fn show_trail(
        &mut self,
        id: &str,
        tail: Angles,
        head: Angles,
        width_deg: f32,
        color: [u8; 3],
        alpha: f32,
    ) -> Result<(), VrError> {
        // In the plane the overlay lies in, a degree of yaw is narrower away from
        // the horizon.
        let middle = Angles::new(
            (tail.yaw_deg + head.yaw_deg) / 2.0,
            (tail.pitch_deg + head.pitch_deg) / 2.0,
        );
        let dx = (head.yaw_deg - tail.yaw_deg) * middle.pitch_deg.to_radians().cos();
        let dy = head.pitch_deg - tail.pitch_deg;
        let length_deg = dx.hypot(dy);

        if length_deg < MIN_TRAIL_DEG || width_deg <= 0.0 {
            return self.hide(id);
        }

        let handle = self.prepare(id, sort::TRAIL, Content::Trail(color), || {
            image::trail(color)
        })?;
        let roll_deg = dy.atan2(dx).to_degrees();

        // The overlay is `length` wide; texels this much wider than tall make it
        // `width_deg` high.
        let length_m = geometry::width_for(length_deg, depth::TRAIL);
        let width_m = geometry::width_for(width_deg, depth::TRAIL);
        let aspect =
            length_m * image::TRAIL_HEIGHT_PX as f32 / (image::TRAIL_LENGTH_PX as f32 * width_m);
        let alpha = alpha.clamp(0.0, 1.0) * (length_deg / width_deg).min(1.0);

        // SAFETY: an entry of a live table, with a handle it gave.
        self.call("SetOverlayTexelAspect", id, || unsafe {
            (self.overlay.set_texel_aspect)(handle, aspect)
        })?;
        self.set_alpha(id, alpha)?;
        self.place(id, handle, middle, length_deg, depth::TRAIL, roll_deg)
    }

    /// Shows a ring of `color` at `at`, `size_deg` across its outside, with a rim
    /// `rim_deg` wide. Drawn behind dots, so a ring the size of its dot hides behind it.
    ///
    /// The rim keeps its angular width while the ring shrinks, so a smaller ring
    /// needs a ring image with a wider rim. Each rim width in whole pixels gets an
    /// overlay of its own, uploaded once, and the ring switches between them;
    /// call [`Self::preload_ring`] first so none is still loading when shown.
    pub fn show_ring(
        &mut self,
        id: &str,
        at: Angles,
        size_deg: f32,
        rim_deg: f32,
        color: [u8; 3],
    ) -> Result<(), VrError> {
        let rim_px = image::ring_rim_px(rim_deg / size_deg.max(f32::EPSILON));
        let variant = self.ring_variant(id, rim_px, color)?;
        let handle = self.shown[&variant].handle;

        // The new one shows before the old one hides, so the ring never blinks.
        self.set_alpha(&variant, 1.0)?;
        self.place(&variant, handle, at, size_deg, depth::RING, 0.0)?;

        match self.ring_variants.insert(id.to_owned(), variant.clone()) {
            Some(old) if old != variant => self.hide(&old),
            _ => Ok(()),
        }
    }

    /// Uploads, without showing, the ring images [`Self::show_ring`] needs for sizes
    /// from `smallest_deg` to `largest_deg` with this rim.
    pub fn preload_ring(
        &mut self,
        id: &str,
        smallest_deg: f32,
        largest_deg: f32,
        rim_deg: f32,
        color: [u8; 3],
    ) -> Result<(), VrError> {
        let widest = image::ring_rim_px(rim_deg / smallest_deg.max(f32::EPSILON));
        let narrowest = image::ring_rim_px(rim_deg / largest_deg.max(f32::EPSILON));

        (narrowest..=widest).try_for_each(|rim_px| self.ring_variant(id, rim_px, color).map(drop))
    }

    /// The id of ring `id`'s overlay for `rim_px`, made and uploaded if new.
    fn ring_variant(&mut self, id: &str, rim_px: u32, color: [u8; 3]) -> Result<String, VrError> {
        let variant = format!("{id}.{rim_px}");

        self.prepare(&variant, sort::RING, Content::Ring(color, rim_px), || {
            image::ring(rim_px, color)
        })?;
        Ok(variant)
    }

    /// Fills the view with `color` behind every other overlay, hiding the scene.
    pub fn show_backdrop(&mut self, color: [u8; 3]) -> Result<(), VrError> {
        let handle = self.prepare("backdrop", sort::BACKDROP, Content::Fill(color), || {
            image::fill(color)
        })?;

        self.place(
            "backdrop",
            handle,
            Angles::default(),
            BACKDROP_WIDTH_DEG,
            depth::BACKDROP,
            0.0,
        )
    }

    /// Hides the backdrop.
    pub fn hide_backdrop(&mut self) -> Result<(), VrError> {
        self.hide("backdrop")
    }

    /// Shows `image` at `at`, `width_deg` across. Made on first use; drawn behind
    /// dots and rings.
    pub fn show_image(
        &mut self,
        id: &str,
        image: &Image,
        at: Angles,
        width_deg: f32,
    ) -> Result<(), VrError> {
        self.load_image(id, image)?;
        self.place_image(id, at, width_deg, 1.0)
    }

    /// Uploads `image` as overlay `id` without showing it, for [`Self::place_image`]
    /// to show later without an upload. SteamVR uploads take a moment, so text that
    /// must appear on time is loaded ahead. An image the overlay already holds isn't
    /// uploaded again.
    pub fn load_image(&mut self, id: &str, image: &Image) -> Result<(), VrError> {
        self.prepare(id, sort::IMAGE, Content::of(image), || image.clone())
            .map(drop)
    }

    /// Shows overlay `id`, loaded by [`Self::load_image`], at `at`, `width_deg` across and
    /// `alpha` opaque (0 to 1).
    pub fn place_image(
        &mut self,
        id: &str,
        at: Angles,
        width_deg: f32,
        alpha: f32,
    ) -> Result<(), VrError> {
        let handle = self
            .shown
            .get(id)
            .ok_or_else(|| VrError::Overlay(format!("no image {id:?} loaded")))?
            .handle;

        // Before it shows, so it never flashes as opaque as it was last.
        self.set_alpha(id, alpha.clamp(0.0, 1.0))?;
        self.place(id, handle, at, width_deg, depth::IMAGE, 0.0)
    }

    /// Makes a dot, ring or image that shows `alpha` opaque (0 to 1). Showing it again
    /// makes it opaque again. Unknown ids are ignored.
    pub fn fade(&mut self, id: &str, alpha: f32) -> Result<(), VrError> {
        // A ring's id names the overlay of the rim width it shows now.
        let variant = self.ring_variants.get(id).cloned();

        self.set_alpha(variant.as_deref().unwrap_or(id), alpha.clamp(0.0, 1.0))
    }

    /// Hides an overlay; it keeps its image for the next show. Unknown ids are ignored.
    pub fn hide(&mut self, id: &str) -> Result<(), VrError> {
        // A ring's id names the overlay of the rim width it shows now.
        let id = self.ring_variants.get(id).map_or(id, String::as_str);

        match self.shown.get(id) {
            // SAFETY: an entry of a live table, with a handle it gave.
            Some(shown) => self.call("HideOverlay", id, || unsafe {
                (self.overlay.hide)(shown.handle)
            }),
            None => Ok(()),
        }
    }

    /// Hides every overlay it can, and returns the first error.
    pub fn hide_all(&mut self) -> Result<(), VrError> {
        let ids: Vec<String> = self.shown.keys().cloned().collect();

        let mut result = Ok(());

        for id in &ids {
            result = result.and(self.hide(id));
        }

        result
    }

    /// The handle of overlay `id`, holding the image `make` gives unless it already
    /// holds `content`.
    fn prepare(
        &mut self,
        id: &str,
        sort_order: u32,
        content: Content,
        make: impl FnOnce() -> Image,
    ) -> Result<u64, VrError> {
        let handle = self.handle(id, sort_order)?;

        if self.shown[id].content != Some(content) {
            self.upload(id, handle, &make())?;
            self.shown.get_mut(id).expect("made above").content = Some(content);
        }

        Ok(handle)
    }

    /// The handle of overlay `id`, made with `sort_order` if it is new.
    fn handle(&mut self, id: &str, sort_order: u32) -> Result<u64, VrError> {
        if let Some(shown) = self.shown.get(id) {
            return Ok(shown.handle);
        }

        // Keys are global across SteamVR, so they carry the app's name.
        let key = CString::new(format!("lunatrack.{id}"))
            .map_err(|_| VrError::Overlay(format!("bad overlay id {id:?}")))?;
        let name = CString::new(format!("LunaTrack {id}")).expect("no NUL in the id");
        let mut handle = 0;

        // SAFETY: entries of a live table, C strings that outlive the call, and
        // a place for the handle.
        self.call("CreateOverlay", id, || unsafe {
            (self.overlay.create)(key.as_ptr(), name.as_ptr(), &mut handle)
        })?;
        self.call("SetOverlaySortOrder", id, || unsafe {
            (self.overlay.set_sort_order)(handle, sort_order)
        })?;
        self.call("SetOverlayAlpha", id, || unsafe {
            (self.overlay.set_alpha)(handle, 1.0)
        })?;

        self.shown.insert(
            id.to_owned(),
            Shown {
                handle,
                content: None,
                alpha: 1.0,
            },
        );
        Ok(handle)
    }

    /// Makes overlay `id` `alpha` opaque, unless it already is.
    fn set_alpha(&mut self, id: &str, alpha: f32) -> Result<(), VrError> {
        let Some(shown) = self.shown.get(id).filter(|shown| shown.alpha != alpha) else {
            return Ok(());
        };

        // SAFETY: an entry of a live table, with a handle it gave.
        self.call("SetOverlayAlpha", id, || unsafe {
            (self.overlay.set_alpha)(shown.handle, alpha)
        })?;
        self.shown.get_mut(id).expect("found above").alpha = alpha;

        Ok(())
    }

    /// Gives overlay `handle` the pixels of `image`, one of the connection's
    /// [`UPLOADS_PER_CONNECTION`].
    fn upload(&self, id: &str, handle: u64, image: &Image) -> Result<(), VrError> {
        self.stats.borrow_mut().uploads += 1;

        // SAFETY: an entry of a live table; the buffer holds width·height·4
        // bytes, which `Image` guarantees, and the runtime copies it.
        let result = self.call("SetOverlayRaw", id, || unsafe {
            (self.overlay.set_raw)(
                handle,
                image.rgba.as_ptr().cast(),
                image.width,
                image.height,
                4,
            )
        });

        // A refusal means the uploads ran out, also if another SteamVR takes fewer.
        self.uploads_left.set(match result {
            Ok(()) => self.uploads_left.get().saturating_sub(1),
            Err(_) => 0,
        });

        result
    }

    /// Hangs overlay `id` off the HMD `distance` meters away at `at`,
    /// `width_deg` across and turned `roll_deg` counterclockwise, and shows it.
    fn place(
        &self,
        id: &str,
        handle: u64,
        at: Angles,
        width_deg: f32,
        distance: f32,
        roll_deg: f32,
    ) -> Result<(), VrError> {
        let transform = geometry::placement_rolled(at, distance, roll_deg);
        let width = geometry::width_for(width_deg, distance);

        // SAFETY: entries of a live table; the transform outlives the call.
        self.call("SetOverlayWidthInMeters", id, || unsafe {
            (self.overlay.set_width)(handle, width)
        })?;
        self.call("SetOverlayTransformTrackedDeviceRelative", id, || unsafe {
            (self.overlay.set_device_transform)(handle, ffi::HMD, &transform)
        })?;
        self.call("ShowOverlay", id, || unsafe { (self.overlay.show)(handle) })
    }

    /// Makes one overlay call, times it, and turns its `EVROverlayError` into a
    /// result that names the call and the overlay `id`.
    fn call(&self, name: &'static str, id: &str, run: impl FnOnce() -> i32) -> Result<(), VrError> {
        let started = Instant::now();
        let error = run();
        let took = started.elapsed();

        {
            let mut stats = self.stats.borrow_mut();

            stats.calls += 1;
            if stats.slowest.is_none_or(|(_, slowest)| took > slowest) {
                stats.slowest = Some((name, took));
            }
            if error != ffi::NO_ERROR {
                stats.failures += 1;
            }
        }

        if error == ffi::NO_ERROR {
            return Ok(());
        }

        // SAFETY: an entry of a live table; returns a static string.
        let text = unsafe { ffi::text((self.overlay.error_name)(error)) }
            .unwrap_or_else(|| format!("error {error}"));

        Err(VrError::Overlay(format!("{text} ({name}, {id})")))
    }
}

impl Drop for Vr {
    fn drop(&mut self) {
        for shown in self.shown.values() {
            // SAFETY: entries of a live table, with handles it gave. A failure
            // here changes nothing: shutting down removes them too.
            let _ = unsafe { (self.overlay.destroy)(shown.handle) };
        }

        // SAFETY: we connected, and nothing uses the tables after this.
        unsafe { (self.api.shutdown)() };
        CONNECTED.store(false, Ordering::SeqCst);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_images_content_follows_its_pixels() {
        // Property: the same picture made twice counts as unchanged, another one doesn't.
        let line = |mask: &[u8], color: [u8; 3]| {
            Content::of(&image::mask(2, 1, mask, color).expect("two pixels"))
        };

        assert_eq!(line(&[0, 255], [255; 3]), line(&[0, 255], [255; 3]));
        assert_ne!(line(&[0, 255], [255; 3]), line(&[255, 0], [255; 3]));
        assert_ne!(line(&[0, 255], [255; 3]), line(&[0, 255], [254; 3]));
    }
}
