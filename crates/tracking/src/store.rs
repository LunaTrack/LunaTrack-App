//! The tracking models the user imported, which model each slot runs, and the
//! options of each slot. The settings live in `tracking.json` in the state folder,
//! and the model files in a folder of their own.
//!
//! Nothing here starts a thread or touches Tauri. The app holds the store behind
//! its own lock.

use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use calib::ItemCalib;
use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::adapter::{self, ModelKind, TrackingSlot};
use crate::leap;
use crate::osc::OutputSettings;
use crate::runtime::{ModelSession, Provider, RuntimeError, SessionOptions};

/// The largest model accepted. The largest known one is 23.7 MB.
pub const MAX_MODEL_BYTES: u64 = 64 * 1024 * 1024;

/// The most threads one CPU run may use.
pub const MAX_CPU_THREADS: u32 = 8;

/// Name of the settings file in the state folder.
const FILE_NAME: &str = "tracking.json";

/// Suffix of the temporary file used for atomic saves.
const TEMP_SUFFIX: &str = ".tmp";

/// Suffix of a settings file that could not be read.
const CORRUPT_SUFFIX: &str = ".corrupt";

/// Extension of the stored model files.
const MODEL_EXTENSION: &str = "onnx";

/// Both slots, in the order they are shown.
const SLOTS: [TrackingSlot; 2] = [TrackingSlot::Eye, TrackingSlot::Face];

/// Makes ids unique within one run, even when two imports share a clock tick.
static COUNTER: AtomicU64 = AtomicU64::new(0);

/// Why a model couldn't be read, stored or selected. Each message is for the user.
#[derive(Debug, Error)]
pub enum StoreError {
    #[error("this file is {size} bytes, and a model can be at most 64 MB")]
    TooBig { size: u64 },

    /// A message naming what failed.
    #[error("{0}")]
    Io(String),

    #[error("{0}")]
    Refused(RuntimeError),

    #[error("this model no longer exists")]
    UnknownModel,

    #[error("this model can't run in that slot")]
    WrongSlot,

    #[error("the cheek puff model can't be the face model itself")]
    SameModel,
}

/// A model the user imported.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelEntry {
    /// Names the stored file, so it is unique and safe in a file name.
    pub id: String,
    pub kind: ModelKind,

    /// The file's stem, unique in the list, and what the user sees.
    pub name: String,

    /// The imported file's own name.
    pub file_name: String,
    pub size_bytes: u64,

    /// Unix seconds.
    pub imported_at: u64,

    /// The version of LunaTrack-LEAP this is, which the UI compares with the newest
    /// release. `None` for every other model.
    pub version: Option<String>,
}

/// A model file that passed the checks of [`check_model`].
#[derive(Debug)]
pub struct CheckedModel {
    pub bytes: Vec<u8>,

    /// See [`ModelEntry::version`].
    pub version: Option<String>,
}

/// Where a slot's model runs.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Processor {
    #[default]
    Auto,
    Cpu,
    Gpu,
}

impl Processor {
    /// The provider a model is opened on. Auto runs on the CPU for now, so it is the
    /// same as Cpu until measuring is added.
    pub fn provider(self) -> Provider {
        match self {
            Self::Auto | Self::Cpu => Provider::Cpu,
            Self::Gpu => Provider::DirectMl,
        }
    }
}

/// What one slot runs, and how.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct SlotSettings {
    /// The selected model's id, or `None` for an empty slot.
    pub model_id: Option<String>,
    pub processor: Processor,
    pub cpu_threads: u32,
}

impl Default for SlotSettings {
    fn default() -> Self {
        Self {
            model_id: None,
            processor: Processor::Auto,
            cpu_threads: 1,
        }
    }
}

/// The model type whose calibration each slot's items hold. Each is `None` until
/// its slot first has a model.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct CalibratedKinds {
    pub eye: Option<ModelKind>,
    pub face: Option<ModelKind>,
}

