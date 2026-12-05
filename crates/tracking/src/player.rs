//! Plays a recording back at its own pace, on a thread of its own.

use std::fs::File;
use std::io::{BufReader, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use serde::Serialize;

use crate::frames::{FRAME_PIXELS, Pixels};
use crate::recording::{Record, RecordingError, RecordingReader, RecordingSummary};

/// The longest sleep between looks at the stop flag.
const STOP_CHECK: Duration = Duration::from_millis(50);

/// Where a replay is, for the UI.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReplayStatus {
    pub path: PathBuf,
    pub position_ms: u64,
    pub duration_ms: u64,

    /// Starts again at the end.
    pub looping: bool,

    /// Times it reached the end.
    pub rounds: u64,

    /// The replay ended: stopped, at the end without looping, or by an error.
    pub done: bool,
    pub error: Option<String>,
}

/// Where the replayed frames go: the stream and the pixels, as the moment comes.
pub type ReplaySink = Box<dyn FnMut(u8, &Pixels) + Send>;

/// A replay in progress, or one that ended and whose status is still shown.
pub struct Player {
    stop: Arc<AtomicBool>,
    status: Arc<Mutex<ReplayStatus>>,
    thread: Mutex<Option<JoinHandle<()>>>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

fn millis(us: u64) -> u64 {
    us / 1000
}

impl Player {
    /// Opens `path` and starts playing it into `sink`. `ended` runs on the thread
    /// once the replay is over, however it ended.
    pub fn start(
        path: &Path,
        looping: bool,
        mut sink: ReplaySink,
        ended: Box<dyn FnOnce() + Send>,
    ) -> Result<Self, RecordingError> {
        let mut reader = RecordingReader::new(BufReader::new(File::open(path)?))?;
        let RecordingSummary { duration_us, .. } = reader.summarize()?;

        let status = Arc::new(Mutex::new(ReplayStatus {
            path: path.to_path_buf(),
            position_ms: 0,
            duration_ms: millis(duration_us),
            looping,
            rounds: 0,
            done: false,
            error: None,
        }));
        let stop = Arc::new(AtomicBool::new(false));

        let thread_status = Arc::clone(&status);
        let thread_stop = Arc::clone(&stop);
        let path = path.to_path_buf();

        let thread = thread::Builder::new()
            .name("tracking-replay".to_owned())
            .spawn(move || {
                let result = play(&path, looping, &mut sink, &thread_stop, &thread_status);

                let mut status = lock(&thread_status);
                status.done = true;
                status.error = result.err().map(|error| error.to_string());
                drop(status);

                ended();
            })?;

        Ok(Self {
            stop,
            status,
            thread: Mutex::new(Some(thread)),
        })
    }

    pub fn status(&self) -> ReplayStatus {
        lock(&self.status).clone()
    }

    /// Ends the replay and waits for its thread.
    pub fn stop(&self) -> ReplayStatus {
        self.stop.store(true, Ordering::Release);

        if let Some(thread) = lock(&self.thread).take() {
            let _ = thread.join();
        }

        self.status()
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        self.stop();
    }
}

/// Sleeps until `until`, waking up to look at `stop`. Returns whether to go on.
fn wait_until(until: Instant, stop: &AtomicBool) -> bool {
    loop {
        if stop.load(Ordering::Acquire) {
            return false;
        }

        let now = Instant::now();
        if now >= until {
            return true;
        }

        thread::sleep((until - now).min(STOP_CHECK));
    }
}

/// The thread's body: each round reads the file from its first record.
fn play(
    path: &Path,
    looping: bool,
    sink: &mut ReplaySink,
    stop: &AtomicBool,
    status: &Mutex<ReplayStatus>,
) -> Result<(), RecordingError> {
    let mut file = BufReader::new(File::open(path)?);
    let mut pixels: Box<Pixels> = Box::new([0; FRAME_PIXELS]);

    loop {
        file.seek(SeekFrom::Start(0))?;
        let mut reader = RecordingReader::new(&mut file)?;
        let started = Instant::now();
        let mut played_any = false;

        while let Some(record) = reader.next_record(&mut pixels)? {
            // Crop changes are for reading the recording later: a replay uses the crops
            // the app has now, so they can be tuned on the same frames.
            let Record::Frame { stream, t_us } = record else {
                continue;
            };

            if !wait_until(started + Duration::from_micros(t_us), stop) {
                return Ok(());
            }

            sink(stream, &pixels);
            played_any = true;
            lock(status).position_ms = millis(t_us);
        }

        lock(status).rounds += 1;

        // A recording without frames would loop without ever waiting.
        if !looping || !played_any || stop.load(Ordering::Acquire) {
            return Ok(());
        }
    }
}
