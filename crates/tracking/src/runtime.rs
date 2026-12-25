//! The ONNX Runtime environment, and how sessions are opened and run.

use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use ort::environment::Environment;
use ort::ep;
use ort::session::Session;
use ort::session::builder::SessionBuilder;
use ort::value::{TensorRef, ValueType};
use serde::Serialize;
use thiserror::Error;

use crate::model_check::{ModelCheckError, check_model};

/// Why a session could not be opened or run.
#[derive(Debug, Error)]
pub enum RuntimeError {
    /// The file failed our own check before reaching ONNX Runtime.
    #[error(transparent)]
    Refused(#[from] ModelCheckError),

    /// ONNX Runtime refused the call. The message is its own.
    #[error("{0}")]
    Ort(String),

    /// The input buffer doesn't match the shape it came with.
    #[error("the input has {got} values, its shape needs {need}")]
    InputSize { got: usize, need: usize },

    /// The model doesn't fit what this crate can feed it.
    #[error("{0}")]
    Unsupported(String),
}

impl<R> From<ort::Error<R>> for RuntimeError {
    fn from(error: ort::Error<R>) -> Self {
        Self::Ort(error.to_string())
    }
}

/// Where a session runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Provider {
    /// ONNX Runtime's own CPU code.
    Cpu,
    /// The GPU through DirectML. Windows only.
    DirectMl,
}

impl fmt::Display for Provider {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Cpu => "CPU",
            Self::DirectMl => "DirectML",
        })
    }
}

/// How to open a session.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SessionOptions {
    pub provider: Provider,
    /// Threads for one run. Only the CPU uses them.
    pub cpu_threads: usize,
}

/// A model input as its file declares it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InputInfo {
    pub name: String,
    /// `-1` marks a dimension the file leaves free.
    pub shape: Vec<i64>,
}

/// The folder holding the DLLs, if a test or example chose one.
static LIBRARY_DIR: OnceLock<PathBuf> = OnceLock::new();

/// Loads the DLLs from `dir` instead of the executable's folder, for tests and
/// examples, which run from where cargo puts them. Call it before opening any
/// session; later calls change nothing.
pub fn set_library_dir(dir: impl Into<PathBuf>) {
    let _ = LIBRARY_DIR.set(dir.into());
}

/// The folder holding the DLLs: beside the executable, unless a test chose one.
fn library_dir() -> Result<PathBuf, RuntimeError> {
    if let Some(dir) = LIBRARY_DIR.get() {
        return Ok(dir.clone());
    }

    let exe = std::env::current_exe().map_err(|error| RuntimeError::Ort(error.to_string()))?;

    exe.parent()
        .map(Path::to_path_buf)
        .ok_or_else(|| RuntimeError::Ort("the executable has no folder".to_owned()))
}

/// Loads our `DirectML.dll` by its full path and keeps it for the process's life.
///
/// Windows has an older one in System32. Once a DLL of that name is loaded,
/// every later load by name gets this one, wherever the executable runs from.
/// Failing here isn't fatal: the CPU still works, and opening a DirectML session
/// reports the error.
fn preload_directml(dir: &Path) {
    // SAFETY: this is Microsoft's DLL from the pinned package, and its load-time
    // code only sets up its own state.
    if let Ok(library) = unsafe { libloading::Library::new(dir.join("DirectML.dll")) } {
        std::mem::forget(library);
    }
}

/// The process's one ONNX Runtime environment. ONNX Runtime allows only one,
/// so it lives as long as the process does.
fn environment() -> Result<&'static Environment, RuntimeError> {
    static ENVIRONMENT: OnceLock<Result<Environment, String>> = OnceLock::new();

    ENVIRONMENT
        .get_or_init(|| {
            let dir = library_dir().map_err(|error| error.to_string())?;

            preload_directml(&dir);

            // By its full path too, because Windows has its own onnxruntime.dll.
            // ONNX Runtime's Windows builds can report usage through ETW, and
            // tracking keeps everything on this PC, so that stays off.
            ort::init_from(dir.join("onnxruntime.dll"))
                .map_err(|error| error.to_string())?
                .with_name("lunatrack")
                .with_telemetry(false)
                .build()
                .map_err(|error| error.to_string())
        })
        .as_ref()
        .map_err(|message| RuntimeError::Ort(message.clone()))
}

