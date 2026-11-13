//! LunaTrack image codec: the MED/Rice stream shared by the three cameras.
//!
//! The format is defined by the FPGA pipeline (`SHARED_IMAGE_CODEC.md` and the
//! C++ reference model in the hdl repository). Each camera produces one
//! continuous bit stream. Bits are appended MSB first, every 16 bits form a
//! halfword, and halfwords are serialized little-endian. A frame is a series of
//! Rice codewords followed by an in-band delimiter (`0x0000`, `0x0001`) that
//! sits at an arbitrary bit offset. Frames are never padded. A frame the FPGA
//! flagged bad ends with the long delimiter (`0x0000`, `0x0000`, `0x0001`).
//!
//! - [`StreamDecoder`] turns chunks of that stream into [`Frame`]s and recovers
//!   from loss by hunting for the next delimiter.
//! - [`StreamEncoder`] is the reference encoder used by the simulator and tests.
//! - [`StreamLossMonitor`] turns the decode outcomes of one stream into restart
//!   requests.
//! - [`ReceiveFront`] parses datagrams and reorders them, and
//!   [`StreamPipeline`] decodes and monitors one camera. The front's
//!   [`SequencerEvent`](protocol::SequencerEvent)s are routed by stream, so each
//!   camera can run on its own worker thread.
//! - [`ReceivePipeline`] composes one front and three stream pipelines on the
//!   calling thread behind one datagram-in, frames-out interface.
//!
//! The crate is pure: no I/O, no threads, no clocks. Time is injected by the
//! caller.

mod decoder;
mod encoder;
mod model;
mod monitor;
mod pipeline;

pub use decoder::{DecodeEvent, DiscardReason, Frame, StreamDecoder};
pub use encoder::{StreamEncoder, reconstruct};
pub use model::{
    CHUNK_BYTES, DELIMITER_FIRST_WORD, DELIMITER_SECOND_WORD, ESCAPE_BITS, FRAME_PIXELS,
    FRAME_SIZE, K, NEAR, Q_THRESH, SQ_SIZE, SYNC_ZERO_RUN,
};
pub use monitor::{LossPolicy, RestartReason, StreamLossMonitor};
pub use pipeline::{
    PipelineConfig, PipelineEvent, ReceiveFront, ReceivePipeline, StreamPipeline, StreamStats,
    event_stream,
};
