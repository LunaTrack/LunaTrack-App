//! Developer tool: serves the cameras as MJPEG streams on localhost, so other
//! tracking apps (EyeTrackVR, Baballonia) can read LunaTrack frames directly.
//!
//! Each camera has its own path: `/left`, `/right` and `/face`. Frames go through
//! the same turn and zoom as the Tracking page shows and the models read, so the
//! page's crop applies to the stream too. The server binds the loopback address
//! only; nothing outside this PC can connect.
//!
//! The bridge is not saved: every app start begins with it off.

use std::io::{self, BufRead, BufReader, Write};
use std::net::{Ipv4Addr, Ipv6Addr, SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use client::FrameUpdate;
use jpeg_encoder::{ColorType, Encoder};
use serde::Serialize;
use tracking::frames::{CameraRole, FRAME_PIXELS, FRAME_SIDE, Pixels};
use tracking::preprocess::{View, apply_view};

use crate::settings::CameraView;
use crate::state::lock;
use crate::tracking::view_of;

/// The port the bridge offers before the user picks another.
pub const DEFAULT_PORT: u16 = 8085;

/// JPEG quality. The frames are small, so a high quality costs little.
const QUALITY: u8 = 90;

/// How often the accept loop looks at the stop flag.
const ACCEPT_POLL: Duration = Duration::from_millis(100);

/// How long a client waits for a frame before it looks at the stop flag again.
const FRAME_WAIT: Duration = Duration::from_millis(250);

/// A reader that stops reading gets dropped after this long, so it can't hold a thread.
const WRITE_TIMEOUT: Duration = Duration::from_secs(5);

/// How long a client gets to send its request line and headers.
const READ_TIMEOUT: Duration = Duration::from_secs(5);

/// Separates the JPEGs in the multipart reply. The same one as OpenIris, the
/// EyeTrackVR camera firmware, whose stream both target apps already read.
const BOUNDARY: &str = "123456789000000000000987654321";

/// The shortest window the rates are measured over.
const RATE_WINDOW: Duration = Duration::from_millis(500);

/// The URL path of each camera, in stream order.
const PATHS: [&str; 3] = ["left", "right", "face"];

/// What the Developer page shows about the bridge.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BridgeStatus {
    pub running: bool,

    /// The port in use while running, or the one the next start uses.
    pub port: u16,

    /// One URL per camera, in stream order: left eye, right eye, face.
    pub urls: Vec<String>,

    /// How many streams are being read now.
    pub clients: usize,

    /// Frames per second that reached the bridge from each camera.
    pub input_fps: [f32; 3],

    /// Frames per second sent for each camera, summed over its readers.
    pub sent_fps: [f32; 3],
}

/// The frame counts at the start of the current rate window, and the rates of the last one.
struct Rates {
    at: Instant,
    arrived: [u64; 3],
    sent: [u64; 3],
    input_fps: [f32; 3],
    sent_fps: [f32; 3],
}

/// The newest frame of each camera, as it arrived.
struct Latest {
    pixels: [Box<Pixels>; 3],

    /// Counts each camera's frames, so a client knows when one is new.
    seq: [u64; 3],
}

/// What the tap, the accept loop and the client threads share.
struct Shared {
    latest: Mutex<Latest>,
    changed: Condvar,

    /// Frames are only copied while the server runs.
    running: AtomicBool,

    /// How each camera is turned and zoomed.
    views: Mutex<[View; 3]>,

    clients: AtomicUsize,

    /// Frames that reached the bridge and frames sent, per camera, for the rates.
    arrived: [AtomicU64; 3],
    sent: [AtomicU64; 3],
}

/// The accept thread of a running server.
struct Server {
    port: u16,
    accept: JoinHandle<()>,
}

/// The MJPEG server and the frames it serves.
pub struct MjpegBridge {
    shared: Arc<Shared>,
    server: Mutex<Option<Server>>,

    /// The port of the last start, offered again by the next one.
    port: Mutex<u16>,

    rates: Mutex<Rates>,
}

impl MjpegBridge {
    /// A stopped bridge with the views it applies.
    pub fn new(views: &[CameraView; 3]) -> Self {
        let bridge = Self {
            shared: Arc::new(Shared {
                latest: Mutex::new(Latest {
                    pixels: std::array::from_fn(|_| Box::new([0; FRAME_PIXELS])),
                    seq: [0; 3],
                }),
                changed: Condvar::new(),
                running: AtomicBool::new(false),
                views: Mutex::new([View::PLAIN; 3]),
                clients: AtomicUsize::new(0),
                arrived: Default::default(),
                sent: Default::default(),
            }),
            server: Mutex::new(None),
            port: Mutex::new(DEFAULT_PORT),
            rates: Mutex::new(Rates {
                at: Instant::now(),
                arrived: [0; 3],
                sent: [0; 3],
                input_fps: [0.0; 3],
                sent_fps: [0.0; 3],
            }),
        };
        bridge.set_views(views);

        bridge
    }