impl CalibratedKinds {
    /// The type a slot's calibration belongs to.
    fn get(self, slot: TrackingSlot) -> Option<ModelKind> {
        match slot {
            TrackingSlot::Eye => self.eye,
            TrackingSlot::Face => self.face,
        }
    }

    /// Sets the type a slot's calibration belongs to.
    fn set(&mut self, slot: TrackingSlot, kind: ModelKind) {
        match slot {
            TrackingSlot::Eye => self.eye = Some(kind),
            TrackingSlot::Face => self.face = Some(kind),
        }
    }
}

/// Everything the store keeps. Missing fields take their defaults and unknown ones
/// are ignored, so an older or newer file still loads.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct TrackingSettings {
    pub models: Vec<ModelEntry>,
    pub eye: SlotSettings,
    pub face: SlotSettings,

    /// A second face model that reads one-sided cheek puffs for the face slot's
    /// model, or `None` to do without.
    pub cheek_model_id: Option<String>,

    /// The model type `calibration.json`'s items of each slot belong to.
    pub calibrated: CalibratedKinds,

    /// Calibrations of model types not in use, per type and item. Switching back to
    /// a type brings its calibration back, because the raw values of each type
    /// have their own scale.
    pub calibration_stash: BTreeMap<ModelKind, BTreeMap<String, ItemCalib>>,

    /// Where calibrated values are sent over OSC, and whether they are.
    pub output: OutputSettings,

    /// Whether NEXT eyelid calibrations were cleared for the squeeze change. NEXT
    /// lids now count a squeeze, so calibrations from before no longer fit.
    pub next_lid_squeeze: bool,

    /// Whether LEAP gaze calibrations were cleared for the sign change. LEAP gaze
    /// now has one fixed sign for a picture that shows the eye as someone facing the
    /// user sees it, so calibrations made before are mirrored.
    pub leap_gaze_sign: bool,

    /// Whether LEAP eyelid calibrations were cleared for the lid ratio. LEAP lids are
    /// now the eye aspect ratio instead of a distance, a scale old values don't fit.
    pub leap_lid_ratio: bool,
}

/// Reads a model file and checks that its slot can run it. Refuses a file over
/// [`MAX_MODEL_BYTES`] before reading a byte of it.
///
/// Runs without the store's lock, because opening a model can take seconds.
pub fn read_model_file(path: &Path, kind: ModelKind) -> Result<CheckedModel, StoreError> {
    let size = fs::metadata(path)
        .map_err(|error| io_error(&format!("cannot read {}", file_label(path)), &error))?
        .len();

    if size > MAX_MODEL_BYTES {
        return Err(StoreError::TooBig { size });
    }

    // One byte past the limit is read, so a file that grew since the check is refused too.
    let mut bytes = Vec::new();
    File::open(path)
        .and_then(|file| file.take(MAX_MODEL_BYTES + 1).read_to_end(&mut bytes))
        .map_err(|error| io_error(&format!("cannot read {}", file_label(path)), &error))?;

    check_model(bytes, kind)
}

/// Checks that a model file's slot can run it, and reads its version. As slow as
/// [`read_model_file`].
pub fn check_model(bytes: Vec<u8>, kind: ModelKind) -> Result<CheckedModel, StoreError> {
    let size = u64::try_from(bytes.len()).unwrap_or(u64::MAX);
    if size > MAX_MODEL_BYTES {
        return Err(StoreError::TooBig { size });
    }

    // The check runs on the CPU with one thread, so it needs no GPU and stays cheap.
    let options = SessionOptions {
        provider: Provider::Cpu,
        cpu_threads: 1,
    };
    let session = ModelSession::from_memory(&bytes, options).map_err(StoreError::Refused)?;

    // This fails for a file of another type, and says what the file has instead.
    adapter::create(kind, &session).map_err(StoreError::Refused)?;

    let version = match kind {
        ModelKind::EtvrLeap => leap::release_version(&session).map_err(StoreError::Refused)?,
        ModelKind::EtvrNext | ModelKind::BabbleFace => None,
    };

    Ok(CheckedModel { bytes, version })
}

