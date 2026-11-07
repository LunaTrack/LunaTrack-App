//! Parameter model of the two configure domains (`CONFIG_PARAMS.md`).
//!
//! The simulator keeps the values of both domains and implements the four
//! operations of `CONTROL_UDP.md` ("Configure requests") on them. There is no
//! AG32 or sensor behind the values, so most parameters are stored only; the
//! control thread reads the few that have an effect (name, discovery,
//! encryption policy, log forwarding).
//!
//! Decisions that the specification leaves open:
//!
//! - Defaults that the hardware rounds are stored rounded, so a `GET` before
//!   any `SET` already shows the achieved `XCLK_KHZ` (24,615) and an exposure
//!   in whole rows.
//! - The exposure row time is `2,000,000 / XCLK_KHZ` microseconds (1,000 pixel
//!   clocks at PCLK = XCLK / 2). It does not follow `HBLANK_PIXELS`.
//! - Turbo mode (`TURBO_ENABLE`) forces the camera clock to 27,826 kHz for the
//!   frame timing, but `XCLK_KHZ` itself is still stored and reported with
//!   its own rounding. `FRAME_RATE`, `FRAME_RATE_MAX` and `READOUT_MODE` are
//!   computed on every `GET` by the frame-rate planner of the firmware
//!   ([`crate::timing`]) from the values in effect; a Standard camera at the
//!   default blanking runs at 24.6 frames per second.
//! - `FPS_TARGET` is 0 or 30 to 200, and a value above 60 needs `FPS_UNLOCK`
//!   in the same request or before it; the request is refused naming the
//!   `FPS_TARGET` entry, or the `FPS_UNLOCK` entry when it has none.
//! - Validation runs in classes: shape and range errors (`INVALID_PARAM`) win
//!   over `DENIED`, which wins over `INVALID_STATE`; inside a class the first
//!   offending entry is reported.
//! - A `RESET` that names targets echoes those entries in its reply (value 0),
//!   because a full expansion would not fit in one datagram.
//! - The saved values stand in for NVS: `reboot` reloads them, so a volatile
//!   `SET` is lost across `REBOOT` but a saved one survives.

use std::collections::BTreeMap;

use protocol::{
    CAPTURE_PARAMS, CONFIRM_VALUE, ConfigEntry, ConfigOp, Configure, DEVICE_PARAMS, MAX_NAME_BYTES,
    PARAM_WILDCARD, ParamDef, ParamKind as Kind, ReasonCode, TARGET_GLOBAL, TARGET_STRING,
    capture_param as cp, device_param as dp,
};

use crate::timing::{
    FPS_TARGET_LOCKED_MAX, FPS_TARGET_MIN, TURBO_PCLK_HZ, TimingCamera, TimingInputs, TimingPlan,
    fps_max_x100, plan_timing,
};

/// Cameras with their own parameters.
const CAMERAS: u8 = 3;

/// `detail` of a `NACK` that names no entry.
pub(crate) const NO_DETAIL: u8 = 0xFF;

/// PLL output that the camera clock divider divides (kHz): `PLLVCO 640`.
const PLL_KHZ: i32 = 640_000;

/// Highest camera clock the FPGA constraint allows (kHz).
const XCLK_LIMIT_KHZ: i32 = 28_000;

/// Eye-safety limit of the IR duty (per mille).
const LED_DUTY_LIMIT: i32 = 500;

/// Pixel clocks per sensor row at the default blanking.
const ROW_PCLKS: i32 = 1000;

/// Chip id that a GC0308 answers.
const SENSOR_CHIP_ID: i32 = 0x9B;

use Kind::{Camera, Global, Text};

/// The two configure domains.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Domain {
    /// `CONFIGURE_CAPTURE`.
    Capture,

    /// `CONFIGURE_DEVICE`.
    Device,
}

impl Domain {
    /// Short lower-case name for log lines.
    fn label(self) -> &'static str {
        match self {
            Self::Capture => "capture",
            Self::Device => "device",
        }
    }

    /// The parameter table of the domain.
    fn defs(self) -> &'static [ParamDef] {
        match self {
            Self::Capture => CAPTURE_PARAMS,
            Self::Device => DEVICE_PARAMS,
        }
    }

    /// Every target the domain has, as a `RESET` wildcard can name them.
    fn targets(self) -> &'static [u8] {
        match self {
            Self::Capture => &[TARGET_GLOBAL, 0, 1, 2],
            Self::Device => &[TARGET_GLOBAL],
        }
    }

    /// The definition of parameter `id`.
    fn find(self, id: u8) -> Option<&'static ParamDef> {
        self.defs().iter().find(|def| def.id == id)
    }
}