    /// What the client's decode threads call for each frame. Costs one load while
    /// the bridge is off.
    pub fn tap(&self) -> impl Fn(&FrameUpdate) + Send + Sync + 'static {
        let shared = Arc::clone(&self.shared);

        move |frame| shared.publish(frame.stream, &frame.pixels)
    }

    /// Applies the camera views, the same ones the models read.
    pub fn set_views(&self, views: &[CameraView; 3]) {
        let mut stored = lock(&self.shared.views);

        for (slot, view) in stored.iter_mut().zip(views) {
            *slot = view_of(view);
        }
    }

    /// Starts serving on `port`, or moves to it when already running there or
    /// elsewhere. A port that can't be bound leaves the bridge stopped.
    pub fn start(&self, port: u16) -> Result<BridgeStatus, String> {
        let mut server = lock(&self.server);

        if server.as_ref().is_some_and(|running| running.port == port) {
            drop(server);
            return Ok(self.status());
        }

        // Another port: the old server ends first, so the flag can't race the new one.
        if let Some(old) = server.take() {
            self.stop_server(old);
        }

        *lock(&self.port) = port;

        let address = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
        let listener = TcpListener::bind(address)
            .map_err(|error| format!("cannot listen on {address}: {error}"))?;

        // Port 0 asks the system for a free one, so the real port is read back.
        let port = listener
            .local_addr()
            .map_err(|error| format!("cannot set up {address}: {error}"))?
            .port();
        *lock(&self.port) = port;

        // `localhost` resolves to ::1 first on Windows, and a reader that finds no
        // listener there waits before it tries 127.0.0.1. IPv6 is optional, so a
        // failure here only costs that wait.
        let mut listeners = vec![listener];
        match TcpListener::bind((Ipv6Addr::LOCALHOST, port)) {
            Ok(listener) => listeners.push(listener),
            Err(error) => tracing::info!("MJPEG bridge has no IPv6 loopback: {error}"),
        }

        // Non-blocking, so the loop can notice the stop flag between connections.
        for listener in &listeners {
            listener
                .set_nonblocking(true)
                .map_err(|error| format!("cannot set up {address}: {error}"))?;
        }

        self.shared.running.store(true, Ordering::Release);

        let shared = Arc::clone(&self.shared);
        let accept = thread::Builder::new()
            .name("mjpeg-accept".to_owned())
            .spawn(move || accept_loop(&listeners, &shared))
            .map_err(|error| {
                self.shared.running.store(false, Ordering::Release);
                format!("cannot start the MJPEG server: {error}")
            })?;

        tracing::info!("MJPEG bridge listening on port {port}");
        *server = Some(Server { port, accept });
        drop(server);

        Ok(self.status())
    }

    /// Stops serving. Open streams end within [`FRAME_WAIT`].
    pub fn stop(&self) -> BridgeStatus {
        if let Some(server) = lock(&self.server).take() {
            self.stop_server(server);
        }

        self.status()
    }

    /// Clears the flag every thread watches, and waits for the accept loop.
    fn stop_server(&self, server: Server) {
        self.shared.running.store(false, Ordering::Release);
        self.shared.changed.notify_all();

        if server.accept.join().is_err() {
            tracing::warn!("the MJPEG accept thread panicked");
        }

        tracing::info!("MJPEG bridge stopped");
    }

    /// Whether the bridge serves, where, and to how many readers.
    pub fn status(&self) -> BridgeStatus {
        let running = lock(&self.server).as_ref().map(|server| server.port);
        let port = running.unwrap_or(*lock(&self.port));

        let (input_fps, sent_fps) = self.rates();

        BridgeStatus {
            running: running.is_some(),
            port,
            urls: PATHS
                .iter()
                .map(|path| format!("http://127.0.0.1:{port}/{path}"))
                .collect(),
            clients: self.shared.clients.load(Ordering::Relaxed),
            input_fps,
            sent_fps,
        }
    }

    /// The rates of the last finished window, starting a new one when it is long enough.
    fn rates(&self) -> ([f32; 3], [f32; 3]) {
        let mut rates = lock(&self.rates);
        let now = Instant::now();
        let elapsed = now.duration_since(rates.at);

        if elapsed >= RATE_WINDOW {
            let seconds = elapsed.as_secs_f32();

            for index in 0..3 {
                let arrived = self.shared.arrived[index].load(Ordering::Relaxed);
                let sent = self.shared.sent[index].load(Ordering::Relaxed);

                rates.input_fps[index] = (arrived - rates.arrived[index]) as f32 / seconds;
                rates.sent_fps[index] = (sent - rates.sent[index]) as f32 / seconds;
                rates.arrived[index] = arrived;
                rates.sent[index] = sent;
            }
            rates.at = now;
        }

        (rates.input_fps, rates.sent_fps)
    }
}

