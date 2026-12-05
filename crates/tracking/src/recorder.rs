//! Records live frames to a file on a thread of its own.
//!
//! Frames come from the client's decode threads, which must never wait for a disk, so
//! each one is copied into a bounded queue and dropped when the queue is full. The
//! status counts what was dropped.

use std::fs::File;
use std::io::BufWriter;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, RecvTimeoutError, SyncSender, TrySendError};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use serde::Serialize;

use crate::frames::{CameraRole, Pixels};
use crate::preprocess::Crop;
use crate::recording::{RecordingError, RecordingHeader, RecordingWriter};

/// Frames that may wait for the disk, about a second of both eyes at full rate.
const QUEUE_FRAMES: usize = 128;

/// The file's write buffer.
const WRITE_BUFFER_BYTES: usize = 4 << 20;

/// How often the writer looks at the clock while no frame comes.
const IDLE_CHECK: Duration = Duration::from_millis(100);

/// What a recording is doing, for the UI.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RecorderStatus {
    pub path: PathBuf,

    /// The camera streams being recorded.
    pub cameras: Vec<u8>,
    pub elapsed_ms: u64,
    pub max_ms: u64,

    /// Frames written per camera stream.
    pub frames: [u64; 3],

    /// Frames the disk didn't keep up with.
    pub dropped: u64,
    pub bytes: u64,

    /// The recording ended: stopped, at its time limit, or by an error.
    pub done: bool,
    pub error: Option<String>,
}

enum Item {
    Frame {
        stream: u8,
        t_us: u64,
        pixels: Box<Pixels>,
    },
    Crop {
        camera: u8,
        t_us: u64,
        crop: Crop,
    },
}

/// A recording in progress, or one that ended and whose status is still shown.
pub struct Recorder {
    started: Instant,
    max: Duration,
    cameras: [bool; 3],

    /// `None` once stopping, which ends the writer.
    sender: Mutex<Option<SyncSender<Item>>>,
    status: Arc<Mutex<RecorderStatus>>,
    thread: Mutex<Option<JoinHandle<()>>>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

fn millis(duration: Duration) -> u64 {
    u64::try_from(duration.as_millis()).unwrap_or(u64::MAX)
}

impl Recorder {
    /// Creates `path` and starts writing. `max` ends the recording on its own.
    pub fn start(
        path: &Path,
        header: &RecordingHeader,
        max: Duration,
    ) -> Result<Self, RecordingError> {
        let file = File::create(path)?;
        let mut writer =
            RecordingWriter::new(BufWriter::with_capacity(WRITE_BUFFER_BYTES, file), header)?;

        let mut cameras = [false; 3];
        for camera in &header.cameras {
            if let Some(chosen) = cameras.get_mut(usize::from(*camera)) {
                *chosen = true;
            }
        }

        let status = Arc::new(Mutex::new(RecorderStatus {
            path: path.to_path_buf(),
            cameras: header.cameras.clone(),
            elapsed_ms: 0,
            max_ms: millis(max),
            frames: [0; 3],
            dropped: 0,
            bytes: writer.bytes(),
            done: false,
            error: None,
        }));

        let (sender, receiver) = mpsc::sync_channel(QUEUE_FRAMES);
        let started = Instant::now();
        let thread_status = Arc::clone(&status);

        let thread = thread::Builder::new()
            .name("tracking-recorder".to_owned())
            .spawn(move || {
                let mut failure = None;

                loop {
                    let item = match receiver.recv_timeout(IDLE_CHECK) {
                        Ok(item) => item,
                        // Nothing more comes once the time is up, so the file can be finished.
                        Err(RecvTimeoutError::Timeout) if started.elapsed() < max => continue,
                        Err(_) => break,
                    };

                    let written = match item {
                        Item::Frame {
                            stream,
                            t_us,
                            pixels,
                        } => writer.frame(stream, t_us, &pixels).map(|()| Some(stream)),
                        Item::Crop { camera, t_us, crop } => {
                            writer.crop(camera, t_us, crop).map(|()| None)
                        }
                    };

                    match written {
                        Ok(stream) => {
                            let mut status = lock(&thread_status);
                            status.bytes = writer.bytes();
                            if let Some(count) =
                                stream.and_then(|stream| status.frames.get_mut(usize::from(stream)))
                            {
                                *count += 1;
                            }
                        }
                        Err(error) => {
                            failure = Some(error.to_string());
                            break;
                        }
                    }
                }

                let finished = writer.finish();

                let mut status = lock(&thread_status);
                status.done = true;
                status.elapsed_ms = millis(started.elapsed().min(max));
                status.error = failure.or_else(|| finished.err().map(|error| error.to_string()));
            })?;

        Ok(Self {
            started,
            max,
            cameras,
            sender: Mutex::new(Some(sender)),
            status,
            thread: Mutex::new(Some(thread)),
        })
    }

    /// Microseconds since the start, or `None` once the time is up.
    fn time_of(&self, at: Instant) -> Option<u64> {
        let elapsed = at.saturating_duration_since(self.started);

        (elapsed < self.max).then(|| u64::try_from(elapsed.as_micros()).unwrap_or(u64::MAX))
    }

    fn send(&self, item: Item) {
        let sender = lock(&self.sender);
        let Some(sender) = sender.as_ref() else {
            return;
        };

        match sender.try_send(item) {
            Ok(()) => {}
            Err(TrySendError::Full(Item::Frame { .. })) => lock(&self.status).dropped += 1,
            // A dropped crop change would leave the rest of the file with the wrong crop,
            // so it waits; it happens a few times a second at most.
            Err(TrySendError::Full(item)) => {
                let _ = sender.send(item);
            }
            Err(TrySendError::Disconnected(_)) => {}
        }
    }

    /// Takes a live frame that arrived at `at`, if its camera is recorded.
    pub fn frame(&self, stream: u8, pixels: &Pixels, at: Instant) {
        if !self
            .cameras
            .get(usize::from(stream))
            .copied()
            .unwrap_or(false)
        {
            return;
        }
        let Some(t_us) = self.time_of(at) else {
            return;
        };

        self.send(Item::Frame {
            stream,
            t_us,
            pixels: Box::new(*pixels),
        });
    }

    /// Notes a change of a camera's crop.
    pub fn crop(&self, role: CameraRole, crop: Crop, at: Instant) {
        let Some(t_us) = self.time_of(at) else {
            return;
        };

        self.send(Item::Crop {
            camera: role.index() as u8,
            t_us,
            crop,
        });
    }

    /// Where the recording is now.
    pub fn status(&self) -> RecorderStatus {
        let mut status = lock(&self.status).clone();

        // The writer sets the final figure when it ends.
        if !status.done {
            status.elapsed_ms = millis(self.started.elapsed().min(self.max));
        }

        status
    }

    /// Ends the recording, waits for the file to be written out, and returns how it ended.
    pub fn stop(&self) -> RecorderStatus {
        drop(lock(&self.sender).take());

        if let Some(thread) = lock(&self.thread).take() {
            let _ = thread.join();
        }

        self.status()
    }
}

impl Drop for Recorder {
    fn drop(&mut self) {
        self.stop();
    }
}