/// Why a configure request is refused: the `NACK` fields.
#[derive(Debug)]
pub(crate) struct Failure {
    pub reason: ReasonCode,
    pub detail: u8,
    pub text: &'static str,
}

impl Failure {
    /// A failure at entry `index`.
    fn at(reason: ReasonCode, index: usize, text: &'static str) -> Self {
        Self {
            reason,
            detail: u8::try_from(index).unwrap_or(NO_DETAIL),
            text,
        }
    }
}

/// What a successful configure request did.
#[derive(Debug)]
pub(crate) struct Applied {
    /// The `ACK` result: the values now in effect.
    pub reply: Configure,

    /// Previous and new `DATA_ENCRYPTION` when this request lowered it.
    pub policy_lowered: Option<(u8, u8)>,

    /// One line per change, for the debug log.
    pub notes: Vec<String>,
}

/// The values of one domain.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Values {
    /// `(param, target)` to value.
    numeric: BTreeMap<(u8, u8), i32>,

    /// `DEVICE_NAME`; empty in the capture domain.
    name: String,
}

impl Values {
    /// Value of `param` on `target` (0 when the table has no such entry).
    fn get(&self, param: u8, target: u8) -> i32 {
        self.numeric.get(&(param, target)).copied().unwrap_or(0)
    }

    /// The settings of `camera` that its frame timing depends on.
    fn timing_camera(&self, camera: u8) -> TimingCamera {
        TimingCamera {
            roi_scale: self.get(cp::ROI_SCALE, camera),
            fps_target: self.get(cp::FPS_TARGET, camera),
            fps_unlock: self.get(cp::FPS_UNLOCK, camera),
            hblank: self.get(cp::HBLANK_PIXELS, camera),
            vblank: self.get(cp::VBLANK_ROWS, camera),
        }
    }

    /// The frame-rate plan of `camera` with the values in effect. Under turbo
    /// the PCLK is the turbo one; otherwise it is half the achieved `XCLK_KHZ`.
    fn timing_plan(&self, camera: u8) -> TimingPlan {
        let turbo = self.get(cp::TURBO_ENABLE, TARGET_GLOBAL) != 0;
        // From the divider rather than the kHz figure, which is truncated: the
        // firmware plans with the exact clock (12,307,692 Hz at the default).
        let divider = xclk_divider(self.get(cp::XCLK_KHZ, TARGET_GLOBAL));
        let pclk_standard_hz = (PLL_KHZ as u32 * 1000) / divider as u32 / 2;

        let inputs = TimingInputs {
            turbo,
            pclk_hz: if turbo {
                TURBO_PCLK_HZ
            } else {
                pclk_standard_hz
            },
            pclk_standard_hz,
            hb_margin: 0,
        };

        plan_timing(&self.timing_camera(camera), &inputs)
    }

    /// The factory defaults of `domain`, rounded the way the hardware does.
    fn factory(domain: Domain, name: &str) -> Self {
        let mut numeric = BTreeMap::new();

        for def in domain.defs() {
            // RAW_REG and the read-only parameters hold no value of their own.
            if def.read_only || def.kind == Text || def.id == cp::RAW_REG {
                continue;
            }

            let targets: Vec<u8> = match def.kind {
                Camera => (0..CAMERAS).collect(),
                _ => vec![TARGET_GLOBAL],
            };
            for target in targets {
                numeric.insert((def.id, target), settle(domain, def.id, def.default));
            }
        }

        let mut values = Self {
            numeric,
            name: name.to_owned(),
        };

        // The default exposure is rounded to rows at the default clock.
        if domain == Domain::Capture {
            let xclk = values.get(cp::XCLK_KHZ, TARGET_GLOBAL);
            for camera in 0..CAMERAS {
                let exposure = values.get(cp::EXPOSURE_US, camera);
                values
                    .numeric
                    .insert((cp::EXPOSURE_US, camera), round_exposure(exposure, xclk));
            }
        }

        values
    }
}

/// The highest `WIFI_TX_POWER` of a `WIFI_BAND` value: 19 dBm on 2.4 GHz alone, 18
/// dBm when the station can be on 5 GHz.
fn tx_power_limit(band: i32) -> i32 {
    if band == 1 { 19 } else { 18 }
}

