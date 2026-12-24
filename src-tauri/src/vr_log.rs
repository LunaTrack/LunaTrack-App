//! The VR thread's diagnostic log.
//!
//! An overlay call can fail while someone else wears the headset. The status only keeps
//! the last error, and SteamVR's own log of this app is soon overwritten by the checks
//! for a running SteamVR, so what led up to a failure is written to a file: what was
//! shown, how many uploads were left, and how long the failure lasted.

use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::Path;
use std::time::{Duration, Instant};

/// The file's name in the app config folder.
pub const FILE_NAME: &str = "vr-diagnostics.log";

/// A file larger than this at startup is put aside as `.previous`, replacing the last one.
const MAX_BYTES: u64 = 2 * 1024 * 1024;

/// How often a failure that goes on is logged again.
const REPEAT_INTERVAL: Duration = Duration::from_secs(5);

/// Appends lines to the file and passes them to `tracing`.
pub struct VrLog {
    /// `None` when the file can't be written; then lines only go to `tracing`.
    file: Option<File>,
}

impl VrLog {
    /// Opens the log at `path`. A file that can't be opened never stops VR.
    pub fn open(path: Option<&Path>) -> Self {
        let file = path.and_then(|path| {
            if std::fs::metadata(path).is_ok_and(|meta| meta.len() > MAX_BYTES)
                && let Err(error) = std::fs::rename(path, path.with_extension("previous.log"))
            {
                tracing::warn!("cannot put the old VR log aside: {error}");
            }

            OpenOptions::new()
                .create(true)
                .append(true)
                .open(path)
                .inspect_err(|error| tracing::warn!("cannot open the VR log: {error}"))
                .ok()
        });

        Self { file }
    }

    pub fn info(&mut self, message: &str) {
        tracing::info!("{message}");
        self.write("INFO", message);
    }

    pub fn warn(&mut self, message: &str) {
        tracing::warn!("{message}");
        self.write("WARN", message);
    }

    /// Local time, so a line can be matched with SteamVR's logs.
    fn write(&mut self, level: &str, message: &str) {
        let Some(file) = &mut self.file else {
            return;
        };
        let now = chrono::Local::now().format("%Y-%m-%d %H:%M:%S%.3f");

        if let Err(error) = writeln!(file, "{now} {level} {message}") {
            tracing::warn!("cannot write the VR log: {error}");
            self.file = None;
        }
    }
}

/// Follows drawing that fails frame after frame, so it takes a few lines, not 90 a
/// second: one when it starts, one every [`REPEAT_INTERVAL`] and one when it ends.
#[derive(Default)]
pub struct Outage {
    current: Option<Failing>,
}

struct Failing {
    since: Instant,
    frames: u64,
    logged: Instant,
}

impl Outage {
    /// Counts a failed frame at `now`; the line to log, if one is due.
    pub fn failed(&mut self, now: Instant, error: &str) -> Option<String> {
        let Some(failing) = &mut self.current else {
            self.current = Some(Failing {
                since: now,
                frames: 1,
                logged: now,
            });

            return Some(format!("drawing started to fail: {error}"));
        };

        failing.frames += 1;
        if now.duration_since(failing.logged) < REPEAT_INTERVAL {
            return None;
        }
        failing.logged = now;

        Some(format!(
            "drawing still fails after {:.1} s, {} frames: {error}",
            now.duration_since(failing.since).as_secs_f32(),
            failing.frames
        ))
    }

    /// Ends the outage, if there is one; `how` says what ended it.
    pub fn end(&mut self, now: Instant, how: &str) -> Option<String> {
        self.current.take().map(|failing| {
            format!(
                "{how} after {:.1} s and {} failed frames",
                now.duration_since(failing.since).as_secs_f32(),
                failing.frames
            )
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_outage_logs_its_start_now_and_then_and_its_end() {
        // Property: a failure on every frame logs at the start, every 5 s and at the end.
        let start = Instant::now();
        let mut outage = Outage::default();

        let lines: Vec<String> = (0..1100)
            .filter_map(|frame| outage.failed(start + Duration::from_millis(frame * 10), "E"))
            .collect();

        assert_eq!(lines.len(), 3, "{lines:?}");
        assert!(lines[0].contains("started to fail: E"));
        assert!(lines[1].contains("5.0 s, 501 frames"), "{}", lines[1]);

        let end = outage
            .end(start + Duration::from_secs(11), "recovered")
            .expect("an outage was going on");
        assert!(end.contains("11.0 s and 1100 failed frames"), "{end}");
        assert_eq!(outage.end(start, "recovered"), None);
    }

    #[test]
    fn the_log_appends_and_puts_a_large_file_aside() {
        // Property: lines survive a reopen, and a file over the limit starts anew.
        let dir = std::env::temp_dir().join(format!("lunatrack-vr-log-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(FILE_NAME);

        VrLog::open(Some(&path)).info("first");
        VrLog::open(Some(&path)).warn("second");
        let text = std::fs::read_to_string(&path).unwrap();
        assert_eq!(text.lines().count(), 2);
        assert!(text.contains("INFO first") && text.contains("WARN second"));

        std::fs::write(&path, vec![b'x'; MAX_BYTES as usize + 1]).unwrap();
        VrLog::open(Some(&path)).info("third");
        assert!(std::fs::read_to_string(&path).unwrap().contains("third"));
        assert!(std::fs::metadata(&path).unwrap().len() < 100);
        assert!(path.with_extension("previous.log").exists());

        std::fs::remove_dir_all(&dir).unwrap();
    }
}
