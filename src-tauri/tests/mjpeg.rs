//! The MJPEG bridge: its HTTP answers, the JPEG parts it streams, and stopping.

use std::io::{Read, Write};
use std::net::TcpStream;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use client::FrameUpdate;
use codec::FRAME_PIXELS;
use lunatrack_lib::mjpeg::MjpegBridge;
use lunatrack_lib::settings::CameraView;

fn default_views() -> [CameraView; 3] {
    std::array::from_fn(|_| CameraView::default())
}

/// A frame of one camera, filled with one gray level.
fn frame(stream: u8, luma: u8) -> FrameUpdate {
    FrameUpdate {
        stream,
        epoch: 0,
        frame_index: 0,
        pixels: Box::new([luma; FRAME_PIXELS]),
    }
}

/// Sends `GET path` and returns the socket, with a read timeout so a test can't hang.
fn get(port: u16, path: &str) -> TcpStream {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).expect("connect");
    stream
        .set_read_timeout(Some(Duration::from_secs(5)))
        .expect("read timeout");

    write!(stream, "GET {path} HTTP/1.1\r\nHost: localhost\r\n\r\n").expect("request");

    stream
}

/// Reads until `done` holds for what has arrived, or the stream ends.
fn read_until(stream: &mut TcpStream, done: impl Fn(&[u8]) -> bool) -> Vec<u8> {
    let mut received = Vec::new();
    let mut buffer = [0; 4096];

    while !done(&received) {
        match stream.read(&mut buffer) {
            Ok(0) | Err(_) => break,
            Ok(len) => received.extend_from_slice(&buffer[..len]),
        }
    }

    received
}

fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack
        .windows(needle.len())
        .position(|window| window == needle)
}

/// Publishes frames of every camera until `stop` is set, as the decode threads would.
fn feed(bridge: &Arc<MjpegBridge>, stop: &Arc<AtomicBool>) -> thread::JoinHandle<()> {
    let tap = bridge.tap();
    let stop = Arc::clone(stop);

    thread::spawn(move || {
        while !stop.load(Ordering::Relaxed) {
            for stream in 0..3 {
                tap(&frame(stream, 128));
            }

            thread::sleep(Duration::from_millis(10));
        }
    })
}

// Property: a camera path streams multipart JPEGs whose Content-Length matches the
// JPEG that follows, and stopping the bridge ends the stream.
#[test]
fn a_camera_path_streams_jpegs_until_stopped() {
    let bridge = Arc::new(MjpegBridge::new(&default_views()));
    let status = bridge.start(0).expect("start on a free port");
    assert!(status.running);
    assert!(status.urls[0].ends_with("/left"), "{:?}", status.urls);

    let stop = Arc::new(AtomicBool::new(false));
    let feeder = feed(&bridge, &stop);

    let mut stream = get(status.port, "/left");
    let received = read_until(&mut stream, |received| {
        find(received, b"\xFF\xD9").is_some() && find(received, b"\xFF\xD8").is_some()
    });

    let text = String::from_utf8_lossy(&received);
    assert!(text.starts_with("HTTP/1.1 200 OK"), "{text}");
    assert!(
        text.contains("multipart/x-mixed-replace;boundary=123456789000000000000987654321"),
        "{text}"
    );
    assert!(
        text.contains("\r\n--123456789000000000000987654321\r\nContent-Type: image/jpeg\r\n"),
        "{text}"
    );
    assert!(text.contains("X-Timestamp: "), "{text}");

    // The part's declared length covers exactly the JPEG, from its start to its end marker.
    let length_at = find(&received, b"Content-Length: ").expect("a part length") + 16;
    let length_end = length_at + find(&received[length_at..], b"\r\n").expect("line end");
    let length: usize = std::str::from_utf8(&received[length_at..length_end])
        .expect("ascii")
        .parse()
        .expect("a number");
    let start = find(&received, b"\xFF\xD8").expect("JPEG start");
    let end = find(&received, b"\xFF\xD9").expect("JPEG end") + 2;
    assert_eq!(end - start, length);

    // The reader is counted while it reads.
    assert_eq!(bridge.status().clients, 1);

    // Stopping ends the stream: the socket closes instead of timing out.
    let stopped = bridge.stop();
    assert!(!stopped.running);

    let started_at = Instant::now();
    read_until(&mut stream, |_| false);
    assert!(
        started_at.elapsed() < Duration::from_secs(3),
        "the stream stayed open"
    );

    stop.store(true, Ordering::Relaxed);
    feeder.join().expect("feeder");
}

