//! Runs user-imported ONNX tracking models on decoded camera frames.
//!
//! The app ships no models. Users import the files they chose, so everything
//! here treats a model file as untrusted input.

pub mod adapter;
pub mod axes;
mod cheek;
mod face;
pub mod frames;
mod leap;
pub mod model_check;
mod next;
pub mod osc;
pub mod player;
pub mod preprocess;
pub mod preview;
pub mod recorder;
pub mod recording;
pub mod runtime;
pub mod service;
pub mod source;
pub mod stats;
pub mod store;
pub mod worker;
