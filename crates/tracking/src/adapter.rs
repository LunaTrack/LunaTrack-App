//! What each model type needs as input and how its output becomes raw axis values.

use calib::{AxisKey, RawFrame};
use serde::{Deserialize, Serialize};

use crate::axes::{AXES, AxisDef, AxisSource, origin};
use crate::face::FaceAdapter;
use crate::frames::{CameraRole, Pixels};
use crate::leap::LeapAdapter;
use crate::next::NextAdapter;
use crate::runtime::{ModelSession, RuntimeError, SessionOptions};

/// The model types the app can run. The user says which one a file is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ModelKind {
    BabbleFace,
    EtvrLeap,
    EtvrNext,
}

/// One model runs per slot, each on its own thread.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum TrackingSlot {
    Eye,
    Face,
}

impl TrackingSlot {
    /// The cameras this slot reads.
    pub fn roles(self) -> &'static [CameraRole] {
        match self {
            Self::Eye => &[CameraRole::LeftEye, CameraRole::RightEye],
            Self::Face => &[CameraRole::Face],
        }
    }
}

impl ModelKind {
    /// The slot this type runs in.
    pub fn slot(self) -> TrackingSlot {
        match self {
            Self::BabbleFace => TrackingSlot::Face,
            Self::EtvrLeap | Self::EtvrNext => TrackingSlot::Eye,
        }
    }

    /// Whether this type provides an axis of the registry.
    fn provides(self, source: AxisSource) -> bool {
        match (self, source) {
            (Self::BabbleFace, AxisSource::Face(_)) | (Self::EtvrNext, AxisSource::Eye { .. }) => {
                true
            }
            (Self::EtvrLeap, AxisSource::Eye { leap, .. }) => leap,
            _ => false,
        }
    }
}

/// The distinct items whose axes come from `slot`, in registry order.
pub fn items_of_slot(slot: TrackingSlot) -> Vec<&'static str> {
    let mut items: Vec<&'static str> = Vec::new();

    for def in AXES {
        let from_slot = matches!(
            (origin(def), slot),
            (AxisSource::Eye { .. }, TrackingSlot::Eye) | (AxisSource::Face(_), TrackingSlot::Face)
        );

        if from_slot && !items.contains(&def.item) {
            items.push(def.item);
        }
    }

    items
}

/// The camera a registry row depends on.
pub fn camera_of(def: &AxisDef) -> CameraRole {
    match (origin(def), def.side) {
        (AxisSource::Face(_), _) => CameraRole::Face,
        (_, "left") => CameraRole::LeftEye,
        _ => CameraRole::RightEye,
    }
}

/// Every axis a model type provides, with the camera it depends on. A derived axis
/// isn't among them: the engine works it out.
pub fn provided(kind: ModelKind) -> Vec<(AxisKey, CameraRole)> {
    AXES.iter()
        .filter(|def| kind.provides(def.source))
        .map(|def| (AxisKey::new(def.item, def.side, def.axis), camera_of(def)))
        .collect()
}

/// Whether an axis can get values, and if not, why.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Availability {
    /// The slot's model gives this axis and runs.
    Provided,
    /// The slot's model doesn't give this axis, for example LEAP and brow.
    NotProvided,
    /// The slot has no model selected.
    NoModel,
    /// The slot's model gives this axis, but it is loading or failed.
    NotRunning,
}

/// One row per registry axis. Each takes its values from the slot that its source
/// names. `eye` and `face` are the selected model's type and whether that slot runs.
pub fn axis_availability(
    eye: Option<(ModelKind, bool)>,
    face: Option<(ModelKind, bool)>,
) -> Vec<(&'static AxisDef, Availability)> {
    AXES.iter()
        .map(|def| {
            // A derived axis can get values exactly when the axis it comes from can.
            let source = origin(def);
            let slot = match source {
                AxisSource::Face(_) => face,
                AxisSource::Eye { .. } | AxisSource::Derived { .. } => eye,
            };

            let availability = match slot {
                None => Availability::NoModel,
                Some((kind, _)) if !kind.provides(source) => Availability::NotProvided,
                Some((_, true)) => Availability::Provided,
                Some((_, false)) => Availability::NotRunning,
            };

            (def, availability)
        })
        .collect()
}

/// The frames of one run, already turned and zoomed as the user chose.
#[derive(Debug, Clone, Copy)]
pub struct Input<'a> {
    /// The newest frame per camera, or `None` for a camera that counts as missing.
    pub frames: [Option<&'a Pixels>; 3],

    /// Which of them are new since the last run.
    pub updated: [bool; 3],
}

impl Input<'_> {
    /// The frame of a camera, if it's new since the last run.
    pub fn new_frame(&self, role: CameraRole) -> Option<&Pixels> {
        self.frames[role.index()].filter(|_| self.updated[role.index()])
    }
}