/// The imported models and the settings of both slots, saved in the state folder.
pub struct ModelStore {
    state_dir: PathBuf,
    models_dir: PathBuf,
    settings: TrackingSettings,
}

impl ModelStore {
    /// Reads the settings from `state_dir`. A missing file gives the defaults, and an
    /// unreadable one is set aside so the next save can't destroy it.
    pub fn load(state_dir: &Path, models_dir: &Path) -> Self {
        let mut settings = read_settings(state_dir);
        sanitize(&mut settings);

        Self {
            state_dir: state_dir.to_path_buf(),
            models_dir: models_dir.to_path_buf(),
            settings,
        }
    }

    /// The settings as they are now.
    pub fn settings(&self) -> &TrackingSettings {
        &self.settings
    }

    /// Stores an imported model, and selects it if its slot is empty.
    pub fn add(
        &mut self,
        model: &CheckedModel,
        kind: ModelKind,
        file_name: &str,
    ) -> Result<ModelEntry, StoreError> {
        let id = new_id();
        let path = self.model_path(&id);

        // The file goes in before the settings name it, so a name never points at nothing.
        write_atomic(&path, &model.bytes)
            .map_err(|error| io_error("cannot save the model file", &error))?;

        let entry = ModelEntry {
            id: id.clone(),
            kind,
            name: unique_name(&self.settings.models, &file_stem(file_name)),
            file_name: file_label(Path::new(file_name)),
            size_bytes: u64::try_from(model.bytes.len()).unwrap_or(u64::MAX),
            imported_at: now_secs(),
            version: model.version.clone(),
        };

        let mut next = self.settings.clone();
        next.models.push(entry.clone());

        let slot = slot_mut(&mut next, kind.slot());
        if slot.model_id.is_none() {
            slot.model_id = Some(id);
        }

        if let Err(error) = self.commit(next) {
            // Without its settings entry the file is unreachable, so it is removed.
            let _ = fs::remove_file(&path);

            return Err(error);
        }

        Ok(entry)
    }

    /// Forgets a model, clears any slot that selected it, and deletes its file.
    pub fn remove(&mut self, id: &str) -> Result<(), StoreError> {
        if find(&self.settings.models, id).is_none() {
            return Err(StoreError::UnknownModel);
        }

        let mut next = self.settings.clone();
        next.models.retain(|entry| entry.id != id);

        for slot in SLOTS {
            let settings = slot_mut(&mut next, slot);
            if settings.model_id.as_deref() == Some(id) {
                settings.model_id = None;
            }
        }

        if next.cheek_model_id.as_deref() == Some(id) {
            next.cheek_model_id = None;
        }

        self.commit(next)?;

        // The settings no longer name the file, so a missing file is fine.
        match fs::remove_file(self.model_path(id)) {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
            Err(error) => Err(io_error("cannot delete the model file", &error)),
        }
    }

    /// Selects a model for a slot, or empties the slot with `None`. The cheek puff model
    /// is cleared when it becomes the face slot's own.
    pub fn select(&mut self, slot: TrackingSlot, id: Option<&str>) -> Result<(), StoreError> {
        let model_id = match id {
            Some(id) => {
                let entry = find(&self.settings.models, id).ok_or(StoreError::UnknownModel)?;
                if entry.kind.slot() != slot {
                    return Err(StoreError::WrongSlot);
                }

                Some(id.to_owned())
            }
            None => None,
        };

        let mut next = self.settings.clone();
        if slot == TrackingSlot::Face && next.cheek_model_id == model_id {
            next.cheek_model_id = None;
        }
        slot_mut(&mut next, slot).model_id = model_id;

        self.commit(next)
    }

    /// Chooses the face model that reads one-sided cheek puffs, or none with `None`.
    pub fn select_cheek(&mut self, id: Option<&str>) -> Result<(), StoreError> {
        if let Some(id) = id {
            let entry = find(&self.settings.models, id).ok_or(StoreError::UnknownModel)?;

            if entry.kind != ModelKind::BabbleFace {
                return Err(StoreError::WrongSlot);
            }
            if self.settings.face.model_id.as_deref() == Some(id) {
                return Err(StoreError::SameModel);
            }
        }

        let mut next = self.settings.clone();
        next.cheek_model_id = id.map(str::to_owned);

        self.commit(next)
    }

