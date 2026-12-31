//! The download of LunaTrack-LEAP, from a local server that answers as GitHub does.

use std::collections::HashMap;
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;

use lunatrack_lib::calibration::CalibrationService;
use lunatrack_lib::leap_release::{LeapReleases, ReleaseError};
use lunatrack_lib::tracking::TrackingService;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tracking::adapter::ModelKind;

const FILE: &str = "LunaTrack-LEAP-1.2.0.onnx";

/// A model in the tracking crate's fixtures.
fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../crates/tracking/tests/fixtures")
        .join(name)
}

fn digest(bytes: &[u8]) -> String {
    let hex: String = Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();

    format!("sha256:{hex}")
}

/// Answers GET requests with what was put at their path, and with 404 anywhere else.
struct Server {
    base: String,
    files: Arc<Mutex<HashMap<String, Vec<u8>>>>,
    asked: Arc<Mutex<Vec<String>>>,
}

impl Server {
    fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("a free port");
        let address = listener.local_addr().expect("its address");
        let files = Arc::new(Mutex::new(HashMap::new()));
        let asked = Arc::new(Mutex::new(Vec::new()));

        // The thread ends with the test process.
        let (served, noted) = (Arc::clone(&files), Arc::clone(&asked));
        thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                answer(stream, &served, &noted);
            }
        });

        Self {
            base: format!("http://{address}"),
            files,
            asked,
        }
    }

    fn put(&self, path: &str, body: Vec<u8>) {
        self.files
            .lock()
            .expect("files")
            .insert(path.to_owned(), body);
    }

    /// Releases `bytes` as the model file of `tag`, with nothing wrong about it.
    fn release(&self, tag: &str, bytes: &[u8]) {
        self.put(&format!("/{FILE}"), bytes.to_vec());
        self.put(
            "/latest",
            json!({ "tag_name": tag, "assets": [licence(), self.model(bytes)] })
                .to_string()
                .into_bytes(),
        );
    }

    /// The entry of a model file in GitHub's answer.
    fn model(&self, bytes: &[u8]) -> Value {
        json!({
            "name": FILE,
            "size": bytes.len(),
            "digest": digest(bytes),
            "browser_download_url": format!("{}/{FILE}", self.base),
        })
    }

    fn releases(&self) -> LeapReleases {
        LeapReleases::at(&self.base)
    }

    fn times_asked(&self, path: &str) -> usize {
        let asked = self.asked.lock().expect("asked");

        asked.iter().filter(|other| *other == path).count()
    }
}

/// A file that every release has beside its model.
fn licence() -> Value {
    json!({
        "name": "LICENSE",
        "size": 10,
        "digest": null,
        "browser_download_url": "https://example.com/LICENSE",
    })
}

