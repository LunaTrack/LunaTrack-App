//! The Babble module's settings file, as VRCFaceTracking's folder can hold it.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use lunatrack_lib::vrcft::{enable_eyes, modules_dir, read_module};
use serde_json::{Value, json};

/// A data folder of one test, removed when the test ends.
struct DataDir(PathBuf);

impl DataDir {
    fn new() -> Self {
        static COUNT: AtomicU64 = AtomicU64::new(0);

        let count = COUNT.fetch_add(1, Ordering::Relaxed);
        let root =
            std::env::temp_dir().join(format!("lunatrack-vrcft-{}-{count}", std::process::id()));

        // A folder left by an earlier run with the same id must not leak into this test.
        let _ = fs::remove_dir_all(&root);

        Self(root)
    }

    fn modules(&self) -> PathBuf {
        modules_dir(&self.0)
    }

    /// Writes the settings of the module in `folder`, and returns the file.
    fn write(&self, folder: &str, text: &str) -> PathBuf {
        let dir = self.modules().join(folder);
        fs::create_dir_all(&dir).expect("the module's folder");

        let path = dir.join("BabbleConfig.json");
        fs::write(&path, text).expect("write");

        path
    }
}

impl Drop for DataDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// The settings as module 4.0.0 has them.
fn config(eyes: bool) -> Value {
    json!({
        "Host": "127.0.0.1",
        "Port": 8888,
        "IsEyeSupported": eyes,
        "IsFaceSupported": true,
        "LinkEnabled": true,
        "LinkPort": 6767
    })
}

fn saved(path: &Path) -> Value {
    serde_json::from_str(&fs::read_to_string(path).expect("read")).expect("JSON")
}

// Property: turning the eyes on changes that one setting, and no temporary file stays behind.
#[test]
fn eyes_are_turned_on_and_the_rest_is_kept() {
    let data = DataDir::new();
    let path = data.write("360b014b", &config(false).to_string());
    assert_eq!(read_module(&data.modules()).eyes, Some(false));

    let module = enable_eyes(&data.modules()).expect("enabled");

    assert_eq!(module.eyes, Some(true));
    assert_eq!(saved(&path), config(true));
    assert_eq!(
        fs::read_dir(path.parent().expect("a folder"))
            .expect("list")
            .count(),
        1
    );
}

// Property: a file that already has the eyes on is not written again.
#[test]
fn eyes_that_are_on_are_left_alone() {
    let data = DataDir::new();
    let text = config(true).to_string();
    let path = data.write("360b014b", &text);

    enable_eyes(&data.modules()).expect("nothing to do");

    assert_eq!(fs::read_to_string(path).expect("read"), text);
}

// Property: a byte order mark and a missing setting are both fine, and the missing one counts as off, as in the module.
#[test]
fn a_hand_edited_file_is_understood() {
    let data = DataDir::new();
    let path = data.write("360b014b", "\u{feff}{ \"Port\": 9000 }");
    assert_eq!(read_module(&data.modules()).eyes, Some(false));

    enable_eyes(&data.modules()).expect("enabled");

    assert_eq!(
        saved(&path),
        json!({ "Port": 9000, "IsEyeSupported": true })
    );
}

// Property: every copy of the module is turned on, also one that lies beside the module folders.
#[test]
fn every_copy_of_the_module_is_turned_on() {
    let data = DataDir::new();
    let registry = data.write("360b014b", &config(true).to_string());
    let by_hand = data.write("", &config(false).to_string());
    assert_eq!(read_module(&data.modules()).eyes, Some(false));

    enable_eyes(&data.modules()).expect("enabled");

    assert_eq!(saved(&registry), config(true));
    assert_eq!(saved(&by_hand), config(true));
}

// Property: without the module there is nothing to show, turning on fails with a reason, and nothing is created.
#[test]
fn without_the_module_nothing_is_created() {
    let data = DataDir::new();

    assert_eq!(read_module(&data.modules()).eyes, None);
    assert!(enable_eyes(&data.modules()).is_err());
    assert!(!data.modules().exists());
}

// Property: a broken file is reported and kept, never replaced.
#[test]
fn a_broken_file_is_kept() {
    let data = DataDir::new();
    let path = data.write("360b014b", "{ \"Port\": ");

    assert_eq!(read_module(&data.modules()).eyes, None);
    let error = enable_eyes(&data.modules()).expect_err("refused");

    assert!(error.contains("BabbleConfig.json"), "{error}");
    assert_eq!(fs::read_to_string(path).expect("read"), "{ \"Port\": ");
}