impl Shared {
    /// Keeps a frame that just arrived, while the server runs.
    fn publish(&self, stream: u8, pixels: &Pixels) {
        if !self.running.load(Ordering::Acquire) {
            return;
        }

        let Some(role) = CameraRole::from_stream(stream) else {
            return;
        };

        let mut latest = lock(&self.latest);
        latest.pixels[role.index()].copy_from_slice(pixels);
        latest.seq[role.index()] += 1;
        drop(latest);

        self.arrived[role.index()].fetch_add(1, Ordering::Relaxed);

        self.changed.notify_all();
    }

    /// Waits up to [`FRAME_WAIT`] for a frame of `role` newer than `seen`, and copies
    /// it into `out`. Returns its number, or `None` when there was none.
    fn next_frame(&self, role: CameraRole, seen: u64, out: &mut Pixels) -> Option<u64> {
        let index = role.index();

        let guard = lock(&self.latest);
        let (guard, _) = self
            .changed
            .wait_timeout_while(guard, FRAME_WAIT, |latest| {
                latest.seq[index] <= seen && self.running.load(Ordering::Acquire)
            })
            .unwrap_or_else(std::sync::PoisonError::into_inner);

        if guard.seq[index] <= seen {
            return None;
        }

        out.copy_from_slice(&guard.pixels[index][..]);

        Some(guard.seq[index])
    }
}

/// Accepts connections on every listener until the bridge stops, one thread per reader.
fn accept_loop(listeners: &[TcpListener], shared: &Arc<Shared>) {
    while shared.running.load(Ordering::Acquire) {
        let mut idle = true;

        for listener in listeners {
            idle &= !accept_one(listener, shared);
        }

        if idle {
            thread::sleep(ACCEPT_POLL);
        }
    }
}

/// Takes one waiting connection off `listener`, if there is one. Returns whether
/// there was.
fn accept_one(listener: &TcpListener, shared: &Arc<Shared>) -> bool {
    match listener.accept() {
        Ok((stream, peer)) => {
            let shared = Arc::clone(shared);
            let spawned = thread::Builder::new()
                .name("mjpeg-client".to_owned())
                .spawn(move || {
                    if let Err(error) = serve(stream, &shared) {
                        tracing::debug!("MJPEG reader {peer} left: {error}");
                    }
                });

            if let Err(error) = spawned {
                tracing::warn!("cannot start an MJPEG client thread: {error}");
            }

            true
        }

        Err(error) if error.kind() == io::ErrorKind::WouldBlock => false,

        Err(error) => {
            tracing::warn!("MJPEG accept failed: {error}");
            false
        }
    }
}

/// Answers one HTTP request: a camera path gets an endless MJPEG stream, `/` a
/// short list of the paths, and anything else a 404.
fn serve(mut stream: TcpStream, shared: &Shared) -> io::Result<()> {
    // The listener is non-blocking, and on Windows an accepted socket inherits that.
    stream.set_nonblocking(false)?;
    stream.set_read_timeout(Some(READ_TIMEOUT))?;
    stream.set_write_timeout(Some(WRITE_TIMEOUT))?;
    stream.set_nodelay(true)?;

    let path = read_request_path(&stream)?;

    let Some(role) = role_of_path(&path) else {
        return if path == "/" {
            let body = PATHS
                .iter()
                .map(|path| format!("/{path}\n"))
                .collect::<String>();
            respond(&mut stream, "200 OK", &body)
        } else {
            respond(&mut stream, "404 Not Found", "Not found\n")
        };
    };

    let _count = ClientCount::new(&shared.clients);
    stream_role(stream, shared, role)
}

