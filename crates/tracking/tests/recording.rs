//! Recordings: the file format, the live recorder, and replay into the tracker.

use std::fs::{self, File};
use std::io::{BufReader, Cursor};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use calib::{AxisKey, RawSource};
use tracking::adapter::{ModelKind, TrackingSlot};
use tracking::frames::{CameraRole, FRAME_PIXELS, Pixels};
use tracking::preprocess::Crop;
use tracking::recorder::Recorder;
use tracking::recording::{
    MAGIC, Record, RecordingError, RecordingHeader, RecordingReader, RecordingWriter,
};
use tracking::runtime::{self, Provider};
use tracking::service::{RecordRequest, Tracker};
use tracking::worker::{LoadRequest, SlotState};

/// How long any wait may last before the test fails.
const LIMIT: Duration = Duration::from_secs(5);

/// A folder of its own per test, removed afterwards.
struct TempDir(PathBuf);

impl TempDir {
    fn new() -> Self {
        static COUNT: AtomicU64 = AtomicU64::new(0);

        let count = COUNT.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "lunatrack-recording-{}-{count}",
            std::process::id()
        ));

        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).expect("create the test folder");

        Self(path)
    }

    fn file(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn uniform(value: u8) -> Box<Pixels> {
    vec![value; FRAME_PIXELS]
        .into_boxed_slice()
        .try_into()
        .unwrap()
}

fn header(cameras: Vec<u8>) -> RecordingHeader {
    RecordingHeader {
        started_unix_ms: 1_796_000_000_000,
        cameras,
        crops: [Crop::FULL; 3],
        sensor: serde_json::json!({ "0": { "FLIP_X": 1 } }),
    }
}

fn turned() -> Crop {
    Crop {
        center_x: 100.0,
        center_y: 90.5,
        width: 120.0,
        height: 80.0,
        angle_deg: -30.0,
    }
}

/// Every record of a recording in memory, with each frame's first pixel.
fn records_of(bytes: Vec<u8>) -> (RecordingHeader, Vec<(Record, u8)>) {
    let mut reader = RecordingReader::new(Cursor::new(bytes)).expect("a recording");
    let mut pixels = uniform(0);
    let mut records = Vec::new();

    while let Some(record) = reader.next_record(&mut pixels).expect("readable") {
        records.push((record, pixels[0]));
    }

    (reader.header().clone(), records)
}

fn polled(mut condition: impl FnMut() -> bool) -> bool {
    let end = Instant::now() + LIMIT;

    while Instant::now() < end {
        if condition() {
            return true;
        }

        thread::sleep(Duration::from_millis(5));
    }

    false
}

// What is written reads back the same: header, frames with their stream, time and
// pixels, and crop changes.
#[test]
fn records_read_back() {
    let mut writer = RecordingWriter::new(Vec::new(), &header(vec![0, 2])).unwrap();
    writer.frame(0, 0, &uniform(7)).unwrap();
    writer.crop(0, 1_500, turned()).unwrap();
    writer.frame(2, 33_000, &uniform(9)).unwrap();
    let bytes = writer.finish().unwrap();

    let (found, records) = records_of(bytes);

    assert_eq!(found, header(vec![0, 2]));
    assert_eq!(
        records,
        [
            (Record::Frame { stream: 0, t_us: 0 }, 7),
            (
                Record::Crop {
                    camera: 0,
                    t_us: 1_500,
                    crop: turned()
                },
                7
            ),
            (
                Record::Frame {
                    stream: 2,
                    t_us: 33_000
                },
                9
            ),
        ]
    );
}

// A recording cut off in the middle of a frame keeps every whole record before it.
#[test]
fn a_cut_off_recording_keeps_what_was_whole() {
    let mut writer = RecordingWriter::new(Vec::new(), &header(vec![1])).unwrap();
    writer.frame(1, 0, &uniform(3)).unwrap();
    writer.frame(1, 40_000, &uniform(4)).unwrap();
    let mut bytes = writer.finish().unwrap();
    bytes.truncate(bytes.len() - 100);

    let (_, records) = records_of(bytes);

    assert_eq!(records, [(Record::Frame { stream: 1, t_us: 0 }, 3)]);
}

// Another file, or one from a newer format, is refused before anything is read.
#[test]
fn other_files_are_refused() {
    let not_ours = RecordingReader::new(Cursor::new(b"PK\x03\x04 a zip file".to_vec()));
    assert!(matches!(not_ours, Err(RecordingError::NotARecording)));

    let mut newer = RecordingWriter::new(Vec::new(), &header(vec![0]))
        .unwrap()
        .finish()
        .unwrap();
    newer[MAGIC.len() - 1] += 1;
    assert!(matches!(
        RecordingReader::new(Cursor::new(newer)),
        Err(RecordingError::NewerVersion)
    ));
}

// The summary counts each stream's frames and takes the last frame's time.
#[test]
fn summary_counts_frames() {
    let dir = TempDir::new();
    let path = dir.file("summary.ltrec");

    let mut writer =
        RecordingWriter::new(File::create(&path).unwrap(), &header(vec![0, 1])).unwrap();
    for index in 0..5_u64 {
        writer.frame(0, index * 20_000, &uniform(1)).unwrap();
    }
    writer.crop(1, 50_000, turned()).unwrap();
    writer.frame(1, 90_000, &uniform(2)).unwrap();
    writer.finish().unwrap();

    let mut reader = RecordingReader::new(BufReader::new(File::open(&path).unwrap())).unwrap();
    let summary = reader.summarize().unwrap();

    assert_eq!(summary.frames, [5, 1, 0]);
    assert_eq!(summary.duration_us, 90_000);
}

// The recorder writes the chosen cameras only, notes crop changes, and stops on its
// own at the time limit.
#[test]
fn recorder_keeps_the_chosen_cameras() {
    let dir = TempDir::new();
    let path = dir.file("live.ltrec");

    let recorder = Recorder::start(&path, &header(vec![0]), Duration::from_secs(60)).unwrap();
    let now = Instant::now();
    recorder.frame(0, &uniform(5), now);
    recorder.frame(1, &uniform(6), now);
    recorder.crop(CameraRole::LeftEye, turned(), now);
    recorder.frame(0, &uniform(7), now + Duration::from_millis(30));

    let status = recorder.stop();
    assert!(status.done);
    assert_eq!(status.error, None);
    assert_eq!(status.frames, [2, 0, 0]);
    assert_eq!(status.bytes, fs::metadata(&path).unwrap().len());

    let (_, records) = records_of(fs::read(&path).unwrap());
    let firsts: Vec<u8> = records
        .iter()
        .filter(|(record, _)| matches!(record, Record::Frame { .. }))
        .map(|(_, first)| *first)
        .collect();
    assert_eq!(firsts, [5, 7]);
    assert!(
        records
            .iter()
            .any(|(record, _)| matches!(record, Record::Crop { camera: 0, .. }))
    );

    let short = Recorder::start(
        &dir.file("short.ltrec"),
        &header(vec![0]),
        Duration::from_millis(50),
    )
    .unwrap();
    assert!(polled(|| short.status().done), "the time limit ends it");
    short.frame(0, &uniform(1), Instant::now());
    assert_eq!(short.status().frames, [0, 0, 0]);
}

/// The face fixture, with the runtime pointed at its DLLs.
fn face_model() -> LoadRequest {
    if let Some(dir) = option_env!("TRACKING_RUNTIME_DIR") {
        runtime::set_library_dir(dir);
    }

    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/face.onnx");

    LoadRequest {
        kind: ModelKind::BabbleFace,
        bytes: Arc::from(fs::read(path).unwrap()),
        provider: Provider::Cpu,
        cpu_threads: 1,
        cheek: None,
    }
}

// A replay feeds the models in place of the live frames, goes to the preview, and
// hands the models back to the live frames at its end.
#[test]
fn replay_feeds_the_models() {
    let dir = TempDir::new();
    let path = dir.file("replay.ltrec");

    let mut writer = RecordingWriter::new(File::create(&path).unwrap(), &header(vec![2])).unwrap();
    for index in 0..10_u64 {
        writer.frame(2, index * 10_000, &uniform(40)).unwrap();
    }
    writer.finish().unwrap();

    let tracker = Tracker::default();
    tracker.spawn().unwrap();
    tracker.load(face_model());
    assert!(polled(
        || tracker.status(TrackingSlot::Face).state == SlotState::Running
    ));

    let previewed = Arc::new(Mutex::new(Vec::new()));
    let seen = Arc::clone(&previewed);
    tracker
        .start_replay(
            &path,
            false,
            Box::new(move |stream, _| seen.lock().unwrap().push(stream)),
        )
        .unwrap();

    let mut source = tracker.source(Instant::now());
    let jaw = AxisKey::new("jaw_open", "center", "openness");
    let mut reached = false;

    assert!(polled(|| {
        reached |= source
            .drain(0.0)
            .iter()
            .any(|(_, frame)| frame.get(&jaw).is_some());

        reached && !tracker.is_replaying()
    }));

    let status = tracker.replay_status().unwrap();
    assert!(status.done);
    assert_eq!(status.rounds, 1);
    assert_eq!(status.duration_ms, 90);
    assert_eq!(*previewed.lock().unwrap(), [2; 10]);

    assert!(tracker.shutdown(Duration::from_secs(2)));
}

// A recording that doesn't exist can't start, and leaves the live frames in charge.
#[test]
fn a_missing_recording_does_not_start() {
    let tracker = Tracker::default();
    let missing = TempDir::new().file("missing.ltrec");

    assert!(
        tracker
            .start_replay(&missing, true, Box::new(|_, _| {}))
            .is_err()
    );
    assert!(!tracker.is_replaying());
}

// Recording from the tracker takes the crops in use into the header.
#[test]
fn tracker_records_with_its_crops() {
    let dir = TempDir::new();
    let path = dir.file("tracker.ltrec");
    let tracker = Tracker::default();
    tracker.set_crop(CameraRole::RightEye, turned());

    tracker
        .start_recording(
            &path,
            RecordRequest {
                cameras: vec![1],
                max: Duration::from_secs(10),
                started_unix_ms: 1,
                sensor: serde_json::Value::Null,
            },
        )
        .unwrap();
    tracker.publish_frame(1, &uniform(8));
    let status = tracker.stop_recording().unwrap();

    assert_eq!(status.frames, [0, 1, 0]);

    let (found, _) = records_of(fs::read(&path).unwrap());
    assert_eq!(found.crops[1], turned());
    assert_eq!(found.cameras, [1]);
}