    /// Sets how a slot runs. Threads are clamped to `1..=MAX_CPU_THREADS`.
    pub fn set_options(
        &mut self,
        slot: TrackingSlot,
        processor: Processor,
        cpu_threads: u32,
    ) -> Result<(), StoreError> {
        let mut next = self.settings.clone();

        let settings = slot_mut(&mut next, slot);
        settings.processor = processor;
        settings.cpu_threads = clamp_threads(cpu_threads);

        self.commit(next)
    }

    /// Sets where calibrated values are sent. The caller checks the settings first.
    pub fn set_output(&mut self, output: OutputSettings) -> Result<(), StoreError> {
        let mut next = self.settings.clone();
        next.output = output;

        self.commit(next)
    }

    /// Finishes the one-time NEXT eyelid clearing: drops the saved eyelid of the NEXT
    /// type and records that the clearing ran. Returns whether a saved eyelid was
    /// dropped. The caller clears the live eyelid first, so a failure here leaves the
    /// flag unset and the clearing runs again on the next start.
    pub fn finish_next_lid_squeeze(&mut self) -> Result<bool, StoreError> {
        self.finish_clearing(ModelKind::EtvrNext, "eyelid", |settings| {
            settings.next_lid_squeeze = true;
        })
    }

    /// Finishes the one-time LEAP gaze clearing: drops the saved gaze of the LEAP
    /// type and records that the clearing ran. Returns whether a saved gaze was
    /// dropped. The caller clears the live gaze first, so a failure here leaves the
    /// flag unset and the clearing runs again on the next start.
    pub fn finish_leap_gaze_sign(&mut self) -> Result<bool, StoreError> {
        self.finish_clearing(ModelKind::EtvrLeap, "gaze", |settings| {
            settings.leap_gaze_sign = true;
        })
    }

    /// Finishes the one-time LEAP eyelid clearing: drops the saved eyelid of the LEAP
    /// type and records that the clearing ran, like [`Self::finish_leap_gaze_sign`].
    pub fn finish_leap_lid_ratio(&mut self) -> Result<bool, StoreError> {
        self.finish_clearing(ModelKind::EtvrLeap, "eyelid", |settings| {
            settings.leap_lid_ratio = true;
        })
    }

    /// Drops `item` from the saved calibration of `kind`, sets the flag with `mark`,
    /// and saves. Returns whether there was a saved item to drop.
    fn finish_clearing(
        &mut self,
        kind: ModelKind,
        item: &str,
        mark: impl FnOnce(&mut TrackingSettings),
    ) -> Result<bool, StoreError> {
        let mut next = self.settings.clone();

        let stash = next.calibration_stash.entry(kind).or_default();
        let dropped = stash.remove(item).is_some();

        if stash.is_empty() {
            next.calibration_stash.remove(&kind);
        }

        mark(&mut next);

        self.commit(next)?;

        Ok(dropped)
    }

    /// The model a slot runs, if it has one.
    pub fn selected(&self, slot: TrackingSlot) -> Option<&ModelEntry> {
        let id = self.slot_settings(slot).model_id.as_deref()?;

        find(&self.settings.models, id).filter(|entry| entry.kind.slot() == slot)
    }

    /// The model type a slot's calibration belongs to, if the slot has had a model.
    pub fn calibrated(&self, slot: TrackingSlot) -> Option<ModelKind> {
        self.settings.calibrated.get(slot)
    }

    /// Records that a slot's calibration belongs to `kind`, without moving any
    /// values. Used for the first model of a slot, which keeps the calibration it
    /// finds.
    pub fn adopt_calibration(
        &mut self,
        slot: TrackingSlot,
        kind: ModelKind,
    ) -> Result<(), StoreError> {
        if kind.slot() != slot {
            return Err(StoreError::WrongSlot);
        }

        let mut next = self.settings.clone();
        next.calibrated.set(slot, kind);

        self.commit(next)
    }