/// Sends multipart JPEGs of one camera until the reader leaves or the bridge stops.
fn stream_role(mut stream: TcpStream, shared: &Shared, role: CameraRole) -> io::Result<()> {
    // The headers OpenIris sends, plus the ones a plain HTTP/1.1 reply needs without chunking.
    write!(
        stream,
        "HTTP/1.1 200 OK\r\n\
         Content-Type: multipart/x-mixed-replace;boundary={BOUNDARY}\r\n\
         Access-Control-Allow-Origin: *\r\n\
         X-Framerate: 60\r\n\
         Cache-Control: no-cache, no-store\r\n\
         Connection: close\r\n\r\n"
    )?;

    let mut raw = Box::new([0u8; FRAME_PIXELS]);
    let mut viewed = Box::new([0u8; FRAME_PIXELS]);
    let mut jpeg = Vec::with_capacity(32 * 1024);
    let mut part = Vec::with_capacity(32 * 1024);
    let mut seen = 0;

    while shared.running.load(Ordering::Acquire) {
        // Without frames nothing is written, so a reader that left would go unnoticed
        // and keep its socket and thread until the bridge stops.
        let Some(seq) = shared.next_frame(role, seen, &mut raw) else {
            if peer_closed(&stream) {
                return Ok(());
            }

            continue;
        };
        seen = seq;

        // The view is read per frame, so a crop change shows at once.
        let view = lock(&shared.views)[role.index()];
        apply_view(&raw, view, &mut viewed);

        jpeg.clear();
        encode(&viewed[..], &mut jpeg)?;

        // OpenIris's part layout: the boundary line, the part header, then the JPEG.
        // Built in one buffer, so each frame is one write.
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default();
        part.clear();
        write!(
            part,
            "\r\n--{BOUNDARY}\r\n\
             Content-Type: image/jpeg\r\n\
             Content-Length: {}\r\n\
             X-Timestamp: {}.{:06}\r\n\r\n",
            jpeg.len(),
            now.as_secs(),
            now.subsec_micros()
        )?;
        part.extend_from_slice(&jpeg);

        stream.write_all(&part)?;
        stream.flush()?;

        shared.sent[role.index()].fetch_add(1, Ordering::Relaxed);
    }

    Ok(())
}

/// Encodes one gray frame.
fn encode(pixels: &[u8], out: &mut Vec<u8>) -> io::Result<()> {
    let side = FRAME_SIDE as u16;

    Encoder::new(out, QUALITY)
        .encode(pixels, side, side, ColorType::Luma)
        .map_err(io::Error::other)
}

/// Reads the request line and skips the headers. Returns the path without its query.
fn read_request_path(stream: &TcpStream) -> io::Result<String> {
    let mut reader = BufReader::new(stream);

    let mut line = String::new();
    reader.read_line(&mut line)?;

    // The headers say nothing the bridge needs, but must be read before replying.
    let mut header = String::new();
    loop {
        header.clear();
        if reader.read_line(&mut header)? == 0 || header.trim_end().is_empty() {
            break;
        }
    }

    let target = line.split_whitespace().nth(1).unwrap_or("/");
    let path = target.split(['?', '#']).next().unwrap_or("/");

    Ok(path.to_owned())
}

/// The camera a path names. A trailing slash or a file extension such as `.mjpg`
/// is accepted, because some readers want one.
fn role_of_path(path: &str) -> Option<CameraRole> {
    let name = path.trim_matches('/');
    let name = name.split_once('.').map_or(name, |(stem, _)| stem);

    PATHS
        .iter()
        .position(|candidate| candidate.eq_ignore_ascii_case(name))
        .map(|index| CameraRole::ALL[index])
}

/// A short plain-text reply that closes the connection.
fn respond(stream: &mut TcpStream, status: &str, body: &str) -> io::Result<()> {
    write!(
        stream,
        "HTTP/1.1 {status}\r\nContent-Type: text/plain\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )?;

    stream.flush()
}

/// Counts a reader for as long as it lives.
struct ClientCount<'a>(&'a AtomicUsize);

impl<'a> ClientCount<'a> {
    fn new(count: &'a AtomicUsize) -> Self {
        count.fetch_add(1, Ordering::Relaxed);

        Self(count)
    }
}

impl Drop for ClientCount<'_> {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::Relaxed);
    }
}

/// Whether the reader has closed its side. Readers send nothing after the request,
/// so a peek that finds the end of the stream means it left; no data yet means it
/// is still there.
fn peer_closed(stream: &TcpStream) -> bool {
    if stream.set_nonblocking(true).is_err() {
        return false;
    }

    let mut byte = [0u8; 1];
    let closed = match stream.peek(&mut byte) {
        Ok(0) => true,
        Ok(_) => false,
        Err(error) => error.kind() != io::ErrorKind::WouldBlock,
    };

    // Writes need the blocking mode back, with its timeout.
    if stream.set_nonblocking(false).is_err() {
        return true;
    }

    closed
}
