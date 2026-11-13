//! Frame-rate planner of the camera timing (`docs/CAMERA_TIMING.md` of the
//! firmware), ported from its `plan_timing` and `fps_max_x100`.
//!
//! Only what decides the reported values is kept: the readout mode, the
//! blanking, the row length and the frame rate. The register details, the
//! window position and the drift watchdog of the firmware have no counterpart
//! in the simulator. The integer arithmetic matches the firmware exactly,
//! since the shared test vectors check the rounding.

/// Width of the full array read in Standard mode (pixels).
const FULL_WIDTH: u32 = 648;

/// Height of the full array read in Standard mode (rows).
const FULL_HEIGHT: u32 = 488;

/// Sensor `Sh_delay` of the Standard readout.
const STANDARD_SH_DELAY: u32 = 42;

/// Sensor `Sh_delay` of the turbo readouts.
const TURBO_SH_DELAY: u32 = 32;

/// Turbo window of the Zoom scale (rows and columns).
const ZOOM_WINDOW: u32 = 232;

/// Turbo window of the Wide scale (columns, and rows of the normal readout).
const WIDE_WINDOW: u32 = 456;

/// Rows of the Wide window when the sensor skips every other row.
const SKIP_WINDOW_HEIGHT: u32 = 464;

/// Pixel clocks a row has besides `Hb`, `Sh_delay` and the width.
const ROW_OVERHEAD: u32 = 4;

/// Fewest vertical blanking rows that still leave a working exposure.
const VB_MIN: u32 = 4;

/// Largest value of a 12-bit blanking register.
const REG12_MAX: u32 = 0x0FFF;

/// Lowest `FPS_TARGET` a turbo camera runs at.
pub const FPS_TARGET_MIN: i32 = 30;

/// Highest `FPS_TARGET` without `FPS_UNLOCK`.
pub const FPS_TARGET_LOCKED_MAX: i32 = 60;

/// Highest `FPS_TARGET` with `FPS_UNLOCK`.
const FPS_TARGET_MAX: i32 = 200;

/// Smallest `Hb` with the stock analog pulses.
const HB_FLOOR_STOCK: u32 = 141;

/// Smallest `Hb` with the shortened analog pulses.
const HB_FLOOR_SHORT: u32 = 54;

/// Hb-first padding stops here; the rest of the slack goes to `VB`.
const HB_PAD_MAX: u32 = 306;

/// XCLK of turbo mode: 640 MHz / 23 (kHz).
pub const TURBO_XCLK_KHZ: i32 = 27_826;

/// PCLK of turbo mode: 640 MHz / 23 / 2 (Hz).
pub const TURBO_PCLK_HZ: u32 = 13_913_043;

/// How the sensor reads a frame (`READOUT_MODE`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReadoutMode {
    /// The whole array; the ISP crop picks the ROI (Standard).
    Full = 0,

    /// Only the ROI as the sensor window.
    Window = 1,

    /// The Wide window with even-row skipping.
    WindowSkip = 2,
}

/// The settings of one camera that the plan depends on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TimingCamera {
    /// `ROI_SCALE`: 0 is Wide, 1 is Zoom.
    pub roi_scale: i32,

    /// `FPS_TARGET`.
    pub fps_target: i32,

    /// `FPS_UNLOCK`.
    pub fps_unlock: i32,

    /// `HBLANK_PIXELS`.
    pub hblank: i32,

    /// `VBLANK_ROWS`.
    pub vblank: i32,
}

/// What a plan depends on besides the camera's own settings.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TimingInputs {
    /// `TURBO_ENABLE`.
    pub turbo: bool,

    /// The PCLK in effect (Hz).
    pub pclk_hz: u32,

    /// The PCLK that `XCLK_KHZ` gives (Hz); Standard cameras keep their rate
    /// at it under turbo.
    pub pclk_standard_hz: u32,

    /// Hb added by the firmware's drift watchdog; always 0 in the simulator.
    pub hb_margin: u32,
}

/// The timing of one camera.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TimingPlan {
    /// Readout mode.
    pub mode: ReadoutMode,

    /// Whether the shortened analog pulses are in use.
    pub short_pulses: bool,

    /// Horizontal blanking (pixels).
    pub hb: u32,

    /// Vertical blanking (rows).
    pub vb: u32,

    /// Row length in half pixel clocks (even-skip has a half clock).
    pub row_pclks_x2: u32,

    /// `vb` plus the window height.
    pub frame_rows: u32,

    /// Frames per second times 100.
    pub fps_x100: u32,
}

