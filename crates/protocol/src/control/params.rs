//! Parameter table of the two configure domains (`CONFIG_PARAMS.md`).
//!
//! The table is the wire-level description of every parameter: its number,
//! name, targets, range, default and whether a change needs capture `STOPPED`
//! or is read-only. The simulator and the application both read it.

use super::bodies::{capture_param as cp, device_param as dp};

/// Largest `RAW_REG` value (page bit 16, address, value).
const RAW_REG_MAX: i32 = 0x1_FFFF;

/// Which targets a parameter exists on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// One value, target `0xFF`.
    Global,

    /// One value per camera, target 0 to 2.
    Camera,

    /// A string, target `0xFE` in the entry.
    Text,
}

/// One row of a parameter table.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ParamDef {
    /// Parameter number.
    pub id: u8,

    /// Name as the spec writes it.
    pub name: &'static str,

    /// Which targets the parameter exists on.
    pub kind: Kind,

    /// Smallest valid value.
    pub min: i32,

    /// Largest valid value.
    pub max: i32,

    /// Factory default before the hardware rounds it.
    pub default: i32,

    /// A change needs capture `STOPPED`.
    pub stopped: bool,

    /// Answers `GET` only.
    pub read_only: bool,
}

impl ParamDef {
    /// A live, writable parameter.
    const fn new(id: u8, name: &'static str, kind: Kind, min: i32, max: i32, default: i32) -> Self {
        Self {
            id,
            name,
            kind,
            min,
            max,
            default,
            stopped: false,
            read_only: false,
        }
    }

    /// Marks the parameter as changeable only while capture is stopped.
    const fn stopped(mut self) -> Self {
        self.stopped = true;
        self
    }

    /// Marks the parameter as read-only.
    const fn read_only(mut self) -> Self {
        self.read_only = true;
        self
    }
}

use Kind::{Camera, Global, Text};