/// Applies the hardware rounding that does not depend on other parameters.
fn settle(domain: Domain, param: u8, value: i32) -> i32 {
    // Parameter numbers repeat across the domains, so the domain decides.
    match (domain, param) {
        (Domain::Capture, cp::XCLK_KHZ) => achieved_xclk(value),
        (Domain::Capture, cp::LED_DUTY) => value.min(LED_DUTY_LIMIT),
        _ => value,
    }
}

/// The PLL divider N for a camera clock request: 640 MHz / N rounded to
/// nearest, raised by one when PCLK would exceed its limit.
fn xclk_divider(requested: i32) -> i32 {
    let requested = requested.max(1);
    let mut divider = (2 * PLL_KHZ + requested) / (2 * requested);

    if PLL_KHZ / divider > XCLK_LIMIT_KHZ {
        divider += 1;
    }

    divider
}

/// Camera clock the PLL divider achieves for a request (kHz, truncated).
fn achieved_xclk(requested: i32) -> i32 {
    PLL_KHZ / xclk_divider(requested)
}

/// Exposure rounded to whole sensor rows at the achieved `xclk_khz`.
fn round_exposure(value: i32, xclk_khz: i32) -> i32 {
    // One row is ROW_PCLKS pixel clocks and PCLK = XCLK / 2.
    let row_us = f64::from(ROW_PCLKS) * 2000.0 / f64::from(xclk_khz.max(1));
    let rows = (f64::from(value) / row_us).round().max(1.0);

    (rows * row_us).round() as i32
}

/// Centred `ROI_X` for a scale.
fn roi_x_centre(scale: i32) -> i32 {
    if scale == 0 { 48 } else { 208 }
}

/// Centred `ROI_Y` for a scale.
fn roi_y_centre(scale: i32) -> i32 {
    if scale == 0 { 8 } else { 128 }
}

/// Largest `ROI_X` for a scale.
fn roi_x_max(scale: i32) -> i32 {
    if scale == 0 { 96 } else { 416 }
}

/// Largest `ROI_Y` for a scale.
fn roi_y_max(scale: i32) -> i32 {
    if scale == 0 { 16 } else { 256 }
}

/// Whether `value` is valid for `def` (the static range only).
fn in_range(def: &ParamDef, value: i32) -> bool {
    if def.id == cp::ANTI_BANDING {
        return matches!(value, 0 | 50 | 60);
    }

    // A turbo camera runs at 30 frames per second or more; 0 is Standard.
    if def.id == cp::FPS_TARGET {
        return value == 0 || (FPS_TARGET_MIN..=def.max).contains(&value);
    }

    (def.min..=def.max).contains(&value)
}

/// Resolves a numeric entry to its definition: the parameter must exist, be a
/// numeric one, fit the target and, when `writing`, not be read-only.
fn resolve(
    domain: Domain,
    param: u8,
    target: u8,
    writing: bool,
) -> Result<&'static ParamDef, &'static str> {
    let def = domain.find(param).ok_or("unknown parameter")?;

    match def.kind {
        Text => return Err("string parameter needs a string entry"),
        Global if target != TARGET_GLOBAL => return Err("wrong target"),
        Camera if target >= CAMERAS => return Err("wrong target"),
        _ => {}
    }
    if writing && def.read_only {
        return Err("read-only parameter");
    }

    Ok(def)
}

/// Resolves a string entry to its definition.
fn resolve_text(domain: Domain, param: u8) -> Result<&'static ParamDef, &'static str> {
    let def = domain.find(param).ok_or("unknown parameter")?;

    if def.kind == Text {
        Ok(def)
    } else {
        Err("numeric parameter needs a numeric entry")
    }
}

/// A parameter an entry of a `SET` changed, with the entry's position.
struct Touch {
    index: usize,
    def: &'static ParamDef,
    target: u8,
}

/// A `RAW_REG` write waiting for the checks to pass.
struct RawWrite {
    index: usize,
    camera: u8,
    value: i32,
}

/// `name` with the camera index when the parameter is per camera.
fn describe(def: &ParamDef, target: u8) -> String {
    match def.kind {
        Camera => format!("{}[{target}]", def.name),
        _ => def.name.to_owned(),
    }
}

/// Whether a `SAVE` entry names the device name.
fn names_device_name(domain: Domain, entry: &ConfigEntry) -> bool {
    matches!(
        entry,
        ConfigEntry::Text { param, .. }
            if domain == Domain::Device && (*param == PARAM_WILDCARD || *param == dp::DEVICE_NAME)
    )
}