/// One way to read a frame.
#[derive(Clone, Copy)]
struct Shape {
    mode: ReadoutMode,
    short_pulses: bool,
    win_height: u32,

    /// Row length without `Hb`, in half pixel clocks.
    fixed_x2: u32,
}

/// Mode, pulses, `Hb`, `VB`, row length and window height of a plan, before
/// the frame rate is derived from them.
type Layout = (ReadoutMode, bool, u32, u32, u32, u32);

/// The turbo shape of `mode` for a camera of `roi_scale`.
fn turbo_shape(roi_scale: i32, mode: ReadoutMode, short_pulses: bool) -> Shape {
    let (win_height, win_width) = if roi_scale != 0 {
        (ZOOM_WINDOW, ZOOM_WINDOW)
    } else if mode == ReadoutMode::Window {
        (WIDE_WINDOW, WIDE_WINDOW)
    } else {
        (SKIP_WINDOW_HEIGHT, WIDE_WINDOW)
    };

    // Even-skip rows are one half clock shorter than the plain formula.
    let fixed_x2 = if mode == ReadoutMode::WindowSkip {
        2 * TURBO_SH_DELAY + win_width + 2 * ROW_OVERHEAD - 1
    } else {
        2 * (TURBO_SH_DELAY + win_width + ROW_OVERHEAD)
    };

    Shape {
        mode,
        short_pulses,
        win_height,
        fixed_x2,
    }
}

/// Smallest `Hb` of a shape.
fn hb_floor(short_pulses: bool) -> u32 {
    if short_pulses {
        HB_FLOOR_SHORT
    } else {
        HB_FLOOR_STOCK
    }
}

/// `value` limited to a 12-bit register.
fn clamp_reg12(value: u32) -> u32 {
    value.min(REG12_MAX)
}

/// Frames per second times 100 for a row of `row_pclks_x2` half clocks and a
/// frame of `frame_rows` rows.
fn rate_x100(pclk_hz: u32, row_pclks_x2: u32, frame_rows: u32) -> u32 {
    let frame_x2 = u64::from(row_pclks_x2) * u64::from(frame_rows);
    if frame_x2 == 0 {
        return 0;
    }

    (u64::from(pclk_hz) * 200 / frame_x2) as u32
}

/// Highest rate of a shape: `Hb` at its floor plus the margin, `VB` at its
/// minimum.
fn shape_max_x100(shape: &Shape, pclk_hz: u32, hb_margin: u32) -> u32 {
    let hb = clamp_reg12(hb_floor(shape.short_pulses) + hb_margin);

    rate_x100(pclk_hz, 2 * hb + shape.fixed_x2, shape.win_height + VB_MIN)
}

/// The shapes a camera may use, in order of preference: stock pulses before
/// the shortened ones (only an unlocked camera uses those), and in Wide the
/// normal readout before even-skip.
fn turbo_shapes(camera: &TimingCamera) -> Vec<Shape> {
    let unlocked = camera.fps_unlock != 0;
    let scale = camera.roi_scale;
    let mut shapes = vec![turbo_shape(scale, ReadoutMode::Window, false)];

    if scale != 0 {
        if unlocked {
            shapes.push(turbo_shape(scale, ReadoutMode::Window, true));
        }
    } else {
        shapes.push(turbo_shape(scale, ReadoutMode::WindowSkip, false));
        if unlocked {
            shapes.push(turbo_shape(scale, ReadoutMode::WindowSkip, true));
        }
    }

    shapes
}

