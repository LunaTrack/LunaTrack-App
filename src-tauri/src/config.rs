//! The configure requests as the frontend sees them: parameter descriptions,
//! values and a typed refusal.

use client::{ClientError, NO_DETAIL, RestartOutcome};
use protocol::{
    CAPTURE_PARAMS, ConfigEntry, DEVICE_PARAMS, ParamDef, ParamKind, TARGET_STRING,
    capture_param as cp,
};
use serde::{Deserialize, Serialize};

/// The face camera. Cameras 0 and 1 are the eyes.
pub const FACE_CAMERA: u8 = 2;

/// Capture values this app prefers over the factory defaults for the face
/// camera, by parameter. It sees room light, which flickers with the mains; the
/// eye cameras have only their IR LEDs and stay at the factory default.
pub const FACE_DEFAULTS: [(u8, i32); 1] = [(cp::ANTI_BANDING, 60)];

/// The two configure commands of the protocol.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ConfigDomain {
    /// `CONFIGURE_CAPTURE`: cameras and LEDs.
    Capture,

    /// `CONFIGURE_DEVICE`: Wi-Fi, name, logging and the like.
    Device,
}

/// A number, or a string for the one text parameter.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(untagged)]
pub enum ConfigValue {
    /// A numeric parameter.
    Number(i32),

    /// A string parameter.
    Text(String),
}

/// One parameter value of one target. String entries have target `0xFE`.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct ConfigItem {
    /// Parameter number.
    pub param: u8,

    /// Camera index, `0xFF` for global or `0xFE` for a string.
    pub target: u8,

    /// The value.
    pub value: ConfigValue,
}

impl From<&ConfigEntry> for ConfigItem {
    fn from(entry: &ConfigEntry) -> Self {
        match entry {
            ConfigEntry::Numeric {
                param,
                target,
                value,
            } => Self {
                param: *param,
                target: *target,
                value: ConfigValue::Number(*value),
            },
            ConfigEntry::Text { param, value } => Self {
                param: *param,
                target: TARGET_STRING,
                value: ConfigValue::Text(value.clone()),
            },
        }
    }
}

impl From<ConfigItem> for ConfigEntry {
    fn from(item: ConfigItem) -> Self {
        match item.value {
            ConfigValue::Number(value) => Self::numeric(item.param, item.target, value),
            ConfigValue::Text(value) => Self::text(item.param, value),
        }
    }
}

/// A parameter and target to save, with no value.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
pub struct ConfigKey {
    /// Parameter number, `0xFF` for every saved parameter of the target.
    pub param: u8,

    /// Camera index or `0xFF` for global.
    pub target: u8,
}

/// Which targets a parameter exists on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ConfigParamKind {
    /// One value, target `0xFF`.
    Global,

    /// One value per camera.
    Camera,

    /// A string.
    Text,
}

/// One row of the parameter table.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ConfigParamSpec {
    /// Parameter number.
    pub id: u8,

    /// Name as the spec writes it.
    pub name: &'static str,

    /// Which targets it exists on.
    pub kind: ConfigParamKind,

    /// Smallest valid value; the length limit's start for a string.
    pub min: i32,

    /// Largest valid value; the length limit for a string.
    pub max: i32,

    /// Factory default.
    pub default: i32,

    /// Default of the face camera: the factory one, unless [`FACE_DEFAULTS`]
    /// has another.
    pub face_default: i32,

    /// A change needs capture stopped.
    pub stopped: bool,

    /// Answers `GET` only.
    pub read_only: bool,
}

impl From<&ParamDef> for ConfigParamSpec {
    fn from(def: &ParamDef) -> Self {
        Self {
            id: def.id,
            name: def.name,
            kind: match def.kind {
                ParamKind::Global => ConfigParamKind::Global,
                ParamKind::Camera => ConfigParamKind::Camera,
                ParamKind::Text => ConfigParamKind::Text,
            },
            min: def.min,
            max: def.max,
            default: def.default,
            face_default: def.default,
            stopped: def.stopped,
            read_only: def.read_only,
        }
    }
}

/// The parameter table of both domains.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ConfigParamSpecs {
    /// `CONFIGURE_CAPTURE` parameters.
    pub capture: Vec<ConfigParamSpec>,

    /// `CONFIGURE_DEVICE` parameters.
    pub device: Vec<ConfigParamSpec>,
}

/// The table the protocol crate holds, for the frontend, with this app's own
/// defaults of the face camera.
pub fn param_specs() -> ConfigParamSpecs {
    let mut capture: Vec<ConfigParamSpec> =
        CAPTURE_PARAMS.iter().map(ConfigParamSpec::from).collect();

    for spec in &mut capture {
        if let Some((_, value)) = FACE_DEFAULTS.iter().find(|(param, _)| *param == spec.id) {
            spec.face_default = *value;
        }
    }

    ConfigParamSpecs {
        capture,
        device: DEVICE_PARAMS.iter().map(ConfigParamSpec::from).collect(),
    }
}

/// A failed configure request. Forms need the reason to decide between keeping
/// the last confirmed values and reading them again, and `detail` to mark the
/// offending field.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ConfigError {
    /// The spec's reason name; `TIMEOUT` when the device did not answer, and
    /// `LOCAL` for a failure that never reached it.
    pub reason: String,

    /// Index of the offending entry, when the device named one.
    pub detail: Option<u8>,

    /// Text for people.
    pub text: String,
}

/// What a failed request says to the user. The device refuses nearly everything
/// during an update, and its self-test takes a minute, so that one gets words.
pub fn error_text(error: &ClientError) -> String {
    // The protocol's names stay here, where a developer looks for them.
    tracing::info!(%error, "command failed");

    error.user_text()
}

impl From<ClientError> for ConfigError {
    fn from(error: ClientError) -> Self {
        let text = error_text(&error);

        match error {
            ClientError::Nack { reason, detail, .. } => Self {
                reason: reason.name().to_owned(),
                detail: (detail != NO_DETAIL).then_some(detail),
                text,
            },
            ClientError::Timeout => Self {
                reason: "TIMEOUT".to_owned(),
                detail: None,
                text,
            },
            _ => Self {
                reason: "LOCAL".to_owned(),
                detail: None,
                text,
            },
        }
    }
}

/// The result of `set_capture_restarting`: both parts can fail separately.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RestartResult {
    /// The values now in effect, when the device took them.
    pub values: Option<Vec<ConfigItem>>,

    /// Why the device did not take them.
    pub set_error: Option<ConfigError>,

    /// Why capture did not come back, if it had to restart.
    pub restart_error: Option<ConfigError>,
}

impl From<RestartOutcome> for RestartResult {
    fn from(outcome: RestartOutcome) -> Self {
        let (values, set_error) = match outcome.set {
            Ok(reply) => (
                Some(reply.entries.iter().map(ConfigItem::from).collect()),
                None,
            ),
            Err(error) => (None, Some(error.into())),
        };

        Self {
            values,
            set_error,
            restart_error: outcome.restart.and_then(Result::err).map(ConfigError::from),
        }
    }
}