    /// The saved calibration of a model type that is not in use, if there is one.
    pub fn stashed(&self, kind: ModelKind) -> Option<&BTreeMap<String, ItemCalib>> {
        self.settings.calibration_stash.get(&kind)
    }

    /// Completes a switch of a slot from `from` to `to`: stores `current`, the
    /// calibration the switch took out, under `from`, drops the saved one of `to`
    /// (its values are live now), and records `to` as the slot's calibration.
    pub fn finish_switch(
        &mut self,
        slot: TrackingSlot,
        from: ModelKind,
        current: BTreeMap<String, ItemCalib>,
        to: ModelKind,
    ) -> Result<(), StoreError> {
        if to.slot() != slot {
            return Err(StoreError::WrongSlot);
        }

        let mut next = self.settings.clone();
        next.calibration_stash.insert(from, current);
        next.calibration_stash.remove(&to);
        next.calibrated.set(slot, to);

        self.commit(next)
    }

    /// The options of a slot.
    pub fn slot_settings(&self, slot: TrackingSlot) -> &SlotSettings {
        match slot {
            TrackingSlot::Eye => &self.settings.eye,
            TrackingSlot::Face => &self.settings.face,
        }
    }

    /// Reads the stored file of a slot's model, without checking it again. `None`
    /// when the slot has no model.
    pub fn read_selected(&self, slot: TrackingSlot) -> Option<Result<Vec<u8>, StoreError>> {
        Some(self.read_stored(self.selected(slot)?))
    }

    /// Reads the stored file of the cheek puff model, without checking it again. `None`
    /// when there is none.
    pub fn read_cheek(&self) -> Option<Result<Vec<u8>, StoreError>> {
        let id = self.settings.cheek_model_id.as_deref()?;

        Some(self.read_stored(find(&self.settings.models, id)?))
    }

    /// Reads a model's stored file.
    fn read_stored(&self, entry: &ModelEntry) -> Result<Vec<u8>, StoreError> {
        fs::read(self.model_path(&entry.id)).map_err(|error| {
            io_error(
                &format!("the stored file of {} can't be read", entry.name),
                &error,
            )
        })
    }

    /// Where a model's file is.
    fn model_path(&self, id: &str) -> PathBuf {
        self.models_dir.join(format!("{id}.{MODEL_EXTENSION}"))
    }

    /// Saves `next` and keeps it, or keeps the current settings when saving fails.
    fn commit(&mut self, next: TrackingSettings) -> Result<(), StoreError> {
        let text = serde_json::to_string_pretty(&next).map_err(|error| {
            StoreError::Io(format!("cannot save the tracking settings: {error}"))
        })?;

        write_atomic(&self.state_dir.join(FILE_NAME), text.as_bytes())
            .map_err(|error| io_error("cannot save the tracking settings", &error))?;

        self.settings = next;

        Ok(())
    }
}

/// Reads the settings file. A file that can't be read is moved aside, and the
/// defaults are used. This crate has no logger, so the move is not reported.
fn read_settings(dir: &Path) -> TrackingSettings {
    let path = dir.join(FILE_NAME);

    match fs::read_to_string(&path) {
        Ok(text) => match serde_json::from_str::<TrackingSettings>(&text) {
            Ok(settings) => return settings,
            Err(_) => move_aside(&path),
        },
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(_) => move_aside(&path),
    }

    TrackingSettings::default()
}

/// Renames a file that can't be used, so the next save can't destroy it.
fn move_aside(path: &Path) {
    let corrupt = with_suffix(path, CORRUPT_SUFFIX);

    // An older .corrupt file is replaced; removing it first makes the rename work everywhere.
    let _ = fs::remove_file(&corrupt);
    let _ = fs::rename(path, &corrupt);
}