/// Capture domain (`CONFIGURE_CAPTURE`).
pub const CAPTURE_PARAMS: &[ParamDef] = &[
    ParamDef::new(cp::XCLK_KHZ, "XCLK_KHZ", Global, 10_000, 28_000, 24_615).stopped(),
    ParamDef::new(
        cp::LED_PWM_HZ,
        "LED_PWM_HZ",
        Global,
        20_000,
        100_000,
        20_000,
    ),
    ParamDef::new(cp::LED_POLICY, "LED_POLICY", Global, 0, 2, 1),
    ParamDef::new(cp::TURBO_ENABLE, "TURBO_ENABLE", Global, 0, 1, 0).stopped(),
    ParamDef::new(cp::LED_DUTY, "LED_DUTY", Camera, 0, 1000, 0),
    ParamDef::new(cp::FLIP_X, "FLIP_X", Camera, 0, 1, 0),
    ParamDef::new(cp::FLIP_Y, "FLIP_Y", Camera, 0, 1, 0),
    ParamDef::new(cp::ROI_SCALE, "ROI_SCALE", Camera, 0, 1, 0).stopped(),
    // The range of the window depends on ROI_SCALE and is checked separately.
    ParamDef::new(cp::ROI_X, "ROI_X", Camera, 0, 416, 48),
    ParamDef::new(cp::ROI_Y, "ROI_Y", Camera, 0, 256, 8),
    ParamDef::new(cp::AEC_ENABLE, "AEC_ENABLE", Camera, 0, 1, 1),
    ParamDef::new(cp::AEC_TARGET, "AEC_TARGET", Camera, 0, 255, 72),
    ParamDef::new(cp::EXPOSURE_US, "EXPOSURE_US", Camera, 1, 1_000_000, 10_000),
    ParamDef::new(cp::GAIN, "GAIN", Camera, 16, 63, 20),
    ParamDef::new(cp::BRIGHTNESS, "BRIGHTNESS", Camera, -64, 64, 0),
    ParamDef::new(cp::CONTRAST, "CONTRAST", Camera, 0, 200, 100),
    ParamDef::new(cp::SHARPNESS, "SHARPNESS", Camera, 0, 15, 3),
    ParamDef::new(cp::DENOISE, "DENOISE", Camera, 0, 7, 1),
    // Only 0, 50 and 60 are valid; `in_range` checks the gaps.
    ParamDef::new(cp::ANTI_BANDING, "ANTI_BANDING", Camera, 0, 60, 0),
    ParamDef::new(cp::VBLANK_ROWS, "VBLANK_ROWS", Camera, 5, 4095, 12).stopped(),
    ParamDef::new(cp::HBLANK_PIXELS, "HBLANK_PIXELS", Camera, 84, 4095, 306).stopped(),
    ParamDef::new(cp::TEST_PATTERN, "TEST_PATTERN", Camera, 0, 1, 0),
    // 1 to 29 are refused, and above 60 needs FPS_UNLOCK; `in_range` checks the gap.
    ParamDef::new(cp::FPS_TARGET, "FPS_TARGET", Camera, 0, 200, 0).stopped(),
    ParamDef::new(cp::FPS_UNLOCK, "FPS_UNLOCK", Camera, 0, 1, 0).stopped(),
    ParamDef::new(cp::RAW_REG, "RAW_REG", Camera, 0, RAW_REG_MAX, 0),
    ParamDef::new(
        cp::ACTUAL_EXPOSURE_US,
        "ACTUAL_EXPOSURE_US",
        Camera,
        0,
        0,
        0,
    )
    .read_only(),
    ParamDef::new(cp::ACTUAL_GAIN, "ACTUAL_GAIN", Camera, 0, 0, 0).read_only(),
    ParamDef::new(cp::CHIP_ID, "CHIP_ID", Camera, 0, 0, 0).read_only(),
    ParamDef::new(cp::FRAME_RATE, "FRAME_RATE", Camera, 0, 0, 0).read_only(),
    ParamDef::new(cp::FRAME_RATE_MAX, "FRAME_RATE_MAX", Camera, 0, 0, 0).read_only(),
    ParamDef::new(cp::READOUT_MODE, "READOUT_MODE", Camera, 0, 0, 0).read_only(),
];

/// Device domain (`CONFIGURE_DEVICE`). `CONFIRM` is not a setting and is
/// handled apart.
pub const DEVICE_PARAMS: &[ParamDef] = &[
    ParamDef::new(dp::DATA_ENCRYPTION, "DATA_ENCRYPTION", Global, 0, 2, 1),
    ParamDef::new(dp::LOG_FORWARD, "LOG_FORWARD", Global, 0, 3, 0),
    ParamDef::new(dp::LOG_LEVEL_C5, "LOG_LEVEL_C5", Global, 0, 3, 2),
    ParamDef::new(dp::LOG_LEVEL_AG32, "LOG_LEVEL_AG32", Global, 0, 3, 2),
    ParamDef::new(dp::DISCOVERY_ENABLE, "DISCOVERY_ENABLE", Global, 0, 1, 1),
    ParamDef::new(dp::WIFI_TX_POWER, "WIFI_TX_POWER", Global, 2, 19, 18),
    ParamDef::new(dp::WIFI_BAND, "WIFI_BAND", Global, 0, 2, 0),
    ParamDef::new(
        dp::STATUS_LED_BRIGHTNESS,
        "STATUS_LED_BRIGHTNESS",
        Global,
        0,
        255,
        32,
    ),
    ParamDef::new(
        dp::STATUS_LED_CAPTURE_OFF,
        "STATUS_LED_CAPTURE_OFF",
        Global,
        0,
        1,
        0,
    ),
    ParamDef::new(dp::DEBUG_ENABLE, "DEBUG_ENABLE", Global, 0, 1, 0),
    ParamDef::new(dp::DEVICE_NAME, "DEVICE_NAME", Text, 0, 0, 0),
];