// Property: the root lists the camera paths, and an unknown path is a 404.
#[test]
fn the_root_lists_paths_and_others_are_not_found() {
    let bridge = MjpegBridge::new(&default_views());
    let port = bridge.start(0).expect("start").port;

    let mut root = get(port, "/");
    let text = String::from_utf8(read_until(&mut root, |_| false)).expect("utf-8");
    assert!(text.starts_with("HTTP/1.1 200 OK"), "{text}");
    assert!(text.contains("/left\n/right\n/face\n"), "{text}");

    let mut other = get(port, "/nothing");
    let text = String::from_utf8(read_until(&mut other, |_| false)).expect("utf-8");
    assert!(text.starts_with("HTTP/1.1 404"), "{text}");

    bridge.stop();
}

// Property: paths accept a trailing slash, an extension or another case, as some readers send them.
#[test]
fn camera_paths_accept_common_spellings() {
    let bridge = Arc::new(MjpegBridge::new(&default_views()));
    let port = bridge.start(0).expect("start").port;

    let stop = Arc::new(AtomicBool::new(false));
    let feeder = feed(&bridge, &stop);

    for path in ["/right/", "/face.mjpg", "/LEFT?fps=30"] {
        let mut stream = get(port, path);
        let received = read_until(&mut stream, |received| received.len() >= 12);

        assert!(received.starts_with(b"HTTP/1.1 200"), "{path}");
    }

    stop.store(true, Ordering::Relaxed);
    feeder.join().expect("feeder");
    bridge.stop();
}

// Property: a port that is taken is refused with a message, and the bridge stays stopped.
#[test]
fn a_taken_port_is_refused() {
    let first = MjpegBridge::new(&default_views());
    let port = first.start(0).expect("start").port;

    let second = MjpegBridge::new(&default_views());
    let error = second.start(port).expect_err("the port is taken");
    assert!(error.contains("cannot listen"), "{error}");
    assert!(!second.status().running);

    first.stop();
}

// Property: the status counts frames in per camera and frames sent per camera, so a
// slow reader can be told from a slow camera.
#[test]
fn the_status_reports_input_and_sent_rates() {
    let bridge = Arc::new(MjpegBridge::new(&default_views()));
    let port = bridge.start(0).expect("start").port;

    let stop = Arc::new(AtomicBool::new(false));
    let feeder = feed(&bridge, &stop);

    // Only the left eye is read, so only it has frames sent.
    let mut stream = get(port, "/left");
    let reader = thread::spawn(move || read_until(&mut stream, |_| false));

    bridge.status();
    thread::sleep(Duration::from_millis(700));
    let status = bridge.status();

    assert!(status.input_fps.iter().all(|fps| *fps > 10.0), "{status:?}");
    assert!(status.sent_fps[0] > 10.0, "{status:?}");
    assert_eq!(status.sent_fps[1], 0.0, "{status:?}");

    stop.store(true, Ordering::Relaxed);
    feeder.join().expect("feeder");
    bridge.stop();
    reader.join().expect("reader");
}

// Property: the bridge answers on the IPv6 loopback too, where `localhost` goes first on Windows.
#[test]
fn the_ipv6_loopback_answers() {
    let bridge = MjpegBridge::new(&default_views());
    let port = bridge.start(0).expect("start").port;

    let mut stream = TcpStream::connect(("::1", port)).expect("connect over IPv6");
    stream
        .set_read_timeout(Some(Duration::from_secs(5)))
        .expect("read timeout");
    write!(stream, "GET / HTTP/1.1\r\nHost: localhost\r\n\r\n").expect("request");

    let text = String::from_utf8(read_until(&mut stream, |_| false)).expect("utf-8");
    assert!(text.starts_with("HTTP/1.1 200 OK"), "{text}");

    bridge.stop();
}

// Property: a reader that leaves while its camera sends nothing is let go, so it
// stops being counted and its connection closes.
#[test]
fn a_reader_that_leaves_without_frames_is_released() {
    let bridge = MjpegBridge::new(&default_views());
    let port = bridge.start(0).expect("start").port;

    let stream = get(port, "/face");
    let deadline = Instant::now() + Duration::from_secs(3);
    while bridge.status().clients == 0 {
        assert!(Instant::now() < deadline, "the reader was never counted");
        thread::sleep(Duration::from_millis(10));
    }

    drop(stream);

    let deadline = Instant::now() + Duration::from_secs(3);
    while bridge.status().clients != 0 {
        assert!(Instant::now() < deadline, "the reader was never released");
        thread::sleep(Duration::from_millis(10));
    }

    bridge.stop();
}