/// LEAP's seven points in the picture it read, each (x, y) on 0..1 of the crop with x
/// to the right and y down. Points 0 to 5 go round the eye, 0 and 3 at its corners,
/// 1 and 2 on the upper lid and 4 and 5 on the lower one; point 6 is the pupil.
pub type EyeLandmarks = [[f32; 2]; 7];

/// What a run found in one camera's frame. Its values share the frame's time.
#[derive(Debug, Clone)]
pub struct CameraValues {
    pub role: CameraRole,
    pub frame: RawFrame,

    /// The points the model placed, for the previews. Only LEAP gives them, and only
    /// when every one is finite.
    pub landmarks: Option<EyeLandmarks>,

    /// The quality gate dropped this frame's gaze. Only LEAP has a gate.
    pub gaze_refused: bool,

    /// Whether the cheek puff model ran on this frame too. `None` without one.
    pub cheek_ran: Option<bool>,
}

impl CameraValues {
    /// Values without landmarks.
    pub fn new(role: CameraRole, frame: RawFrame) -> Self {
        Self {
            role,
            frame,
            landmarks: None,
            gaze_refused: false,
            cheek_ran: None,
        }
    }
}

/// One model type's input and output handling.
pub trait Adapter: Send {
    /// Runs the model for what's new in `input` and adds the raw values to `out`.
    ///
    /// Non-finite outputs are left out: one NaN sticks in a filter's state for good.
    fn run(
        &mut self,
        session: &mut ModelSession,
        input: &Input<'_>,
        out: &mut Vec<CameraValues>,
    ) -> Result<(), RuntimeError>;

    /// Why the cheek puff model isn't in use, once after it failed to open or stopped
    /// working. Only the face type has such a model.
    fn take_cheek_error(&mut self) -> Option<String> {
        None
    }
}

/// Checks that a session has the shape its type needs, and makes its adapter.
pub fn create(kind: ModelKind, session: &ModelSession) -> Result<Box<dyn Adapter>, RuntimeError> {
    Ok(match kind {
        ModelKind::BabbleFace => Box::new(FaceAdapter::new(session)?),
        ModelKind::EtvrLeap => Box::new(LeapAdapter::new(session)?),
        ModelKind::EtvrNext => Box::new(NextAdapter::new(session)?),
    })
}

/// Makes the adapter of the face type with `cheek`, a second face model's file, for
/// puffs of one cheek. A file that can't be used isn't an error here: the adapter works
/// without it and says why in [`Adapter::take_cheek_error`].
pub fn create_face_with_cheek(
    session: &ModelSession,
    cheek: &[u8],
    options: SessionOptions,
) -> Result<Box<dyn Adapter>, RuntimeError> {
    let face = FaceAdapter::new(session)?;

    Ok(Box::new(face.with_cheek_model(cheek, options)))
}

/// Checks `[1, channels, side, side]`, with a batch size the file may leave free.
/// A dimension is free where the file says -1. Returns the side.
pub(crate) fn check_input(
    session: &ModelSession,
    what: &str,
    channels: i64,
    side: Option<i64>,
) -> Result<usize, RuntimeError> {
    let shape = session.input()?.shape;

    let fits = match shape.as_slice() {
        [batch, found_channels, height, width] => {
            (*batch == 1 || *batch == -1)
                && *found_channels == channels
                && height == width
                && *height > 0
                && side.is_none_or(|side| side == *height)
        }
        _ => false,
    };

    if !fits {
        let wanted = side.map_or("N".to_owned(), |side| side.to_string());

        return Err(RuntimeError::Unsupported(format!(
            "this file isn't {what}: it needs an input of 1 x {channels} x {wanted} x {wanted}, and the file has {shape:?}"
        )));
    }

    usize::try_from(shape[2]).map_err(|_| RuntimeError::Unsupported(format!("bad shape {shape:?}")))
}

/// Checks that the last output dimension is `count`, or left free by the file. A
/// free one is checked again on each run.
pub(crate) fn check_output(
    session: &ModelSession,
    what: &str,
    count: i64,
) -> Result<(), RuntimeError> {
    let shape = session.output_shape()?;

    match shape.last() {
        Some(&last) if last == count || last == -1 => Ok(()),
        _ => Err(RuntimeError::Unsupported(format!(
            "this file isn't {what}: it needs {count} output values, and the file has {shape:?}"
        ))),
    }
}

/// Fails unless a run returned the expected number of values.
pub(crate) fn check_len(values: &[f32], count: usize) -> Result<(), RuntimeError> {
    if values.len() == count {
        Ok(())
    } else {
        Err(RuntimeError::Unsupported(format!(
            "the model returned {} values, {count} are needed",
            values.len()
        )))
    }
}

/// Sets a value unless it's NaN or infinite.
pub(crate) fn set_finite(frame: &mut RawFrame, def: &AxisDef, value: f32) {
    if value.is_finite() {
        frame.set(def.item, def.side, def.axis, value);
    }
}
