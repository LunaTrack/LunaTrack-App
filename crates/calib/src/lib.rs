//! Calibration pipeline of the PC app: raw axis samples go through a center
//! offset, a map, a filter and a clamp, and finally an optional left/right
//! blend. Everything here is pure (no I/O, no clock), so the UI, the device
//! link and the tests can all drive it with explicit timestamps.

pub mod curve;
pub mod engine;
pub mod eye;
pub mod filter;
pub mod gaze_fit;
pub mod gaze_run;
pub mod jobs;
pub mod layout;
pub mod lid;
pub mod params;
pub mod source;

pub use curve::{MonotoneCubic, Point, Preset, normalize_points, presets, symmetrize_points};
pub use engine::{AxisKey, AxisOutput, Engine, Outputs, RawFrame};
pub use filter::{
    AxisFilter, FilterMode, FilterSettings, FilterTuning, ParamSpec, build, param_specs,
    resolve_params,
};
pub use gaze_fit::{CheckDot, DotSample, GazeCheck, GazeFit};
pub use gaze_run::{DotRecord, EyeRun, GazeRun, RunContext};
pub use jobs::{
    DotWindow, Job, JobError, JobKind, JobPhase, JobResult, JobStage, JobStatus, JobStep, StepAt,
};
pub use layout::{Action, AutoMethod, Axis, Domain, Group, Item, Layout, LayoutError, Side};
pub use lid::LidByGaze;
pub use params::{
    AxisParams, Calibration, DivergenceClamp, EyeSettings, EyeSide, GazeMode, Global, ItemCalib,
    MapMode, MaxDivergence, SideCalib,
};
pub use source::{IdleSource, RawSource, SynthSource};