/// The numeric values a `SAVE` entry names, or the refusal of entry `index`.
/// The crop window's range depends on the scale, so naming one of its
/// parameters names all three.
fn saved_keys(domain: Domain, entry: &ConfigEntry, index: usize) -> Result<Vec<(u8, u8)>, Failure> {
    const ROI: [u8; 3] = [cp::ROI_SCALE, cp::ROI_X, cp::ROI_Y];

    let refuse = || Failure::at(ReasonCode::InvalidParam, index, "not a saved parameter");

    let (param, target) = match entry {
        ConfigEntry::Numeric { param, target, .. } => (*param, *target),
        ConfigEntry::Text { .. } if names_device_name(domain, entry) => return Ok(Vec::new()),
        ConfigEntry::Text { .. } => return Err(refuse()),
    };

    // Which parameters of the target are settings: not read-only, not RAW_REG.
    let saved = |def: &ParamDef| {
        let right_target = match def.kind {
            Camera => target < CAMERAS,
            Global => target == TARGET_GLOBAL,
            Text => false,
        };

        right_target && !def.read_only && def.id != cp::RAW_REG
    };

    if param == PARAM_WILDCARD {
        if !domain.targets().contains(&target) {
            return Err(refuse());
        }

        return Ok(domain
            .defs()
            .iter()
            .filter(|def| saved(def))
            .map(|def| (def.id, target))
            .collect());
    }

    let def = domain
        .find(param)
        .filter(|def| saved(def))
        .ok_or_else(refuse)?;

    if domain == Domain::Capture && ROI.contains(&def.id) {
        return Ok(ROI.iter().map(|&id| (id, target)).collect());
    }

    Ok(vec![(def.id, target)])
}

/// Both domains' current and saved values plus the debug register map.
pub(crate) struct ParamStore {
    /// Name of a factory-fresh device.
    factory_name: String,

    capture: Values,
    capture_saved: Values,
    device: Values,
    device_saved: Values,

    /// Sensor registers written through `RAW_REG`, per camera. They bypass the
    /// model: never saved, never reset.
    raw: [BTreeMap<u16, u8>; CAMERAS as usize],
}

impl ParamStore {
    /// A factory-fresh store whose saved `DATA_ENCRYPTION` is
    /// `data_encryption` (the simulator's boot value).
    pub fn new(name: &str, data_encryption: u8) -> Self {
        let capture = Values::factory(Domain::Capture, name);
        let mut device = Values::factory(Domain::Device, name);
        device.numeric.insert(
            (dp::DATA_ENCRYPTION, TARGET_GLOBAL),
            i32::from(data_encryption),
        );

        Self {
            factory_name: name.to_owned(),
            capture_saved: capture.clone(),
            capture,
            device_saved: device.clone(),
            device,
            raw: Default::default(),
        }
    }

    /// Current value of a global device parameter.
    pub fn device_value(&self, param: u8) -> i32 {
        self.device.get(param, TARGET_GLOBAL)
    }

    /// Frames per second of each camera's stream with the values in effect.
    pub fn frame_rates(&self) -> [f32; CAMERAS as usize] {
        std::array::from_fn(|camera| self.capture.timing_plan(camera as u8).fps_x100 as f32 / 100.0)
    }

    /// Current `DEVICE_NAME`.
    pub fn name(&self) -> &str {
        &self.device.name
    }

    /// A restart: the saved values return, volatile changes are lost.
    pub fn reboot(&mut self) {
        self.capture = self.capture_saved.clone();
        self.device = self.device_saved.clone();
        self.raw = Default::default();
    }

    /// A factory reset: every value, saved or not, returns to its default
    /// (`DATA_ENCRYPTION` included).
    pub fn factory_reset(&mut self) {
        self.capture = Values::factory(Domain::Capture, &self.factory_name);
        self.device = Values::factory(Domain::Device, &self.factory_name);
        self.capture_saved = self.capture.clone();
        self.device_saved = self.device.clone();
        self.raw = Default::default();
    }

    fn values(&self, domain: Domain) -> &Values {
        match domain {
            Domain::Capture => &self.capture,
            Domain::Device => &self.device,
        }
    }

    /// Runs one configure request. `capture_stopped` tells whether capture is
    /// `STOPPED`, which *stopped* parameters need.
    pub fn apply(
        &mut self,
        domain: Domain,
        request: &Configure,
        capture_stopped: bool,
    ) -> Result<Applied, Failure> {
        match request.op {
            ConfigOp::Get => self.get(domain, &request.entries),
            ConfigOp::Set => self.set(domain, &request.entries, capture_stopped),
            ConfigOp::Save => self.save(domain, &request.entries),
            ConfigOp::Reset => self.reset(domain, &request.entries, capture_stopped),
        }
    }

