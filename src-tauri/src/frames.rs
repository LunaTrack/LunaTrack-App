//! Decoded camera frames on their way to the frontend.
//!
//! Frames never go through JSON. Each one is a single binary message on a
//! `tauri::ipc::Channel` (an `ArrayBuffer` in JavaScript) with this layout:
//!
//! | Offset | Size  | Field                                                       |
//! | ------ | ----- | ----------------------------------------------------------- |
//! | 0      | 1     | `stream`: camera number, 0 to 2                             |
//! | 1      | 1     | reserved, always 0                                          |
//! | 2      | 2     | `epoch`: capture epoch, `u16` little-endian                 |
//! | 4      | 8     | `frame_index`: position in the stream, `u64` little-endian  |
//! | 12     | 50176 | pixels: 224 x 224 grayscale, row-major                      |
//!
//! The header is [`FRAME_HEADER_BYTES`] long, so a message is
//! [`FRAME_MESSAGE_BYTES`] bytes. The header size is a multiple of four, which
//! lets the frontend view the pixels with `new Uint8Array(buffer, 12)`.
//!
//! A dedicated thread drains the client's frame queue so decoding is never
//! held up. Frames are dropped when no frontend is subscribed or a send fails.
//! Tracking does not come through here: it taps the client's decode threads
//! directly, so it sees every frame at full rate.
//!
//! While a recording is replayed, its frames take the live ones' place here too, so
//! the pictures show what the models read. They go out at most 30 a second per camera,
//! with epoch 0.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Receiver;
use std::sync::{Arc, Mutex, OnceLock};
use std::thread;
use std::time::{Duration, Instant};

use client::FrameUpdate;
use codec::FRAME_PIXELS;
use tauri::ipc::{Channel, InvokeResponseBody};
use tracking::frames::Pixels;
use tracking::player::ReplaySink;

use crate::state::lock;

/// Bytes before the pixels in a frame message.
pub const FRAME_HEADER_BYTES: usize = 12;

/// Total size of one frame message.
pub const FRAME_MESSAGE_BYTES: usize = FRAME_HEADER_BYTES + FRAME_PIXELS;

/// The shortest gap between two replayed frames of one camera on their way to the page.
const REPLAY_PREVIEW_GAP: Duration = Duration::from_millis(33);

/// Where frames go: the channel of the latest subscriber, if any.
type Sink = Arc<Mutex<Option<Channel<InvokeResponseBody>>>>;

/// Set while a replay runs, which holds the live frames back. Given once the
/// tracking service exists.
type Hold = Arc<OnceLock<Arc<AtomicBool>>>;

/// Serializes a frame into the message layout described in the module docs.
pub fn pack_frame(frame: &FrameUpdate) -> Vec<u8> {
    pack(
        frame.stream,
        frame.epoch,
        frame.frame_index,
        frame.pixels.as_slice(),
    )
}

fn pack(stream: u8, epoch: u16, frame_index: u64, pixels: &[u8]) -> Vec<u8> {
    let mut message = Vec::with_capacity(FRAME_MESSAGE_BYTES);

    message.push(stream);
    message.push(0);
    message.extend_from_slice(&epoch.to_le_bytes());
    message.extend_from_slice(&frame_index.to_le_bytes());
    message.extend_from_slice(pixels);

    message
}

/// Sends a message to the current subscriber, and forgets one whose webview went away.
fn send(sink: &Sink, message: impl FnOnce() -> Vec<u8>) {
    let mut guard = lock(sink);

    // Nobody is watching: skip the copy.
    let Some(channel) = guard.as_ref() else {
        return;
    };

    // A failed send means the webview went away (reload, closed window).
    // Forget the channel; the frontend subscribes again when it is back.
    if channel.send(InvokeResponseBody::Raw(message())).is_err() {
        *guard = None;
    }
}

/// Fans decoded frames out to the frontend's current channel.
pub struct FrameHub {
    sink: Sink,
    hold: Hold,
}

impl FrameHub {
    /// Starts the thread that pulls from `receiver` and forwards each frame.
    ///
    /// The thread runs from the start, not from the first subscription, so
    /// the client's queue is always drained and re-subscribing only swaps the
    /// destination. It ends when the client is dropped.
    pub fn start(receiver: Receiver<FrameUpdate>) -> Self {
        let sink: Sink = Arc::new(Mutex::new(None));
        let hold: Hold = Arc::default();
        let thread_sink = Arc::clone(&sink);
        let thread_hold = Arc::clone(&hold);

        let spawned = thread::Builder::new()
            .name("frame-forwarder".to_owned())
            .spawn(move || forward(&receiver, &thread_sink, &thread_hold));
        if let Err(error) = spawned {
            tracing::error!("cannot start the frame forwarder: {error}");
        }

        Self { sink, hold }
    }

    /// A hub without a source, for an app whose client failed to start.
    pub fn idle() -> Self {
        Self {
            sink: Arc::new(Mutex::new(None)),
            hold: Arc::default(),
        }
    }

    /// Holds the live frames back while `replaying` is set. Later calls change nothing.
    pub fn hold_live_while(&self, replaying: Arc<AtomicBool>) {
        let _ = self.hold.set(replaying);
    }

    /// Where a replay sends its frames, so the page shows them in place of the live ones.
    pub fn replay_preview(&self) -> ReplaySink {
        let sink = Arc::clone(&self.sink);
        let mut last: [Option<Instant>; 3] = [None; 3];
        let mut frame_index = 0_u64;

        Box::new(move |stream: u8, pixels: &Pixels| {
            let Some(last) = last.get_mut(usize::from(stream)) else {
                return;
            };

            let now = Instant::now();
            if last.is_some_and(|sent| now - sent < REPLAY_PREVIEW_GAP) {
                return;
            }
            *last = Some(now);

            frame_index += 1;
            send(&sink, || pack(stream, 0, frame_index, pixels));
        })
    }

    /// Makes `channel` the destination of all frames, replacing any earlier one.
    pub fn subscribe(&self, channel: Channel<InvokeResponseBody>) {
        *lock(&self.sink) = Some(channel);
    }

    /// Drops the current destination; frames are skipped until the next
    /// `subscribe`. The forwarder keeps draining the client's queue.
    pub fn unsubscribe(&self) {
        *lock(&self.sink) = None;
    }
}

/// Thread body: pack each frame and send it to the current subscriber, unless a
/// replay holds the live frames back.
fn forward(receiver: &Receiver<FrameUpdate>, sink: &Sink, hold: &Hold) {
    while let Ok(frame) = receiver.recv() {
        if hold
            .get()
            .is_some_and(|replaying| replaying.load(Ordering::Acquire))
        {
            continue;
        }

        send(sink, || pack_frame(&frame));
    }
}