/// Drops what can't be used: entries whose id can't name a file, selections that
/// name no model or a model of another slot, a cheek puff model that can't be one, thread counts out of range, and output
/// settings that fail their checks.
fn sanitize(settings: &mut TrackingSettings) {
    // An id is removed from the file's path, so only the ids this module makes are kept.
    settings.models.retain(|entry| is_valid_id(&entry.id));

    // Output settings that no longer pass the checks go back to the defaults.
    settings.output = settings.output.clone().normalized().unwrap_or_default();

    for slot in SLOTS {
        let usable = slot_ref(settings, slot)
            .model_id
            .as_deref()
            .and_then(|id| find(&settings.models, id))
            .is_some_and(|entry| entry.kind.slot() == slot);

        let settings_of_slot = slot_mut(settings, slot);
        if !usable {
            settings_of_slot.model_id = None;
        }
        settings_of_slot.cpu_threads = clamp_threads(settings_of_slot.cpu_threads);
    }

    let cheek_usable = settings
        .cheek_model_id
        .as_deref()
        .and_then(|id| find(&settings.models, id))
        .is_some_and(|entry| {
            entry.kind == ModelKind::BabbleFace
                && settings.face.model_id.as_deref() != Some(&*entry.id)
        });

    if !cheek_usable {
        settings.cheek_model_id = None;
    }
}

/// Whether an id is one this module makes: hex digits and dashes only.
fn is_valid_id(id: &str) -> bool {
    !id.is_empty()
        && id
            .bytes()
            .all(|byte| byte.is_ascii_hexdigit() || byte == b'-')
}

/// A new id: the time in nanoseconds and a counter, in lowercase hex.
fn new_id() -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_nanos());
    let count = COUNTER.fetch_add(1, Ordering::Relaxed);

    format!("{nanos:x}-{count:x}")
}

/// The name of an imported model: `base`, or `base (2)`, `base (3)` and so on when
/// that name is taken.
fn unique_name(models: &[ModelEntry], base: &str) -> String {
    let taken = |name: &str| models.iter().any(|entry| entry.name == name);

    if !taken(base) {
        return base.to_owned();
    }

    (2..)
        .map(|number| format!("{base} ({number})"))
        .find(|name| !taken(name))
        .unwrap_or_else(|| base.to_owned())
}

/// The file name without its extension, or a fallback when there is none.
fn file_stem(file_name: &str) -> String {
    Path::new(file_name)
        .file_stem()
        .and_then(|stem| stem.to_str())
        .filter(|stem| !stem.is_empty())
        .unwrap_or("model")
        .to_owned()
}

/// The last part of a path, for showing to the user.
fn file_label(path: &Path) -> String {
    path.file_name().map_or_else(
        || path.display().to_string(),
        |name| name.to_string_lossy().into_owned(),
    )
}

/// Unix seconds now, or zero when the clock is before 1970.
fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_secs())
}

fn clamp_threads(threads: u32) -> u32 {
    threads.clamp(1, MAX_CPU_THREADS)
}

fn find<'a>(models: &'a [ModelEntry], id: &str) -> Option<&'a ModelEntry> {
    models.iter().find(|entry| entry.id == id)
}

fn slot_ref(settings: &TrackingSettings, slot: TrackingSlot) -> &SlotSettings {
    match slot {
        TrackingSlot::Eye => &settings.eye,
        TrackingSlot::Face => &settings.face,
    }
}

fn slot_mut(settings: &mut TrackingSettings, slot: TrackingSlot) -> &mut SlotSettings {
    match slot {
        TrackingSlot::Eye => &mut settings.eye,
        TrackingSlot::Face => &mut settings.face,
    }
}

fn io_error(context: &str, error: &io::Error) -> StoreError {
    StoreError::Io(format!("{context}: {error}"))
}

fn with_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(suffix);

    PathBuf::from(name)
}

/// Writes a file through a temporary one, so a crash never leaves half of it.
fn write_atomic(path: &Path, bytes: &[u8]) -> io::Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }

    let temp = with_suffix(path, TEMP_SUFFIX);
    let written = fs::write(&temp, bytes).and_then(|()| fs::rename(&temp, path));

    if written.is_err() {
        // The temporary file must not stay behind.
        let _ = fs::remove_file(&temp);
    }

    written
}