    // -----------------------------------------------------------------
    // GET

    /// The value a `GET` answers for `def` on `target`. `requested` is the
    /// entry's value field, which only `RAW_REG` reads.
    fn read(&self, domain: Domain, def: &ParamDef, target: u8, requested: i32) -> i32 {
        let values = self.values(domain);

        match def.id {
            // The sim has no automatic exposure, so the value in effect is
            // the one set.
            cp::ACTUAL_EXPOSURE_US if domain == Domain::Capture => {
                values.get(cp::EXPOSURE_US, target)
            }
            cp::ACTUAL_GAIN if domain == Domain::Capture => values.get(cp::GAIN, target),
            cp::CHIP_ID if domain == Domain::Capture => SENSOR_CHIP_ID,
            cp::FRAME_RATE if domain == Domain::Capture => {
                values.timing_plan(target).fps_x100 as i32
            }
            cp::FRAME_RATE_MAX if domain == Domain::Capture => {
                fps_max_x100(&values.timing_camera(target), TURBO_PCLK_HZ, 0) as i32
            }
            cp::READOUT_MODE if domain == Domain::Capture => values.timing_plan(target).mode as i32,
            cp::RAW_REG if domain == Domain::Capture => {
                // Bits 16..8 name the register; the stored byte goes in 7..0.
                let register = ((requested >> 8) & 0x1FF) as u16;
                let stored = self
                    .raw
                    .get(usize::from(target))
                    .and_then(|map| map.get(&register))
                    .copied()
                    .unwrap_or(0);

                (requested & 0x1_FF00) | i32::from(stored)
            }
            _ => values.get(def.id, target),
        }
    }

    /// Entries that a wildcard `GET` of `target` expands to.
    fn expand(&self, domain: Domain, target: u8) -> Option<Vec<ConfigEntry>> {
        let mut out = Vec::new();

        // Which definitions a wildcard of this target covers.
        let covers = |def: &ParamDef| match (domain, target) {
            (_, TARGET_GLOBAL) => def.kind == Global,
            (Domain::Capture, camera) if camera < CAMERAS => {
                def.kind == Camera && def.id != cp::RAW_REG
            }
            _ => false,
        };

        for def in domain.defs().iter().filter(|def| covers(def)) {
            out.push(ConfigEntry::numeric(
                def.id,
                target,
                self.read(domain, def, target, 0),
            ));
        }

        // The device name is global, so its wildcard includes the string entry.
        if domain == Domain::Device && target == TARGET_GLOBAL {
            out.push(ConfigEntry::text(dp::DEVICE_NAME, self.device.name.clone()));
        }

        let valid = domain.targets().contains(&target);
        valid.then_some(out)
    }

    fn get(&self, domain: Domain, entries: &[ConfigEntry]) -> Result<Applied, Failure> {
        let mut out = Vec::new();

        for (index, entry) in entries.iter().enumerate() {
            let bad = |text| Failure::at(ReasonCode::InvalidParam, index, text);

            match entry {
                ConfigEntry::Numeric {
                    param: PARAM_WILDCARD,
                    target,
                    ..
                } => out.extend(
                    self.expand(domain, *target)
                        .ok_or_else(|| bad("wildcard names no target"))?,
                ),
                ConfigEntry::Numeric {
                    param,
                    target,
                    value,
                } => {
                    let def = resolve(domain, *param, *target, false).map_err(bad)?;
                    let value = self.read(domain, def, *target, *value);

                    out.push(ConfigEntry::numeric(*param, *target, value));
                }
                ConfigEntry::Text { param, .. } => {
                    resolve_text(domain, *param).map_err(bad)?;

                    out.push(ConfigEntry::text(*param, self.device.name.clone()));
                }
            }
        }

        Ok(Applied {
            reply: Configure {
                op: ConfigOp::Get,
                entries: out,
            },
            policy_lowered: None,
            notes: Vec::new(),
        })
    }

    // -----------------------------------------------------------------
    // SET

