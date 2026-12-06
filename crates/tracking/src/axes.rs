//! The registry: every axis tracking can produce, in one table.
//!
//! Each row says where an axis's raw value comes from and where its calibrated
//! value goes. Adapters and the OSC output both read this table, so nothing else
//! spells these names. A test holds it against the embedded layout, because the
//! engine silently ignores keys its layout doesn't have.

use calib::{Domain, Layout};

/// How many values the Babble face model outputs.
pub const FACE_OUTPUTS: usize = 45;

/// A raw value of the face model. Output order is the model's own and isn't in
/// the file, so these indices are the only record of it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FaceValue {
    /// One output as it is.
    Output(usize),

    /// A pair of opposite directions, as one signed value.
    Difference { positive: usize, negative: usize },
}

/// Where a raw value comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AxisSource {
    /// An eye model. `next` is the output's name in NEXT's metadata, and `leap`
    /// says whether LEAP provides it too.
    Eye { next: &'static str, leap: bool },

    /// The face model.
    Face(FaceValue),

    /// No model: the calibration engine works it out from axis `from` of the same
    /// item and side (the eyelid's widen from its openness). It comes and goes with
    /// that axis.
    Derived { from: &'static str },
}

/// Where a calibrated value is sent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OscOutput {
    /// One address gets the value as it is.
    Direct(&'static str),

    /// One address gets the value, with anything below zero sent as zero.
    Positive(&'static str),

    /// One address gets the value's negative side as a positive amount, with
    /// anything above zero sent as zero.
    Negative(&'static str),

    /// Two addresses get one direction each, so neither is left holding an old
    /// value when the other takes over.
    Split {
        positive: &'static str,
        negative: &'static str,
    },
}

impl OscOutput {
    /// The addresses and values one round sends for calibrated `value`.
    pub fn messages(self, value: f32) -> impl Iterator<Item = (&'static str, f32)> {
        let (first, second) = match self {
            Self::Direct(address) => ((address, value), None),
            Self::Positive(address) => ((address, value.max(0.0)), None),
            Self::Negative(address) => ((address, (-value).max(0.0)), None),

            // Both directions go out every round, so neither keeps an old value.
            Self::Split { positive, negative } => (
                (positive, value.max(0.0)),
                Some((negative, (-value).max(0.0))),
            ),
        };

        std::iter::once(first).chain(second)
    }

    /// The addresses and values the preview shows for calibrated `value`. They are
    /// what [`Self::messages`] sends, except that a [`Self::Negative`] address keeps
    /// the signed value: only the receiver lacks the other side, and the preview
    /// shows what was tracked.
    pub fn preview(self, value: f32) -> impl Iterator<Item = (&'static str, f32)> {
        let signed = match self {
            Self::Negative(address) => Self::Direct(address),
            other => other,
        };

        signed.messages(value)
    }
}

/// One row of the registry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AxisDef {
    pub item: &'static str,
    pub side: &'static str,
    pub axis: &'static str,
    pub domain: Domain,
    pub source: AxisSource,
    pub osc: OscOutput,
}

/// A row for an eye model's output.
const fn eye(
    item: &'static str,
    side: &'static str,
    axis: &'static str,
    domain: Domain,
    next: &'static str,
    leap: bool,
    address: &'static str,
) -> AxisDef {
    AxisDef {
        item,
        side,
        axis,
        domain,
        source: AxisSource::Eye { next, leap },
        osc: OscOutput::Direct(address),
    }
}

/// Where the raw values of `def` really come from: its own source, or for a derived
/// row the source of the row it is worked out from.
pub fn origin(def: &AxisDef) -> AxisSource {
    let AxisSource::Derived { from } = def.source else {
        return def.source;
    };

    AXES.iter()
        .find(|row| row.item == def.item && row.side == def.side && row.axis == from)
        .map_or(def.source, |row| row.source)
}

/// A row for NEXT's brow on one side.
const fn brow(side: &'static str, next: &'static str, address: &'static str) -> AxisDef {
    AxisDef {
        item: "brow",
        side,
        axis: "level",
        domain: Domain::Signed,
        source: AxisSource::Eye { next, leap: false },
        osc: OscOutput::Negative(address),
    }
}

/// A row for a face output on a `0..1` axis.
const fn face(
    item: &'static str,
    side: &'static str,
    axis: &'static str,
    index: usize,
    address: &'static str,
) -> AxisDef {
    AxisDef {
        item,
        side,
        axis,
        domain: Domain::Unit,
        source: AxisSource::Face(FaceValue::Output(index)),
        osc: OscOutput::Direct(address),
    }
}

/// A row for a pair of face outputs that became one signed axis.
const fn face_pair(
    item: &'static str,
    axis: &'static str,
    positive: (usize, &'static str),
    negative: (usize, &'static str),
) -> AxisDef {
    AxisDef {
        item,
        side: "center",
        axis,
        domain: Domain::Signed,
        source: AxisSource::Face(FaceValue::Difference {
            positive: positive.0,
            negative: negative.0,
        }),
        osc: OscOutput::Split {
            positive: positive.1,
            negative: negative.1,
        },
    }
}

/// Every axis tracking can produce.
pub const AXES: &[AxisDef] = &[
    // Eyes. NEXT's own gaze_x and gaze_y are the two eyes combined; each eye has its own here.
    eye(
        "gaze",
        "left",
        "x",
        Domain::Signed,
        "gaze_x_l",
        true,
        "/LeftEyeX",
    ),
    eye(
        "gaze",
        "left",
        "y",
        Domain::Signed,
        "gaze_y_l",
        true,
        "/LeftEyeY",
    ),
    eye(
        "gaze",
        "right",
        "x",
        Domain::Signed,
        "gaze_x_r",
        true,
        "/RightEyeX",
    ),
    eye(
        "gaze",
        "right",
        "y",
        Domain::Signed,
        "gaze_y_r",
        true,
        "/RightEyeY",
    ),
    eye(
        "eyelid",
        "left",
        "openness",
        Domain::Unit,
        "eyelid_l",
        true,
        "/LeftEyeLid",
    ),
    eye(
        "eyelid",
        "right",
        "openness",
        Domain::Unit,
        "eyelid_r",
        true,
        "/RightEyeLid",
    ),
    // Brow is signed around its rest: raised is above zero, lowered below. The
    // Babble module reads these addresses as a brow lowerer and has no input for a
    // raised brow, so only the lowered side is sent.
    brow("left", "eyebrow_l", "/LeftEyeBrow"),
    brow("right", "eyebrow_r", "/RightEyeBrow"),
    // No model gives a widen value: the engine works it out from how far the lid
    // opens past its open level, which the receiver reads as EyeWide.
    AxisDef {
        item: "eyelid",
        side: "left",
        axis: "widen",
        domain: Domain::Unit,
        source: AxisSource::Derived { from: "openness" },
        osc: OscOutput::Direct("/LeftEyeWiden"),
    },
    AxisDef {
        item: "eyelid",
        side: "right",
        axis: "widen",
        domain: Domain::Unit,
        source: AxisSource::Derived { from: "openness" },
        osc: OscOutput::Direct("/RightEyeWiden"),
    },
    // Squeeze is the EyeSquint address.
    eye(
        "squeeze",
        "left",
        "amount",
        Domain::Unit,
        "squeeze_l",
        false,
        "/LeftEyeSquint",
    ),
    eye(
        "squeeze",
        "right",
        "amount",
        Domain::Unit,
        "squeeze_r",
        false,
        "/RightEyeSquint",
    ),
    // Cheeks.
    face("cheek_puff", "left", "amount", 0, "/cheekPuffLeft"),
    face("cheek_puff", "right", "amount", 1, "/cheekPuffRight"),
    face("cheek_suck", "left", "amount", 2, "/cheekSuckLeft"),
    face("cheek_suck", "right", "amount", 3, "/cheekSuckRight"),
    // Jaw. The model only has a forward direction, and the layout's axis is signed.
    face("jaw_open", "center", "openness", 4, "/jawOpen"),
    AxisDef {
        item: "jaw_z",
        side: "center",
        axis: "z",
        domain: Domain::Signed,
        source: AxisSource::Face(FaceValue::Output(5)),
        osc: OscOutput::Positive("/jawForward"),
    },
    face_pair("jaw_x", "x", (7, "/jawRight"), (6, "/jawLeft")),
    // Nose.
    face("nose_sneer", "left", "amount", 8, "/noseSneerLeft"),
    face("nose_sneer", "right", "amount", 9, "/noseSneerRight"),
    // Mouth.
    face("mouth_funnel", "center", "amount", 10, "/mouthFunnel"),
    face("mouth_pucker", "center", "amount", 11, "/mouthPucker"),
    face_pair("mouth_x", "x", (13, "/mouthRight"), (12, "/mouthLeft")),
    face("mouth_roll", "center", "upper", 14, "/mouthRollUpper"),
    face("mouth_roll", "center", "lower", 15, "/mouthRollLower"),
    face("mouth_shrug", "center", "upper", 16, "/mouthShrugUpper"),
    face("mouth_shrug", "center", "lower", 17, "/mouthShrugLower"),
    face("mouth_close", "center", "amount", 18, "/mouthClose"),
    face("mouth_smile", "left", "amount", 19, "/mouthSmileLeft"),
    face("mouth_smile", "right", "amount", 20, "/mouthSmileRight"),
    face("mouth_frown", "left", "amount", 21, "/mouthFrownLeft"),
    face("mouth_frown", "right", "amount", 22, "/mouthFrownRight"),
    face("mouth_dimple", "left", "amount", 23, "/mouthDimpleLeft"),
    face("mouth_dimple", "right", "amount", 24, "/mouthDimpleRight"),
    face("mouth_upper_up", "left", "amount", 25, "/mouthUpperUpLeft"),
    face(
        "mouth_upper_up",
        "right",
        "amount",
        26,
        "/mouthUpperUpRight",
    ),
    face(
        "mouth_lower_down",
        "left",
        "amount",
        27,
        "/mouthLowerDownLeft",
    ),
    face(
        "mouth_lower_down",
        "right",
        "amount",
        28,
        "/mouthLowerDownRight",
    ),
    face("mouth_press", "left", "amount", 29, "/mouthPressLeft"),
    face("mouth_press", "right", "amount", 30, "/mouthPressRight"),
    face("mouth_stretch", "left", "amount", 31, "/mouthStretchLeft"),
    face("mouth_stretch", "right", "amount", 32, "/mouthStretchRight"),
    // Tongue.
    face("tongue_out", "center", "amount", 33, "/tongueOut"),
    face("tongue_up", "center", "amount", 34, "/tongueUp"),
    face("tongue_down", "center", "amount", 35, "/tongueDown"),
    face("tongue_left", "center", "amount", 36, "/tongueLeft"),
    face("tongue_right", "center", "amount", 37, "/tongueRight"),
    face("tongue_roll", "center", "amount", 38, "/tongueRoll"),
    face(
        "tongue_bend_down",
        "center",
        "amount",
        39,
        "/tongueBendDown",
    ),
    face("tongue_curl_up", "center", "amount", 40, "/tongueCurlUp"),
    face("tongue_squish", "center", "amount", 41, "/tongueSquish"),
    face("tongue_flat", "center", "amount", 42, "/tongueFlat"),
    face("tongue_twist", "left", "amount", 43, "/tongueTwistLeft"),
    face("tongue_twist", "right", "amount", 44, "/tongueTwistRight"),
];

/// The registry's axes that `layout` lacks or gives another domain, as
/// `item/side/axis`. Values of these axes would be dropped without a word.
pub fn missing_from(layout: &Layout) -> Vec<String> {
    AXES.iter()
        .filter(|def| {
            let domain = layout.item(def.item).and_then(|item| {
                item.sides.iter().find(|side| side.id == def.side)?;

                Some(item.axis(def.axis)?.domain)
            });

            domain != Some(def.domain)
        })
        .map(|def| format!("{}/{}/{}", def.item, def.side, def.axis))
        .collect()
}