/// Standard timing: the full array with the camera's own blanking.
fn plan_standard(camera: &TimingCamera, inputs: &TimingInputs) -> Layout {
    let hb = clamp_reg12(camera.hblank.max(0) as u32 + inputs.hb_margin);
    let row_pclks_x2 = 2 * (hb + STANDARD_SH_DELAY + FULL_WIDTH + ROW_OVERHEAD);

    // Under turbo's faster clock VB grows so that the frame lasts as long as
    // it would at XCLK_KHZ, and the camera keeps its Standard rate.
    let mut vb = camera.vblank.max(0) as u32;
    if inputs.turbo && inputs.pclk_standard_hz != 0 && inputs.pclk_standard_hz != inputs.pclk_hz {
        let rows = u64::from(vb + FULL_HEIGHT) * u64::from(inputs.pclk_hz);
        let standard = u64::from(inputs.pclk_standard_hz);
        let scaled = (rows + standard / 2) / standard;

        if scaled > u64::from(FULL_HEIGHT + vb) {
            vb = (scaled - u64::from(FULL_HEIGHT)) as u32;
        }
    }

    (
        ReadoutMode::Full,
        false,
        hb,
        clamp_reg12(vb),
        row_pclks_x2,
        FULL_HEIGHT,
    )
}

/// Turbo timing: the first shape that reaches the target, with `Hb` padded
/// first and `VB` taking the rest.
fn plan_turbo(camera: &TimingCamera, inputs: &TimingInputs) -> Layout {
    let limit = if camera.fps_unlock != 0 {
        FPS_TARGET_MAX
    } else {
        FPS_TARGET_LOCKED_MAX
    };
    let target = camera.fps_target.clamp(FPS_TARGET_MIN, limit) as u32;

    // The first shape that reaches the target, else the fastest (the last).
    let shapes = turbo_shapes(camera);
    let shape = shapes
        .iter()
        .find(|shape| shape_max_x100(shape, inputs.pclk_hz, inputs.hb_margin) >= target * 100)
        .or(shapes.last())
        .copied()
        .unwrap_or_else(|| turbo_shape(camera.roi_scale, ReadoutMode::Window, false));

    // Hb-first padding: the longest row that still reaches the target with VB
    // at its minimum, up to HB_PAD_MAX, then the watchdog's margin on top.
    let min_rows = shape.win_height + VB_MIN;
    let pclk_x2 = 2 * u64::from(inputs.pclk_hz);
    let row_max_x2 = pclk_x2 / (u64::from(target) * u64::from(min_rows));
    let fixed_x2 = u64::from(shape.fixed_x2);
    let padded = if row_max_x2 > fixed_x2 {
        ((row_max_x2 - fixed_x2) / 2) as u32
    } else {
        0
    };
    let hb = padded.min(HB_PAD_MAX).max(hb_floor(shape.short_pulses));
    let hb = clamp_reg12(hb + inputs.hb_margin);
    let row_pclks_x2 = 2 * hb + shape.fixed_x2;

    // VB fills the rest: the most rows that still reach the target.
    let rows = (pclk_x2 / (u64::from(target) * u64::from(row_pclks_x2))).max(u64::from(min_rows));
    let vb = clamp_reg12((rows - u64::from(shape.win_height)) as u32);

    (
        shape.mode,
        shape.short_pulses,
        hb,
        vb,
        row_pclks_x2,
        shape.win_height,
    )
}

/// The plan of a camera. Standard (turbo off, or `FPS_TARGET` 0) reads the
/// full array with `HBLANK_PIXELS` and `VBLANK_ROWS`; a turbo camera reads
/// only its ROI with blanking chosen for `FPS_TARGET`, clamped to what it can
/// reach.
pub fn plan_timing(camera: &TimingCamera, inputs: &TimingInputs) -> TimingPlan {
    let (mode, short_pulses, hb, vb, row_pclks_x2, win_height) =
        if inputs.turbo && camera.fps_target != 0 {
            plan_turbo(camera, inputs)
        } else {
            plan_standard(camera, inputs)
        };

    let frame_rows = vb + win_height;

    TimingPlan {
        mode,
        short_pulses,
        hb,
        vb,
        row_pclks_x2,
        frame_rows,
        fps_x100: rate_x100(inputs.pclk_hz, row_pclks_x2, frame_rows),
    }
}

/// `FRAME_RATE_MAX`: the highest rate the camera's scale reaches in turbo
/// mode with its current unlock, at turbo PCLK `pclk_turbo_hz`.
pub fn fps_max_x100(camera: &TimingCamera, pclk_turbo_hz: u32, hb_margin: u32) -> u32 {
    turbo_shapes(camera)
        .iter()
        .map(|shape| shape_max_x100(shape, pclk_turbo_hz, hb_margin))
        .max()
        .unwrap_or(0)
}