    fn set(
        &mut self,
        domain: Domain,
        entries: &[ConfigEntry],
        capture_stopped: bool,
    ) -> Result<Applied, Failure> {
        let current = self.values(domain);
        let debug_enabled = self.device.get(dp::DEBUG_ENABLE, TARGET_GLOBAL) != 0;

        // Nothing is applied unless every entry passes, so work on a copy.
        let mut staged = current.clone();
        let mut touched: Vec<Touch> = Vec::new();
        let mut raw_writes: Vec<RawWrite> = Vec::new();
        let mut confirmed = false;

        // Class 1: shape and range of every entry.
        for (index, entry) in entries.iter().enumerate() {
            let bad = |text| Failure::at(ReasonCode::InvalidParam, index, text);

            match entry {
                ConfigEntry::Numeric { param, value, .. }
                    if domain == Domain::Device && *param == dp::CONFIRM =>
                {
                    // A confirmation is a flag of the request, not a setting;
                    // a wrong value is simply ignored.
                    confirmed |= *value as u32 == CONFIRM_VALUE;
                }
                ConfigEntry::Numeric {
                    param,
                    target,
                    value,
                } => {
                    let def = resolve(domain, *param, *target, true).map_err(bad)?;
                    if !in_range(def, *value) {
                        return Err(bad("value out of range"));
                    }

                    if def.id == cp::RAW_REG {
                        raw_writes.push(RawWrite {
                            index,
                            camera: *target,
                            value: *value,
                        });
                    } else {
                        staged
                            .numeric
                            .insert((*param, *target), settle(domain, *param, *value));
                        touched.push(Touch {
                            index,
                            def,
                            target: *target,
                        });
                    }
                }
                ConfigEntry::Text { param, value } => {
                    let def = resolve_text(domain, *param).map_err(bad)?;
                    if value.is_empty() || value.len() > MAX_NAME_BYTES {
                        return Err(bad("name must be 1 to 32 bytes"));
                    }

                    staged.name.clone_from(value);
                    touched.push(Touch {
                        index,
                        def,
                        target: TARGET_STRING,
                    });
                }
            }
        }

        if domain == Domain::Capture {
            Self::settle_capture(current, &mut staged, &touched)?;
        } else {
            let limit = tx_power_limit(staged.get(dp::WIFI_BAND, TARGET_GLOBAL));

            if staged.get(dp::WIFI_TX_POWER, TARGET_GLOBAL) > limit {
                staged
                    .numeric
                    .insert((dp::WIFI_TX_POWER, TARGET_GLOBAL), limit);
            }
        }

        // Class 2: things that need a setting or a confirmation.
        if let Some(write) = raw_writes.first()
            && !debug_enabled
        {
            return Err(Failure::at(
                ReasonCode::Denied,
                write.index,
                "RAW_REG needs DEBUG_ENABLE",
            ));
        }

        let old_policy = current.get(dp::DATA_ENCRYPTION, TARGET_GLOBAL);
        let new_policy = staged.get(dp::DATA_ENCRYPTION, TARGET_GLOBAL);
        let lowered = domain == Domain::Device && new_policy < old_policy;
        if lowered && !confirmed {
            let index = touched
                .iter()
                .rfind(|t| t.def.id == dp::DATA_ENCRYPTION)
                .map_or(0, |t| t.index);

            return Err(Failure::at(
                ReasonCode::Denied,
                index,
                "lowering the policy needs CONFIRM",
            ));
        }

        // Class 3: a stopped parameter may only change while capture is
        // stopped; setting it to its current value is always fine.
        if !capture_stopped {
            for touch in &touched {
                let id = touch.def.id;
                if touch.def.stopped
                    && staged.get(id, touch.target) != current.get(id, touch.target)
                {
                    return Err(Failure::at(
                        ReasonCode::InvalidState,
                        touch.index,
                        "change needs capture stopped",
                    ));
                }
            }
        }

        // Everything passed: apply.
        let mut notes: Vec<String> = Vec::new();
        for write in &raw_writes {
            // Bits 16..8 are the register, bits 7..0 the value.
            let register = ((write.value >> 8) & 0x1FF) as u16;
            let byte = (write.value & 0xFF) as u8;

            if let Some(map) = self.raw.get_mut(usize::from(write.camera)) {
                map.insert(register, byte);
            }
            notes.push(format!(
                "{} SET RAW_REG[{}] = {:#07x}",
                domain.label(),
                write.camera,
                write.value
            ));
        }
        match domain {
            Domain::Capture => self.capture = staged,
            Domain::Device => self.device = staged,
        }

        let values = self.values(domain);
        for touch in &touched {
            let shown = if touch.def.kind == Text {
                values.name.clone()
            } else {
                values.get(touch.def.id, touch.target).to_string()
            };
            notes.push(format!(
                "{} SET {} = {shown}",
                domain.label(),
                describe(touch.def, touch.target)
            ));
        }

        // The reply shows the values in effect, in request order.
        let reply = entries
            .iter()
            .filter_map(|entry| match entry {
                ConfigEntry::Numeric { param, .. }
                    if domain == Domain::Device && *param == dp::CONFIRM =>
                {
                    None
                }
                ConfigEntry::Numeric {
                    param,
                    target,
                    value,
                } if domain == Domain::Capture && *param == cp::RAW_REG => {
                    Some(ConfigEntry::numeric(*param, *target, *value))
                }
                ConfigEntry::Numeric { param, target, .. } => Some(ConfigEntry::numeric(
                    *param,
                    *target,
                    values.get(*param, *target),
                )),
                ConfigEntry::Text { param, .. } => {
                    Some(ConfigEntry::text(*param, values.name.clone()))
                }
            })
            .collect();

        Ok(Applied {
            reply: Configure {
                op: ConfigOp::Set,
                entries: reply,
            },
            policy_lowered: lowered.then_some((old_policy as u8, new_policy as u8)),
            notes,
        })
    }

