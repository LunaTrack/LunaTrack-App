//! The settings file of VRCFaceTracking's Babble module.
//!
//! Module 4.0.0 and older take the eyes only when `IsEyeSupported` is true in their
//! `BabbleConfig.json`, which they read when VRCFaceTracking starts. Newer ones also
//! take a request over OSC, which `tracking::osc` sends.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::Serialize;
use serde_json::{Map, Value};

/// Where VRCFaceTracking keeps its modules, inside the user's roaming data folder.
const MODULES_DIR: [&str; 2] = ["VRCFaceTracking", "CustomLibs"];

/// The module's settings file, in the module's folder.
const CONFIG_FILE: &str = "BabbleConfig.json";

/// Whether the module takes eye data. Its own default is no, also when this is missing.
const EYES_KEY: &str = "IsEyeSupported";

/// Suffix of the temporary file used for the atomic save.
const TEMP_SUFFIX: &str = ".tmp";

/// The Babble module as its settings file describes it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VrcftModule {
    /// Whether it takes eye data, or `None` without a settings file that can be read.
    pub eyes: Option<bool>,
}

/// The folder of VRCFaceTracking's modules, which may not exist.
pub fn modules_dir(data_dir: &Path) -> PathBuf {
    data_dir.join(MODULES_DIR[0]).join(MODULES_DIR[1])
}

/// Reads the module's settings in `modules`. With more than one copy of the module, the
/// eyes count as on only when every copy has them on, since any of them can be the one
/// that runs.
pub fn read_module(modules: &Path) -> VrcftModule {
    let eyes = config_files(modules)
        .iter()
        .filter_map(|path| read_config(path).ok())
        .map(|config| takes_eyes(&config))
        .reduce(|all, eyes| all && eyes);

    VrcftModule { eyes }
}

/// Turns the eyes on in every copy of the module's settings in `modules`, and leaves the
/// other settings as they are. VRCFaceTracking has to restart to notice.
pub fn enable_eyes(modules: &Path) -> Result<VrcftModule, String> {
    let files = config_files(modules);
    if files.is_empty() {
        return Err("The settings of the Babble module weren't found.".to_owned());
    }

    for path in files {
        let failed = |error: io::Error| format!("Can't change {}: {error}", path.display());

        let mut config = read_config(&path).map_err(failed)?;
        if takes_eyes(&config) {
            continue;
        }

        config.insert(EYES_KEY.to_owned(), Value::Bool(true));
        write_config(&path, &config).map_err(failed)?;
    }

    Ok(read_module(modules))
}

/// The module's settings files. VRCFaceTracking gives each module a folder of its own; one
/// that was copied in by hand lies beside those folders.
fn config_files(modules: &Path) -> Vec<PathBuf> {
    let folders = fs::read_dir(modules)
        .into_iter()
        .flatten()
        .filter_map(|entry| Some(entry.ok()?.path()));

    std::iter::once(modules.to_path_buf())
        .chain(folders)
        .map(|folder| folder.join(CONFIG_FILE))
        .filter(|path| path.is_file())
        .collect()
}

fn takes_eyes(config: &Map<String, Value>) -> bool {
    config.get(EYES_KEY).and_then(Value::as_bool) == Some(true)
}

fn read_config(path: &Path) -> io::Result<Map<String, Value>> {
    let text = fs::read_to_string(path)?;

    // Some editors save a byte order mark. The module accepts it, serde_json doesn't.
    let text = text.trim_start_matches('\u{feff}');

    serde_json::from_str(text).map_err(io::Error::from)
}

/// Replaces the file in one step, so the module never reads half of it.
fn write_config(path: &Path, config: &Map<String, Value>) -> io::Result<()> {
    let text = serde_json::to_string_pretty(config)?;

    let mut temp = path.as_os_str().to_owned();
    temp.push(TEMP_SUFFIX);
    let temp = PathBuf::from(temp);

    let written = fs::write(&temp, text).and_then(|()| fs::rename(&temp, path));
    if written.is_err() {
        // Do not leave the temporary file behind.
        let _ = fs::remove_file(&temp);
    }

    written
}