/// Applies the options to a builder.
fn configure(
    mut builder: SessionBuilder,
    options: SessionOptions,
) -> Result<SessionBuilder, RuntimeError> {
    // Idle spinning would hold a whole core for as long as a game runs.
    builder = builder
        .with_intra_threads(options.cpu_threads.max(1))?
        .with_intra_op_spinning(false)?
        .with_inter_op_spinning(false)?;

    if options.provider == Provider::DirectMl {
        // ONNX Runtime requires the first two for DirectML. Without
        // `error_on_failure` a failed registration would silently run on the
        // CPU, and profiling would report that as the GPU.
        builder = builder
            .with_memory_pattern(false)?
            .with_parallel_execution(false)?
            .with_execution_providers([ep::DirectML::default().build().error_on_failure()])?;
    }

    Ok(builder)
}

/// One opened model.
pub struct ModelSession {
    session: Session,
    provider: Provider,

    /// Time inside ONNX Runtime since [`Self::take_run_time`].
    run_time: Duration,
}

impl ModelSession {
    /// Opens a model held in memory.
    ///
    /// A file that points at external weights is refused by [`check_model`], so
    /// it can't read other files on this PC that way. No custom operators are
    /// ever registered, so a file that needs one is refused too.
    pub fn from_memory(model: &[u8], options: SessionOptions) -> Result<Self, RuntimeError> {
        check_model(model)?;

        let mut builder = configure(Session::builder(environment()?)?, options)?;
        let session = builder.commit_from_memory(model)?;

        Ok(Self {
            session,
            provider: options.provider,
            run_time: Duration::ZERO,
        })
    }

    /// Where this session runs.
    pub fn provider(&self) -> Provider {
        self.provider
    }

    /// The model's single input.
    pub fn input(&self) -> Result<InputInfo, RuntimeError> {
        let [input] = self.session.inputs() else {
            return Err(RuntimeError::Unsupported(format!(
                "the model has {} inputs, one is needed",
                self.session.inputs().len()
            )));
        };

        let ValueType::Tensor { shape, .. } = input.dtype() else {
            return Err(RuntimeError::Unsupported(
                "the model's input is not a tensor".to_owned(),
            ));
        };

        Ok(InputInfo {
            name: input.name().to_owned(),
            shape: shape.iter().copied().collect(),
        })
    }

    /// The first output's shape as the file declares it. `-1` marks a free dimension.
    pub fn output_shape(&self) -> Result<Vec<i64>, RuntimeError> {
        let Some(output) = self.session.outputs().first() else {
            return Err(RuntimeError::Unsupported(
                "the model has no outputs".to_owned(),
            ));
        };

        let ValueType::Tensor { shape, .. } = output.dtype() else {
            return Err(RuntimeError::Unsupported(
                "the model's output is not a tensor".to_owned(),
            ));
        };

        Ok(shape.iter().copied().collect())
    }

    /// Returns the time spent inside ONNX Runtime since the last call.
    pub fn take_run_time(&mut self) -> Duration {
        std::mem::take(&mut self.run_time)
    }

    /// Counts time a second model spent on the same frame as this session's own.
    pub(crate) fn add_run_time(&mut self, time: Duration) {
        self.run_time += time;
    }

    /// A metadata value from the file, if it has that key.
    pub fn metadata(&self, key: &str) -> Result<Option<String>, RuntimeError> {
        Ok(self.session.metadata()?.custom(key))
    }

    /// Runs the model once, and returns its first output as a flat list.
    pub fn run(&mut self, shape: &[usize], input: &[f32]) -> Result<Vec<f32>, RuntimeError> {
        let need: usize = shape.iter().product();
        if input.len() != need {
            return Err(RuntimeError::InputSize {
                got: input.len(),
                need,
            });
        }

        // Indexing the outputs below would panic on a file without any, which aborts the app.
        if self.session.outputs().is_empty() {
            return Err(RuntimeError::Unsupported(
                "the model has no outputs".to_owned(),
            ));
        }

        let tensor = TensorRef::from_array_view((shape.to_vec(), input))?;

        let started = Instant::now();
        let outputs = self.session.run(ort::inputs![tensor])?;
        let elapsed = started.elapsed();

        let (_, values) = outputs[0].try_extract_tensor::<f32>()?;
        let values = values.to_vec();

        drop(outputs);
        self.run_time += elapsed;

        Ok(values)
    }
}