    /// Capture-only fix-ups of a staged `SET`: exposure rounding to rows at
    /// the clock in effect after the request, the `ROI_SCALE` coupling of the
    /// crop window and the unlock a high `FPS_TARGET` needs.
    fn settle_capture(
        current: &Values,
        staged: &mut Values,
        touched: &[Touch],
    ) -> Result<(), Failure> {
        // The exposure grid depends on the clock of the same request.
        let xclk = staged.get(cp::XCLK_KHZ, TARGET_GLOBAL);
        for touch in touched.iter().filter(|t| t.def.id == cp::EXPOSURE_US) {
            let key = (cp::EXPOSURE_US, touch.target);
            let rounded = round_exposure(staged.get(key.0, key.1), xclk);

            staged.numeric.insert(key, rounded);
        }

        for camera in 0..CAMERAS {
            let scale = staged.get(cp::ROI_SCALE, camera);
            let x_entry = touched
                .iter()
                .rfind(|t| t.def.id == cp::ROI_X && t.target == camera);
            let y_entry = touched
                .iter()
                .rfind(|t| t.def.id == cp::ROI_Y && t.target == camera);

            // A new scale re-centres the window, unless the request places it.
            let rescaled = scale != current.get(cp::ROI_SCALE, camera);
            if rescaled && !(x_entry.is_some() && y_entry.is_some()) {
                if x_entry.is_none() {
                    staged
                        .numeric
                        .insert((cp::ROI_X, camera), roi_x_centre(scale));
                }
                if y_entry.is_none() {
                    staged
                        .numeric
                        .insert((cp::ROI_Y, camera), roi_y_centre(scale));
                }
            }

            // A target above the locked maximum needs the unlock in effect
            // after the request; the entry named is the target's own, else the
            // unlock's that took the permission away.
            let target_entry = touched
                .iter()
                .rfind(|t| t.def.id == cp::FPS_TARGET && t.target == camera);
            let unlock_entry = touched
                .iter()
                .rfind(|t| t.def.id == cp::FPS_UNLOCK && t.target == camera);
            if staged.get(cp::FPS_TARGET, camera) > FPS_TARGET_LOCKED_MAX
                && staged.get(cp::FPS_UNLOCK, camera) == 0
                && let Some(entry) = target_entry.or(unlock_entry)
            {
                return Err(Failure::at(
                    ReasonCode::InvalidParam,
                    entry.index,
                    "FPS_TARGET above 60 needs FPS_UNLOCK",
                ));
            }

            // The range check uses the scale in effect after the request.
            if let Some(entry) = x_entry
                && staged.get(cp::ROI_X, camera) > roi_x_max(scale)
            {
                return Err(Failure::at(
                    ReasonCode::InvalidParam,
                    entry.index,
                    "ROI_X out of range for the scale",
                ));
            }
            if let Some(entry) = y_entry
                && staged.get(cp::ROI_Y, camera) > roi_y_max(scale)
            {
                return Err(Failure::at(
                    ReasonCode::InvalidParam,
                    entry.index,
                    "ROI_Y out of range for the scale",
                ));
            }
        }

        Ok(())
    }

    // -----------------------------------------------------------------
    // SAVE and RESET

    fn save(&mut self, domain: Domain, entries: &[ConfigEntry]) -> Result<Applied, Failure> {
        let current = self.values(domain).clone();

        // Without entries everything is saved. With entries the named values go
        // over what is stored, and only once every entry is known to be valid.
        let saved = if entries.is_empty() {
            current
        } else {
            let mut saved = match domain {
                Domain::Capture => self.capture_saved.clone(),
                Domain::Device => self.device_saved.clone(),
            };

            for (index, entry) in entries.iter().enumerate() {
                for key in saved_keys(domain, entry, index)? {
                    saved.numeric.insert(key, current.get(key.0, key.1));
                }
                if names_device_name(domain, entry) {
                    saved.name.clone_from(&current.name);
                }
            }

            saved
        };

        match domain {
            Domain::Capture => self.capture_saved = saved,
            Domain::Device => self.device_saved = saved,
        }

        Ok(Applied {
            reply: Configure {
                op: ConfigOp::Save,
                entries: Vec::new(),
            },
            policy_lowered: None,
            notes: vec![format!("{} SAVE", domain.label())],
        })
    }

