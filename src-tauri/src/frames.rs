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

use std::sync::mpsc::Receiver;
use std::sync::{Arc, Mutex, OnceLock};
use std::thread;

use client::FrameUpdate;
use codec::FRAME_PIXELS;
use tauri::ipc::{Channel, InvokeResponseBody};

use crate::state::lock;

/// Bytes before the pixels in a frame message.
pub const FRAME_HEADER_BYTES: usize = 12;

/// Total size of one frame message.
pub const FRAME_MESSAGE_BYTES: usize = FRAME_HEADER_BYTES + FRAME_PIXELS;

/// Where frames go: the channel of the latest subscriber, if any.
type Sink = Arc<Mutex<Option<Channel<InvokeResponseBody>>>>;

/// Sees every decoded frame, whether or not a frontend is subscribed.
pub type FrameTap = Arc<dyn Fn(&FrameUpdate) + Send + Sync>;

/// Serializes a frame into the message layout described in the module docs.
pub fn pack_frame(frame: &FrameUpdate) -> Vec<u8> {
    let mut message = Vec::with_capacity(FRAME_MESSAGE_BYTES);

    message.push(frame.stream);
    message.push(0);
    message.extend_from_slice(&frame.epoch.to_le_bytes());
    message.extend_from_slice(&frame.frame_index.to_le_bytes());
    message.extend_from_slice(frame.pixels.as_slice());

    message
}

/// Fans decoded frames out to the frontend's current channel.
pub struct FrameHub {
    sink: Sink,

    /// Set late, because what it feeds is built after the hub.
    tap: Arc<OnceLock<FrameTap>>,
}

impl FrameHub {
    /// Starts the thread that pulls from `receiver` and forwards each frame.
    ///
    /// The thread runs from the start, not from the first subscription, so
    /// the client's queue is always drained and re-subscribing only swaps the
    /// destination. It ends when the client is dropped.
    pub fn start(receiver: Receiver<FrameUpdate>) -> Self {
        let sink: Sink = Arc::new(Mutex::new(None));
        let tap = Arc::new(OnceLock::new());
        let (thread_sink, thread_tap) = (Arc::clone(&sink), Arc::clone(&tap));

        let spawned = thread::Builder::new()
            .name("frame-forwarder".to_owned())
            .spawn(move || forward(&receiver, &thread_sink, &thread_tap));
        if let Err(error) = spawned {
            tracing::error!("cannot start the frame forwarder: {error}");
        }

        Self { sink, tap }
    }

    /// A hub without a source, for an app whose client failed to start.
    pub fn idle() -> Self {
        Self {
            sink: Arc::new(Mutex::new(None)),
            tap: Arc::new(OnceLock::new()),
        }
    }

    /// Sets the tap. Only the first call counts.
    pub fn set_tap(&self, tap: FrameTap) {
        let _ = self.tap.set(tap);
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

/// Thread body: show each frame to the tap, then pack it and send it to the
/// current subscriber.
fn forward(receiver: &Receiver<FrameUpdate>, sink: &Sink, tap: &OnceLock<FrameTap>) {
    while let Ok(frame) = receiver.recv() {
        // Before the sink's lock, so a slow webview can't delay tracking.
        if let Some(tap) = tap.get() {
            tap(&frame);
        }

        let mut guard = lock(sink);

        // Nobody is watching: skip the copy.
        let Some(channel) = guard.as_ref() else {
            continue;
        };

        // A failed send means the webview went away (reload, closed window).
        // Forget the channel; the frontend subscribes again when it is back.
        if channel
            .send(InvokeResponseBody::Raw(pack_frame(&frame)))
            .is_err()
        {
            *guard = None;
        }
    }
}