fn answer(
    mut stream: TcpStream,
    files: &Mutex<HashMap<String, Vec<u8>>>,
    asked: &Mutex<Vec<String>>,
) {
    let mut lines = BufReader::new(&stream).lines().map_while(Result::ok);
    let request = lines.next().unwrap_or_default();
    let path = request.split(' ').nth(1).unwrap_or_default().to_owned();

    // The headers have to be read, or closing the connection would reset it.
    lines.take_while(|line| !line.is_empty()).for_each(drop);

    let body = files.lock().expect("files").get(&path).cloned();
    asked.lock().expect("asked").push(path);

    let status = if body.is_some() {
        "200 OK"
    } else {
        "404 Not Found"
    };
    let body = body.unwrap_or_default();

    let _ = write!(
        stream,
        "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    let _ = stream.write_all(&body);
}

/// A tracking service on folders of its own, which are removed when the test ends.
struct App {
    root: PathBuf,
    tracking: TrackingService,
    calibration: CalibrationService,
}

impl App {
    fn start() -> Self {
        static COUNT: AtomicU64 = AtomicU64::new(0);

        // Test binaries run from `deps/`, where the runtime's DLLs are not.
        tracking::runtime::set_library_dir(Path::new(env!("CARGO_MANIFEST_DIR")).join("runtime"));

        let count = COUNT.fetch_add(1, Ordering::Relaxed);
        let root =
            std::env::temp_dir().join(format!("lunatrack-leap-{}-{count}", std::process::id()));
        let _ = fs::remove_dir_all(&root);

        let calibration = CalibrationService::new(&root.join("state"));
        let tracking = TrackingService::new(&Default::default(), &root.join("state"));
        tracking.start(root.join("models"), &calibration);

        Self {
            root,
            tracking,
            calibration,
        }
    }

    fn import(&self, name: &str, kind: ModelKind) -> Value {
        let state = self
            .tracking
            .import(&fixture(name), kind, &self.calibration)
            .expect("import");

        serde_json::to_value(state).expect("the state as JSON")
    }

    fn download(&self, server: &Server) -> Result<Value, String> {
        self.tracking
            .download_leap(&server.releases(), &self.calibration)
            .map(|state| serde_json::to_value(state).expect("the state as JSON"))
    }

    fn models(&self) -> usize {
        let state = serde_json::to_value(self.tracking.state()).expect("the state as JSON");

        state["models"].as_array().map_or(0, Vec::len)
    }
}

impl Drop for App {
    fn drop(&mut self) {
        self.tracking.shutdown();
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn released_model() -> Vec<u8> {
    fs::read(fixture("leap_release.onnx")).expect("the fixture")
}

// One press is enough: the model is stored under its file's name and runs in the eye slot,
// also when another type was there, whose calibration then makes way.
#[test]
fn newest_model_becomes_the_eye_model() {
    let server = Server::start();
    server.release("v1.2.0", &released_model());

    let app = App::start();
    let before = app.import("next.onnx", ModelKind::EtvrNext);

    let state = app.download(&server).expect("download");
    let model = &state["models"][1];

    assert_eq!(model["name"], "LunaTrack-LEAP-1.2.0");
    assert_eq!(model["kind"], "etvrLeap");
    assert_eq!(model["version"], "1.2.0");
    assert_eq!(state["eye"]["modelId"], model["id"]);
    assert_ne!(state["eye"]["modelId"], before["eye"]["modelId"]);
    assert_eq!(state["calibrationSwap"]["count"], 1);
}

// A version that is there already is chosen again, not downloaded a second time.
#[test]
fn stored_version_is_only_selected() {
    let server = Server::start();
    server.release("v1.2.0", &released_model());

    let app = App::start();
    let first = app.download(&server).expect("download");

    app.tracking
        .select(tracking::adapter::TrackingSlot::Eye, None, &app.calibration)
        .expect("select none");
    let second = app.download(&server).expect("download again");

    assert_eq!(second["eye"]["modelId"], first["eye"]["modelId"]);
    assert_eq!(app.models(), 1);
    assert_eq!(server.times_asked(&format!("/{FILE}")), 1);
}

// Nothing is stored of a file that arrived wrong, or that isn't what its release says.
#[test]
fn wrong_file_is_not_stored() {
    let server = Server::start();
    let app = App::start();

    server.release("v1.2.0", &released_model());
    server.put(&format!("/{FILE}"), b"something else".to_vec());
    assert_eq!(
        app.download(&server),
        Err("the downloaded file is damaged".to_owned())
    );

    server.release("v1.3.0", &released_model());
    assert_eq!(
        app.download(&server),
        Err("the file of release 1.3.0 has another version inside".to_owned())
    );

    server.release("v1.2.0", b"not a model");
    assert!(app.download(&server).is_err());

    assert_eq!(app.models(), 0);
}

// The page tells these two failures by the start of their messages (`src/lib/api/commands.ts`).
#[test]
fn missing_release_and_missing_network_are_told_apart() {
    let server = Server::start();
    let error = server.releases().latest().expect_err("no release");
    assert!(matches!(error, ReleaseError::NoRelease));
    assert_eq!(error.to_string(), "there is no release yet");

    // Nothing listens on a port that was just given back.
    let closed = TcpListener::bind("127.0.0.1:0")
        .and_then(|listener| listener.local_addr())
        .expect("a free port");
    let error = LeapReleases::at(&format!("http://{closed}"))
        .latest()
        .expect_err("no server");
    assert!(matches!(error, ReleaseError::Unreachable(_)));
    assert!(error.to_string().starts_with("GitHub can't be reached: "));
}

// Only a release with one model file, from its own address and with a checksum, is used.
#[test]
fn unclear_release_is_refused() {
    let server = Server::start();
    let model = server.model(b"model");

    let with = |key: &str, value: Value| {
        let mut changed = model.clone();
        changed[key] = value;
        changed
    };

    let cases = [
        json!([licence()]),
        json!([model, model]),
        json!([with("digest", Value::Null)]),
        json!([with("digest", json!("md5:00"))]),
        json!([with("size", json!(65 * 1024 * 1024))]),
        json!([with(
            "browser_download_url",
            json!("https://example.com/m.onnx")
        )]),
        json!("no list"),
    ];

    for assets in cases {
        let answer = json!({ "tag_name": "v1.2.0", "assets": assets }).to_string();
        server.put("/latest", answer.clone().into_bytes());

        let result = server.releases().latest();
        assert!(matches!(result, Err(ReleaseError::Unusable(_))), "{answer}");
    }
}