    fn reset(
        &mut self,
        domain: Domain,
        entries: &[ConfigEntry],
        capture_stopped: bool,
    ) -> Result<Applied, Failure> {
        // The targets to restore, each with the entry that named it.
        let mut targets: Vec<(u8, u8)> = Vec::new();
        if entries.is_empty() {
            targets.extend(domain.targets().iter().map(|&target| (target, NO_DETAIL)));
        }
        for (index, entry) in entries.iter().enumerate() {
            match entry {
                ConfigEntry::Numeric {
                    param: PARAM_WILDCARD,
                    target,
                    ..
                } if domain.targets().contains(target) => {
                    targets.push((*target, u8::try_from(index).unwrap_or(NO_DETAIL)));
                }
                _ => {
                    return Err(Failure::at(
                        ReasonCode::InvalidParam,
                        index,
                        "RESET takes wildcard entries",
                    ));
                }
            }
        }

        let current = self.values(domain);
        let factory = Values::factory(domain, &self.factory_name);
        let mut staged = current.clone();

        for &(target, _) in &targets {
            for (key, value) in &factory.numeric {
                if key.1 == target {
                    staged.numeric.insert(*key, *value);
                }
            }
            if domain == Domain::Device && target == TARGET_GLOBAL {
                staged.name.clone_from(&factory.name);
            }
        }

        // RESET never lowers the encryption policy.
        if domain == Domain::Device {
            let kept = current
                .get(dp::DATA_ENCRYPTION, TARGET_GLOBAL)
                .max(staged.get(dp::DATA_ENCRYPTION, TARGET_GLOBAL));
            staged
                .numeric
                .insert((dp::DATA_ENCRYPTION, TARGET_GLOBAL), kept);
        }

        // A stopped parameter that would change needs capture stopped.
        if !capture_stopped {
            for (&(param, target), &value) in &staged.numeric {
                let stopped = domain.find(param).is_some_and(|def| def.stopped);

                if stopped && value != current.get(param, target) {
                    let detail = targets
                        .iter()
                        .find(|(named, _)| *named == target)
                        .map_or(NO_DETAIL, |(_, detail)| *detail);

                    return Err(Failure {
                        reason: ReasonCode::InvalidState,
                        detail,
                        text: "change needs capture stopped",
                    });
                }
            }
        }

        match domain {
            Domain::Capture => self.capture = staged,
            Domain::Device => self.device = staged,
        }

        Ok(Applied {
            reply: Configure {
                op: ConfigOp::Reset,
                entries: entries.to_vec(),
            },
            policy_lowered: None,
            notes: vec![format!("{} RESET", domain.label())],
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Property: the clock divider rounds to nearest and respects the limit.
    #[test]
    fn xclk_rounds_like_the_pll_divider() {
        // 24,000 now rounds to 640/27; the default asks for 640/26 itself.
        assert_eq!(achieved_xclk(24_000), 23_703);
        assert_eq!(achieved_xclk(24_615), 24_615);
        assert_eq!(achieved_xclk(10_000), 10_000);
        assert_eq!(achieved_xclk(28_000), 27_826);
        // 640/22 = 29.09 MHz exceeds the limit, so the next divider is used.
        assert_eq!(achieved_xclk(29_000), 27_826);
    }

    // Property: exposure snaps to whole rows of 81.25 us at the default clock.
    #[test]
    fn exposure_rounds_to_rows() {
        assert_eq!(round_exposure(8000, 24_615), 7963);
        assert_eq!(round_exposure(1, 24_615), 81);
    }

    // Property: a fresh store reports the rounded defaults.
    #[test]
    fn factory_values_are_rounded() {
        let store = ParamStore::new("n", 1);

        assert_eq!(store.capture.get(cp::XCLK_KHZ, TARGET_GLOBAL), 24_615);
        assert_eq!(store.capture.get(cp::EXPOSURE_US, 0), 9994);
        assert_eq!(store.device_value(dp::DATA_ENCRYPTION), 1);
        assert_eq!(store.name(), "n");
    }
}
