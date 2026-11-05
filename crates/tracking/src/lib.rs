//! Runs user-imported ONNX tracking models on decoded camera frames.
//!
//! The app ships no models. Users import the files they chose, so everything
//! here treats a model file as untrusted input.

pub mod axes;
pub mod model_check;
pub mod runtime;
