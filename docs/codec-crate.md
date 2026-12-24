# `codec` crate: code review notes

A reviewer's guide to [`crates/codec`](../crates/codec), checked against the
source and the tests. The stream format comes from the HDL repository, and the
receive design follows milestone M3 in [`plan.md`](../plan.md). The sequencer
that feeds the decoders is documented in
[section 7 of the protocol notes](protocol-crate.md#7-sequencer).

## 1. Purpose and scope

The crate turns each camera's bit stream into 224 x 224 grayscale frames and
decides when the capture must restart.

- **Decoder.** [`StreamDecoder`](../crates/codec/src/decoder.rs) decodes one
  camera's stream chunk by chunk. After a loss or a malformed frame it hunts for
  the next delimiter and reports the discard once the hunt ends.
- **Loss monitor.** [`StreamLossMonitor`](../crates/codec/src/monitor.rs), one
  per stream, counts decoded and discarded frames and received and lost chunks
  over a sliding window of time buckets, and reports sustained loss.
- **Receive pipeline.** [`ReceivePipeline`](../crates/codec/src/pipeline.rs)
  chains the protocol sequencer, one decoder and monitor per camera on the
  calling thread. For threaded use the same work is split into
  [`ReceiveFront`](../crates/codec/src/pipeline.rs) and three
  [`StreamPipeline`](../crates/codec/src/pipeline.rs)s (section 7).
- **Reference encoder.** [`StreamEncoder`](../crates/codec/src/encoder.rs) is
  for the simulator and the tests.

The crate is pure. It has no I/O, starts no threads and reads no clock. Every
time value is a `now_ms: u64` from the caller, on any monotonic origin. Its only
dependency is the `protocol` crate.

**Loss policy.** A single missing, duplicated or reordered record drops at most
the frame it touches. The decoder resynchronises at the next delimiter, and the
stream stays usable. A restart is requested only on sustained loss: a
discarded-frame ratio above its threshold, a lost-chunk ratio above its
threshold, or a stream that decodes nothing for the stall interval. Restart
requests come only from `StreamLossMonitor::check`, which the pipeline calls
from `poll`.

## 2. Module map

| File | Responsibility | Main public items |
| --- | --- | --- |
| [`lib.rs`](../crates/codec/src/lib.rs) | Module declarations and re-exports | Everything below |
| [`model.rs`](../crates/codec/src/model.rs) | Format constants, predictor, quantizer, zigzag | Constants only (`pub`); functions are `pub(crate)` |
| [`encoder.rs`](../crates/codec/src/encoder.rs) | Reference encoder | `StreamEncoder`, `reconstruct` |
| [`decoder.rs`](../crates/codec/src/decoder.rs) | Bit-serial decoder, recovery and discard accounting | `StreamDecoder`, `Frame`, `DecodeEvent`, `DiscardReason` |
| [`monitor.rs`](../crates/codec/src/monitor.rs) | Time-bucket window and restart policy, one stream | `StreamLossMonitor`, `LossPolicy`, `RestartReason` |
| [`pipeline.rs`](../crates/codec/src/pipeline.rs) | Datagram to frame glue, single-thread and split | `ReceivePipeline`, `ReceiveFront`, `StreamPipeline`, `event_stream`, `PipelineConfig`, `PipelineEvent`, `StreamStats` |

## 3. Stream format

### Constants

| Constant | Value | Meaning |
| --- | --- | --- |
| `FRAME_SIZE` | 224 | Width and height. The camera must output this size. |
| `FRAME_PIXELS` | 50 176 | `FRAME_SIZE` squared |
| `NEAR` | 3 | Maximum absolute reconstruction error |
| `SQ_SIZE` | 7 | Signed width of the quantized residual; used only to derive `Q_THRESH` |
| `K` | 0 | Rice parameter: low bits after the unary part. With 0 a codeword has no remainder bits. |
| `Q_THRESH` | 9 | `16 - SQ_SIZE`. Zigzag values below this are Rice coded. |
| `ESCAPE_MIN` | 9 | `Q_THRESH << K`, the smallest escape-coded zigzag value (crate-private) |
| `MAX_ZIGZAG` | 76 | Largest zigzag value a valid encoder produces, from `\|q\| = 38` (crate-private) |
| `ESCAPE_BITS` | 16 | Width of the escape word and of each delimiter word |
| `DELIMITER_FIRST_WORD` | `0x0000` | First delimiter word |
| `DELIMITER_SECOND_WORD` | `0x0001` | Second delimiter word |
| `SYNC_ZERO_RUN` | 31 | Zero-run length that marks a delimiter when hunting |
| `CHUNK_BYTES` | 1400 | Payload of one data record, and the chunk size |

The HDL repository is the source of truth: `docs/SHARED_IMAGE_CODEC.md` and
`logic/sim/verilator/codec_reference.hpp` in the HDL repository. The constants and
the encoder are ported from them.

### Per-pixel coding

- **Predictor (MED / LOCO-I)**, [`predict`](../crates/codec/src/model.rs). With
  `a` left, `b` above and `c` upper-left: if `c >= max(a, b)` predict `min(a, b)`;
  if `c <= min(a, b)` predict `max(a, b)`; otherwise `a + b - c`. The first pixel
  predicts 128, the first row uses its left neighbour and the first column its
  upper one.
- **Quantizer**, [`quantize`](../crates/codec/src/model.rs). With `r = x - p`
  and `m = |r|`, the magnitude `|q|` is given by these bins:

  | `\|q\|` | Residual magnitude `m` | Reconstruction offset |
  | --- | --- | --- |
  | 0 | 0 to 1 | 0 |
  | 1 | 2 to 4 | 3 |
  | 2 | 5 to 9 | 7 |
  | 3 or more | `7 * \|q\| - 11` to `7 * \|q\| - 5` | `7 * \|q\| - 8` |

  The sign of `q` is the sign of `r`, and `q` is 0 for `m <= 1`. Above 9 the
  magnitude is `(m + 11) / 7` in integer division, so `|q| <= 38`. The
  reconstruction is `clamp(p + sign(q) * offset(|q|), 0, 255)`. Each offset sits
  at the middle of its bin, so the error is at most 1 for `|q| <= 1`, at most 2
  for `|q| = 2` and at most `NEAR` (3) otherwise. Prediction uses reconstructed
  neighbours, so the error does not accumulate.
- **Zigzag**: `0, -1, 1, -2, ...` maps to `0, 1, 2, 3, ...`.
- **Rice code** for zigzag `z` when `z < 9`: `z` zeros and a one, which is
  `z + 1` bits. With `K = 0` there are no remainder bits.
- **Escape code** when `z >= 9`: the 16-bit word `z`. Since `|r| <= 255`,
  `|q| <= 38` and `z <= 76`, the word has at least nine leading zeros (zigzag 9
  has twelve). A Rice code has at most eight zeros before its one, so the escape
  is unambiguous.
- **Delimiter** after every frame: `0x0000` then `0x0001`, 32 bits. Frames are
  never padded. A frame the FPGA flagged bad (a sensor line with more or fewer
  than 224 PCLK edges) ends with the long delimiter `0x0000 0x0000 0x0001`,
  48 bits, instead; the decoder drops it.

Zigzag values 0 to 8 are never escape coded, and the decoder treats an escape
value below 9 or above 76 as malformed.

### Bit order and alignment

Bits are appended most significant first. Every 16 bits form a halfword, and
halfwords are serialized little-endian, so each halfword appears as `[lo, hi]`.
The encoder's `put` and the decoder's `push_chunk` implement this pair; the
decoder reads each halfword from bit 15 down to bit 0.

The delimiter is not byte aligned because frames are not padded. A frame's
codewords end at any bit offset, so the delimiter starts at any bit offset too.
Chunk boundaries are halfword aligned and independent of frame boundaries.

### Why 31 zeros mark a delimiter

The delimiter is 16 zeros, then 15 zeros and a one: 31 zeros and a one. The
decoder assumes that no run of 31 or more zeros followed by a one occurs in
frame data. The `SYNC_ZERO_RUN` doc comment says the longest natural run is 18
bits: up to 6 zeros at the end of an escape's value bits, then the 12 leading
zeros of escape 9. The bound follows from the codeword structure, and section 9
checks it on the test corpus.

## 4. Encoder

| Item | Role |
| --- | --- |
| `StreamEncoder::new()` | Empty stream. `Default` is derived too. |
| `encode_frame(&[u8; FRAME_PIXELS])` | Appends the codewords of one frame and its delimiter |
| `take_chunks() -> Vec<[u8; CHUNK_BYTES]>` | Removes every complete chunk |
| `pending_bytes() -> &[u8]` | Complete halfwords not yet taken as chunks |
| `bits_written() -> u64` | Total bits appended, taken or not, finished or not |
| `reconstruct(&[u8; FRAME_PIXELS])` | Free function: the decoder's output for a lossless transport |

`reconstruct` runs the same quantizer without producing bits. Tests use it as
the expected output. Bits of an unfinished halfword are not in `pending_bytes`,
so the last up to 15 bits stay in the encoder until more bits arrive. The test
helper `encode_stream` appends a filler frame to flush the last real delimiter.

## 5. Decoder

### States

`State` is private. Each pixel starts in `Unary`.

| State | Fields | Meaning |
| --- | --- | --- |
| `Unary` | `zeros` | Counting leading zeros of a codeword |
| `Remainder` | `quotient`, `bits`, `value` | Reading the `K` low bits after the one. Not entered with `K = 0`. |
| `Escape` | `bits`, `value` | Reading the 7 value bits after nine zeros |
| `DelimiterTail` | `bits`, `value` | Reading the 16-bit second delimiter word |
| `BadFrameTail` | `bits`, `value` | Reading the third word of the long delimiter |
| `Hunt` | none | Skipping bits until a delimiter ends |

```mermaid
stateDiagram-v2
    [*] --> Unary
    Unary --> Unary: one after z zeros (z < 9), pixel decoded
    Unary --> Escape: 9th zero
    Escape --> DelimiterTail: 7 bits are 0
    Escape --> Unary: 7 bits in 9..76, pixel decoded
    Escape --> Hunt: 7 bits in 1..8 or 77..127 (BadEscape)
    Escape --> Hunt: pixel past 224 x 224 (TooManyPixels)
    DelimiterTail --> Unary: 0x0001, full frame (Frame)
    DelimiterTail --> Unary: 0x0001, short frame (EarlyDelimiter)
    DelimiterTail --> BadFrameTail: 0x0000
    DelimiterTail --> Hunt: other second word (BadDelimiter)
    BadFrameTail --> Unary: 0x0001 (SensorLine)
    BadFrameTail --> Hunt: other third word (BadDelimiter)
    Hunt --> Unary: one after 31 or more zeros (pending discard reported)
```

### Decode loop

`push_chunk` takes halfwords and feeds `push_bit` from bit 15 down to bit 0.
`push_bit` updates `zero_run` first, which counts consecutive zeros across
chunks. In `Hunt` the only actions are the span count and the sync check.
Otherwise the bit advances the grammar and counts toward `frame_bits`.

`finish_pixel` predicts from the frame buffer built so far, reconstructs the
pixel and advances `pos`. `finish_frame` runs at a completed delimiter. A full
frame emits `Frame` with a copy of the buffer. A short frame emits
`Discarded(EarlyDelimiter)`. Both call `start_frame`, so the decoder stays synced.

### Discard reasons

| Reason | Fires when | Reported | After |
| --- | --- | --- | --- |
| `Loss` | `mark_loss` is called, at any point, including a frame start | At the next delimiter (the end of the hunt) | Hunt |
| `TooManyPixels` | A codeword completes with 50 176 pixels already decoded (the 50 177th) | At the next delimiter | Hunt |
| `EarlyDelimiter` | A delimiter completes with `pos` below 50 176 | Immediately | Stays synced |
| `BadDelimiter` | The 16 bits after `0x0000` are neither `0x0001` nor `0x0000`, or the 16 bits after `0x0000 0x0000` are not `0x0001` | At the next delimiter | Hunt |
| `SensorLine` | A long delimiter `0x0000 0x0000 0x0001` completes, with any `pos` | Immediately | Stays synced |
| `BadEscape` | The 7-bit escape value is in `1..=8` or `77..=127` | At the next delimiter | Hunt |

`EarlyDelimiter` and `SensorLine` are the only discards that keep sync, because
the delimiter is a valid frame start. Tests `early_delimiter_keeps_sync` and
`long_delimiter_drops_the_frame_and_keeps_sync` check this. The others
hunt past the rest of the frame to its own delimiter. For `TooManyPixels` that
delimiter comes after the extra codewords.

### Discard accounting

A discard does not produce an event when it starts. Instead the decoder keeps a
*pending* discard, which exists exactly while it hunts. It records the reason of
the first discard and the **span** of stream bits destroyed: the bits of the
frame consumed so far, the bits of any gap (`lost_bits`), and every bit skipped
while hunting. A further `mark_loss` during the hunt adds to the span and adds
no event. When the hunt ends at a delimiter (`resync`), the decoder reports one
`Discarded { reason, frames }` and then syncs. The tests
`malformed_discard_is_deferred_to_resync` and
`loss_at_frame_start_is_reported_at_resync` cover this.

The number of frames is estimated as `frames = max(1, min(by_length, by_gap))`:

- `by_length = round(span / longest)`, where `longest` is the longest of the
  last 8 decoded frames, delimiter included. The decoder keeps their bit lengths
  in a ring of 8.
- `by_gap = 1 + lost_bits / MIN_FRAME_BITS`. `MIN_FRAME_BITS` is 50 176 x (K + 1)
  + 2 x 16 = 50 208 bits: the fewest bits a frame can take, one 1-bit codeword
  per pixel for `K = 0` plus the 32-bit delimiter. A gap of `lost_bits` cannot
  hold more than `lost_bits / MIN_FRAME_BITS` whole frames, so it cannot touch
  more than one frame beyond that.

Before any frame has decoded there is no length to compare with, so the
estimate is 1. The other rules follow from the same formula:

- A malformed discard has no gap, so `by_gap` is 1 and it always reports 1 frame.
- `EarlyDelimiter` always reports 1 frame, immediately.
- A single lost chunk (11 200 bits) cannot exceed `1 + 0 = 1` frame, so an
  isolated loss is always one frame, however large the chunk is compared with
  the frame.

**Rationale.** The span is divided by the longest recent frame, so the estimate
errs low. This is deliberate. An isolated loss must never trigger a restart by
itself, and the frame count feeds the frame-ratio rule. Undercounting heavy loss
is acceptable, because the chunk-loss ratio (section 6) counts lost chunks
directly. The `by_gap` cap stops a short recent frame, such as the first noisy
frame after smooth ones, from inflating one lost chunk into several frames.

### Resync rule

While hunting, a `1` after at least `SYNC_ZERO_RUN` (31) zeros starts a frame
(`zeros_before >= 31` in `push_bit`). The counter is outside the grammar, so a
failure that enters hunting carries the zeros it already consumed, unless the
discard clears them. Two rules reset the run:

- `mark_loss` resets `zero_run` to 0, so a gap inside a delimiter's zero run
  makes that delimiter invisible.
- A discard that starts a hunt also resets `zero_run` to 0, including the bit
  that caused it. The zeros of a malformed frame do not count toward a sync
  (see section 8).

Uniqueness is checked by `delimiter_is_the_only_long_zero_run` in
[roundtrip.rs](../crates/codec/tests/roundtrip.rs). It encodes 17 frames of mixed
content and scans the bits. It asserts that the delimiter count matches the
frame count (or one more, for the filler), that the longest natural zero run is
below 31 and exactly 18, the bound derived from the codeword structure (the
corpus contains an escape of zigzag 64 followed by the escape of zigzag 9).

### `mark_loss`

`mark_loss(lost_bits)` handles a gap of `lost_bits` stream bits before the next
pushed chunk. It emits nothing. It either opens a pending `Loss` discard, with a
span of the consumed bits plus the gap, or extends the pending discard. It always
switches to `Hunt` and resets `zero_run` to 0. The pipeline calls it with
`count * 11 200` bits for a `ChunksLost` notice of `count` chunks.

Tests `loss_at_frame_start_is_reported_at_resync` and
`loss_mid_frame_is_reported_once_at_resync` cover the two cases.

### `discard`, `reset` and odd bytes

`reset()` is the epoch start. It calls `start_frame` (`Unary { zeros: 0 }`,
`pos = 0`, `in_progress` cleared), resets `zero_run`, and drops any pending
discard, so nothing is reported for a hunt that the epoch ended. It keeps the
recent frame lengths, which describe the same cameras, and it keeps the pixel
buffer, which is safe because prediction reads only pixels before `pos`.
Test `reset_drops_pending_discard_and_keeps_history` covers the history.
`is_hunting()` reports whether the state is `Hunt`.

`push_chunk` silently ignores a trailing odd byte (limitation (c)).

## 6. Stream loss monitor

`StreamLossMonitor` watches one stream. The stream id is fixed when it is
created and only labels the restart reasons. Each stream has its own monitor, so
the streams can be judged on different threads.

### Time buckets

The window is a ring of **100 ms buckets**, not a list of events. Each bucket
counts decoded frames, discarded frames, received chunks and lost chunks.
Recording is O(1), and memory is bounded by the bucket count.

- `window_ms` is rounded up to whole buckets, with at least one and at most
  4096. The cap is about 6.8 minutes.
- A window of `N` buckets covers the current bucket and the `N - 1` before it.
  The default 2000 ms window is 20 buckets, so it covers between 1.9 s and 2.0 s
  of history. The edge is accurate to one bucket.
- Buckets are recycled by slot. An event older than the window is dropped
  silently, and it does not disturb a newer bucket.
- The window ends at the latest time seen by a recording call or a `check`. It
  moves forward with the last time, and it is never pruned on read.

Test `chunk_window_prunes_by_bucket` checks the bucket behaviour, and
`window_prunes_old_events` checks that old events leave the count.

### Policy

| Field | Default | Meaning |
| --- | --- | --- |
| `window_ms` | 2000 | Length of the sliding window, rounded up to 100 ms buckets |
| `max_discard_ratio` | 0.30 | Restart when `discarded / frames` exceeds this |
| `min_frames` | 10 | The frame ratio is judged only with at least this many frames (0 acts as 1) |
| `max_chunk_loss_ratio` | 0.10 | Restart when `lost / chunks` exceeds this |
| `min_chunks` | 100 | The chunk ratio is judged only with at least this many chunks (0 acts as 1) |
| `stall_ms` | 1000 | Restart when a stream decodes no frame for this long |

`frames` is decoded plus discarded frames inside the window. `discarded` counts
the frame estimates of section 5, not discard events. `chunks` is received plus
lost chunks inside the window.

### API

| Method | Behaviour |
| --- | --- |
| `new(stream, LossPolicy)` | Creates a stopped monitor for one stream |
| `start(now_ms)` | Arms the monitor. Clears the buckets and sets both the window end and `last_progress_ms` to `now_ms`, which starts the stall clock. |
| `stop()` | Disarms; `check` returns `None` until the next `start`. The counts are kept. |
| `frames_decoded(now_ms)` | Counts one decoded frame and sets `last_progress_ms` |
| `frames_discarded(count, now_ms)` | Counts `count` discarded frames. Does not touch `last_progress_ms`. |
| `chunks_received(count, now_ms)` | Counts `count` chunks that arrived |
| `chunks_lost(count, now_ms)` | Counts `count` chunks that were declared lost |
| `check(now_ms)` | Returns the first violation, in the order of section 6, or `None` |
| `window_counts()` | `(decoded, discarded)` frames inside the window |
| `chunk_counts()` | `(received, lost)` chunks inside the window |

`window_counts` and `chunk_counts` read the window ending at the latest time
seen, so they agree with the last `check`. They do not move the window.

### Comparison semantics

- **Frame ratio** is judged when `frames >= max(min_frames, 1)`. It fires when
  `discarded as f32 / frames as f32 > max_discard_ratio`. The comparison is
  strict: 3 of 10 (exactly 30 %) does not fire (`below_threshold_no_restart`).
- **Chunk ratio** is judged when `chunks >= max(min_chunks, 1)`. It fires when
  `lost as f32 / chunks as f32 > max_chunk_loss_ratio`. The comparison is strict,
  so exactly 10 % is allowed (`chunk_loss_fires_above_ratio_only`). A loss of 50 %
  is ignored below `min_chunks` (`chunk_loss_needs_min_chunks`).
- **Stall** fires when `now_ms - last_progress_ms >= stall_ms`. The comparison
  is inclusive. Only decoded frames count as progress, so discards do not reset
  the clock (`discards_do_not_reset_stall`).

The chunk-ratio rule catches steady loss that the frame ratio underrates, such as
a little loss in every frame. The stall rule catches a stream that stops
producing frames.

### Check order

`check` returns `None` at once when stopped. Otherwise it moves the window end
to the latest time, then tests in this order and returns the first violation:
frame ratio, chunk ratio, stall. Test `check_order_is_frames_chunks_stall`
covers the order.

The pipeline checks the three monitors in stream order and returns the first
violation (section 7).

## 7. Receive pipeline

The pipeline is available in two forms. [`ReceivePipeline`](../crates/codec/src/pipeline.rs)
runs everything on the calling thread. For threaded use the same work is split
into two halves, so that the application can run each camera on its own worker.
The crate starts no threads: threading is the application's choice.

### Single-thread API

| Method | Behaviour |
| --- | --- |
| `new(PipelineConfig)` | Creates a stopped pipeline |
| `start_epoch(epoch: u16, now_ms)` | Accepts the epoch, resets every decoder to a frame start and arms the monitors |
| `stop()` | Stops the front and the monitors. Records are dropped until the next `start_epoch`. |
| `epoch() -> Option<u16>` | The accepted epoch |
| `push_datagram(&[u8], now_ms, &mut Vec<PipelineEvent>) -> Result<PushOutcome, DataError>` | Parses one record and offers it to the sequencer. Never checks the monitors. |
| `poll(now_ms, &mut Vec<PipelineEvent>) -> Option<RestartReason>` | Periodic tick: releases timed-out gaps, then checks the monitors |
| `stats(stream: u8) -> StreamStats` | Counters; all zero for a stream id outside 0 to 2 |

`PipelineConfig { sequencer, loss }` holds the `SequencerConfig` of `protocol`
and the `LossPolicy`. It derives `Default`.

`PipelineEvent` has three variants:

| Variant | Fields | Meaning |
| --- | --- | --- |
| `Frame` | `stream`, `frame` | A complete frame |
| `FrameDiscarded` | `stream`, `reason`, `frames` | One or more frames dropped; `frames` is the estimate of section 5 |
| `ChunksLost` | `stream`, `first`, `count` | The sequencer gave up on records. Emitted before the discard it causes. |

`StreamStats` has `sequencer` (the protocol counters, filled by the front),
`frames_decoded` and `frames_discarded` (session totals, the discards being
estimates), and `window_decoded` and `window_discarded` (the monitor window).

A datagram that fails `DataRecord::parse` returns `Err` and changes no state.
Sequencer semantics are in [section 7 of the protocol notes](protocol-crate.md#7-sequencer).

### Split halves

| Item | Role |
| --- | --- |
| `ReceiveFront` | Parses datagrams and runs the protocol sequencer for all three cameras. Its `push_datagram` and `poll` return `SequencerEvent`s, and it has `start_epoch`, `stop`, `epoch` and `stats`. It is `Send`. |
| `event_stream(&SequencerEvent) -> u8` | The camera a sequencer event belongs to, for routing |
| `StreamPipeline` | Decodes and monitors one camera. `new(stream, LossPolicy)`, `start(now_ms)`, `stop()`, `handle(SequencerEvent, now_ms, &mut Vec<PipelineEvent>)`, `check(now_ms) -> Option<RestartReason>`, `stats()` and `set_excluded(bool, now_ms)`. It is `Send`. A camera marked excluded (the device left it out of capture) never returns a restart reason from `check`; the mark survives `start` and `stop`, and taking it off starts the loss monitor over. `ReceivePipeline` has `set_excluded(stream, bool, now_ms)` and `is_excluded(stream)` for the same. |

`StreamPipeline::handle` ignores an event of another stream, so the router may
be simple. `StreamPipeline::stats` leaves the `sequencer` field at zero, because
only the front knows the protocol counters. `ReceiveFront::poll` returns nothing:
restart requests come from the `StreamPipeline::check` calls.

Compile-time checks assert that `ReceiveFront`, `StreamPipeline`,
`PipelineEvent` and `SequencerEvent` are `Send`.

### Single-thread dataflow

```text
UDP datagram (1418 bytes)
   |
   v
DataRecord::parse ------------- Err(DataError): returned, no state change
   |
   v
ReceiveFront::push_datagram            ReceiveFront::poll
   (Sequencer::push)                      (Sequencer::poll)
   |  SequencerEvent::Lost  -> ChunksLost event, chunks_lost,
   |                           mark_loss(count * 11 200 bits)
   |  SequencerEvent::Chunk -> chunks_received, push_chunk (1400 bytes)
   v
StreamPipeline[stream]  (one per camera: StreamDecoder + StreamLossMonitor)
   |  DecodeEvent::Frame / DecodeEvent::Discarded
   v
report(): totals, frames_decoded / frames_discarded on the monitor,
          PipelineEvent::Frame / FrameDiscarded
   |
   v   (poll only, streams 0, 1, 2 in order)
StreamLossMonitor::check --Some(reason)--> stop(), reason returned
```

`push_datagram` never checks the monitors, so a restart request waits for the
next `poll`. Within a stream, events follow the sequencer's release order. For a
loss, `ChunksLost` is pushed before the discard it causes. The discard itself
usually arrives later, at the next delimiter (section 5).

### Threaded deployment

The application runs one front on the socket thread and one worker per camera.
Each worker owns a `StreamPipeline`. The front routes each released sequencer
event to the worker of its stream. Frames and discards come back as
`PipelineEvent`s. A restart reason flows back to the socket thread, which stops
the front.

```mermaid
flowchart LR
    subgraph Socket["Socket thread"]
        UDP["UDP datagram"] --> FRONT["ReceiveFront<br/>push_datagram / poll"]
        FRONT --> ROUTE["event_stream<br/>routes each SequencerEvent"]
    end
    ROUTE -- "stream 0" --> W0["Worker 0<br/>StreamPipeline 0"]
    ROUTE -- "stream 1" --> W1["Worker 1<br/>StreamPipeline 1"]
    ROUTE -- "stream 2" --> W2["Worker 2<br/>StreamPipeline 2"]
    W0 -- "PipelineEvent" --> OUT["Frames and stats"]
    W1 -- "PipelineEvent" --> OUT
    W2 -- "PipelineEvent" --> OUT
    W0 -. "RestartReason" .-> FRONT
    W1 -. "RestartReason" .-> FRONT
    W2 -. "RestartReason" .-> FRONT
```

A sketch with the real names. Epoch handling, the timer ticks that drive the
stall rule on the workers, and the restart reply are the application's
responsibility and are left out:

```rust
use std::sync::mpsc;
use std::thread;

use codec::{PipelineConfig, PipelineEvent, ReceiveFront, StreamPipeline, event_stream};

let config = PipelineConfig::default();
let mut front = ReceiveFront::new(config.sequencer);
let mut senders = Vec::new();

for stream in 0..3u8 {
    let (sender, receiver) = mpsc::channel();
    let mut pipeline = StreamPipeline::new(stream, config.loss);
    thread::spawn(move || {
        let mut events: Vec<PipelineEvent> = Vec::new();
        for (event, now_ms) in receiver {
            pipeline.handle(event, now_ms, &mut events);
            // Forward `events`; `pipeline.check(now_ms)` may return a RestartReason.
        }
    });
    senders.push(sender);
}

// Socket thread, after EPOCH_STARTED:
front.start_epoch(epoch);
let mut released = Vec::new();
let _ = front.push_datagram(&buf[..n], now_ms, &mut released);
for event in released.drain(..) {
    let _ = senders[usize::from(event_stream(&event))].send((event, now_ms));
}
```

Test `threaded_pipeline_matches_single_thread` runs this shape with one front
and three worker threads over a mixed wire with losses. Every stream reports the
same events in the same order as the single-thread pipeline.

### Poll semantics

`ReceivePipeline::poll` runs in two steps. It first calls `ReceiveFront::poll`,
which declares gaps lost once their oldest held record has waited `max_wait_ms`.
The resulting events are dispatched like pushed records. It then checks the three
`StreamLossMonitor`s in stream order and returns the first violation. A `Some`
result stops the whole pipeline and is returned. After the stop, `check` returns
`None` and the sequencer answers `OtherEpoch` for every record, so a restart is
returned once per epoch. Decoders are not reset by a restart; the next
`start_epoch` resets them.

### Intended use

The application owns the socket, the clock and the control channel. The names
`buf`, `now_ms`, `send_restart_capture` and `epoch` are application code.

```rust
use codec::{PipelineConfig, PipelineEvent, ReceivePipeline};

let mut pipeline = ReceivePipeline::new(PipelineConfig::default());
let mut events: Vec<PipelineEvent> = Vec::new();

// On EPOCH_STARTED from the C5:
pipeline.start_epoch(epoch, now_ms());

// On every UDP datagram from the C5:
let _ = pipeline.push_datagram(&buf[..n], now_ms(), &mut events);
for event in events.drain(..) {
    // Frame goes to the display; discards and ChunksLost go to the stats.
    let _ = event;
}

// Every 5 to 10 ms:
if let Some(reason) = pipeline.poll(now_ms(), &mut events) {
    // The pipeline has stopped itself. Ask for a new epoch.
    send_restart_capture(reason); // RESTART_CAPTURE, then wait for EPOCH_STARTED
}
```

After a restart request, expect no frames until the next `EPOCH_STARTED`.

## 8. Known limitations

**(a) Estimated frame counts can undercount.** A discard counts the frames it
destroyed by estimate (section 5), not by observation. The span is divided by
the longest of the last 8 decoded frames, and the result is rounded. So the
estimate errs low:

- Frames longer than the recent ones, or a span that covers part of two frames,
  can be counted as fewer frames than were lost.
- Under heavy loss, each undercounted hunt adds to the shortfall, so the frame
  ratio is a lower bound.

Two rules back this up. The chunk-loss ratio counts lost chunks directly, so it
does not depend on the frame estimate. The stall rule catches total starvation.
A stream can still lose frames at a rate just under the chunk threshold without
either rule firing. No test covers this undercount.

Nothing is lost silently any more. Every gap and every malformed frame opens a
pending discard, and the next delimiter reports it. The old case of a gap at a
frame start, which emitted nothing, is now reported at resync.

**(b) Epoch start.** `reset()` syncs every stream at a frame start, and
`start_epoch` expects sequence 0. The hardware guarantees that the decoder's
assumption holds: a new epoch resets the DVP modules, which resync on VSYNC, and
the pipeline reset discards the bitpacker's partial word. So every stream of a
new epoch starts at pixel (0,0) on a clean bit boundary.

If that guarantee were broken and a stream started mid-frame, the partial frame
would decode as if it began at pixel 0. It has fewer codewords than a whole
frame, so it would normally end at an early delimiter and be discarded, not
shown. The crate does not check the assumption, and no test covers a mid-frame
start.

**(c) Other limitations.**

- **Odd trailing byte is dropped silently** by `push_chunk`. The sequencer only
  passes 1400-byte payloads, so this matters only for other callers.
- **Window reads follow the last event.** `window_counts` and `chunk_counts`
  read the window ending at the latest time seen by a recording call or a
  `check`. After a restart, `stats()` shows the window as it was then. That is
  probably intended, but it is not documented.
- **Stall clock starts at epoch start,** not at the first frame. The default
  1000 ms must cover camera start-up and the time to the first complete frame.
  The crate does not know the frame rate, so this margin is unchecked.
- **Frame copy per frame.** `finish_frame` clones the 50 176-byte buffer for each
  decoded frame. That is simple, not a defect.
- **Corrupted datagrams become losses late.** A CRC failure is rejected by
  `DataRecord::parse`, so the sequencer sees a gap. It is declared lost only when
  a later record arrives or `poll` times out, after `max_wait_ms`.

## 9. Tests

There are 67 `#[test]` functions: 66 run by default and one is `#[ignore]`.
[`common/mod.rs`](../crates/codec/tests/common/mod.rs) holds helpers and no tests.

### [roundtrip.rs](../crates/codec/tests/roundtrip.rs): 9 tests

| Test | Covers |
| --- | --- |
| `round_trip_content_classes` | Eight content classes decode to the encoder's reconstruction, error at most `NEAR` |
| `edge_values_clamp_into_byte_range` | All-255 reconstruction stays within `NEAR` of 255 |
| `multi_frame_stream_decodes_in_order` | Five frames over 1400-byte pieces, frames spanning chunks |
| `encoder_chunks_are_exact` | Whole chunks from `take_chunks`; the rest stays pending |
| `piece_size_does_not_change_output` | Piece sizes 2 to 2802 give identical events |
| `split_at_halfword_offsets_is_equivalent` | Two pushes at many halfword offsets give identical events |
| `delimiter_straddling_chunk_boundary_decodes` | Piece sizes 2, 4, 6, 8 with varied bit alignment |
| `delimiter_is_the_only_long_zero_run` | Delimiter count; longest natural zero run below 31 and at most 18 |
| `frame_pixel_count_is_exact` | One frame decodes as `Frame`, not `EarlyDelimiter` |

### [recovery.rs](../crates/codec/tests/recovery.rs): 18 tests

| Test | Covers |
| --- | --- |
| `resync_after_loss_at_every_chunk` | Drops each chunk in turn; no wrong frame, and frames with surviving delimiters decode |
| `loss_at_frame_start_is_reported_at_resync` | `mark_loss` at a frame start emits nothing; one `Loss` at the next delimiter |
| `loss_mid_frame_is_reported_once_at_resync` | One `Loss` at resync; a second loss while hunting adds to the span, not to the events |
| `hunting_skips_garbage_then_decodes_next_frame` | Hunting skips a whole frame and syncs on the next |
| `bad_escape_value_is_discarded` | Escape value 5 (below 9): `BadEscape` at resync, then recovery |
| `escape_value_above_max_zigzag_is_discarded` | Escape values 77, 100 and 127: `BadEscape` at resync, then recovery |
| `missing_second_delimiter_word_is_discarded` | `0x0000` then `0x0002`: `BadDelimiter` at resync, then recovery |
| `too_many_pixels_is_discarded` | 50 177 codewords: `TooManyPixels` at resync, then recovery |
| `early_delimiter_keeps_sync` | 100 pixels then a delimiter: `EarlyDelimiter` at once, next frame decodes |
| `malformed_discard_is_deferred_to_resync` | A malformed frame and the content after it are reported once, with the original reason and one frame |
| `zero_run_is_reset_when_a_malformed_frame_starts_a_hunt` | A corrupted 32-zero delimiter does not resync at the following `0x0001`; the frame behind it is skipped |
| `reset_mid_frame_then_fresh_stream` | `reset` mid-frame and while hunting; a fresh stream then decodes completely |
| `reset_drops_pending_discard_and_keeps_history` | A pending discard is dropped and never reported; the length history still serves a later gap |
| `loss_estimate_counts_swallowed_frames` | About three of 14 similar frames swallowed by one gap: one report within one of the true count |
| `one_chunk_loss_inside_a_frame_is_one_frame` | One lost chunk costs one frame, however large the chunk is compared with the frame |
| `loss_before_any_frame_is_one_frame` | Before any frame has decoded, even a huge gap is one frame |
| `encoder_chunks_feed_decoder` | Encoder chunks and pending tail feed the decoder |
| `one_chunk_loss_in_a_noisy_frame_is_one_frame_with_mixed_content` | Smooth and noisy frames alternate; one lost chunk in a noisy frame is still one frame |

### [k0.rs](../crates/codec/tests/k0.rs): 2 tests

| Test | Covers |
| --- | --- |
| `constant_frame_is_one_bit_per_pixel_then_delimiter` | A constant 128 frame is 50 176 one bits, then `0x0000 0x0001`, and decodes to 128 |
| `smallest_escape_is_the_first_codeword` | Pixel 0 of 102 gives zigzag 9: the first 16 bits are `0000000000001001` and the frame decodes |

### [golden.rs](../crates/codec/tests/golden.rs): 3 tests

The golden vectors are copied from the hdl repository to
[tests/data](../crates/codec/tests/data/codec_golden_vectors.json). The two
frames (`ramp` and `noise`, from the LCG) are checked against their input and
reconstruction SHA-256 digests. Encoding both gives the golden bit count and the
digests of the complete halfwords. A stream of three frames decodes back to the
reconstructions of the first two.

### Unit tests

[model.rs](../crates/codec/src/model.rs) checks every residual magnitude 0 to 255
against the bins, every pixel and predictor pair against the error bounds and
the sign rule, the clamp cases and the zigzag round trip. [encoder.rs](../crates/codec/src/encoder.rs)
checks the codeword table for `q` from -5 to 5, and 38.

### [monitor.rs](../crates/codec/tests/monitor.rs): 12 tests

| Test | Covers |
| --- | --- |
| `below_threshold_no_restart` | Exactly 30 % discarded does not fire; window counts |
| `ratio_over_threshold_requests_restart` | Over 30 % with enough frames fires `LossRate`; a discard event counts as the frames it stands for |
| `ratio_needs_min_frames` | Nine of nine is ignored; the tenth frame fires |
| `window_prunes_old_events` | Events older than the window stop counting; events inside it count |
| `chunk_loss_fires_above_ratio_only` | The chunk ratio fires above 10 %; exactly 10 % is allowed |
| `chunk_loss_needs_min_chunks` | The chunk ratio is not judged below `min_chunks`, even at 50 % loss |
| `chunk_window_prunes_by_bucket` | Chunk counts leave the window by bucket; a recycled bucket starts from zero |
| `check_order_is_frames_chunks_stall` | Frame ratio is reported before chunk ratio, and both before the stall |
| `stall_after_silence` | `Stall` at `stall_ms` with the silent time; a decoded frame resets the clock |
| `discards_do_not_reset_stall` | Discarded frames are not progress for the stall clock |
| `stop_suppresses_and_start_resets` | No restart while stopped; `start` clears history and restarts the stall clock |
| `degenerate_policy_and_counts_are_safe` | A zero-length window and huge counts neither panic nor overflow |

### [pipeline.rs](../crates/codec/tests/pipeline.rs): 18 tests (one ignored)

| Test | Covers |
| --- | --- |
| `clean_run_decodes_everything` | Three interleaved streams: all frames, no events, no restart |
| `dropped_datagram_costs_one_frame` | One dropped chunk: one frame lost, one `ChunksLost` |
| `duplicate_and_reorder_lose_nothing` | Swap and duplicate cost nothing; counters record them |
| `corrupted_datagram_is_a_loss` | CRC failure costs one frame |
| `sustained_loss_requests_one_restart_then_stops` | Losing every third datagram of one stream: one `LossRate` restart, then `OtherEpoch`; new epoch decodes cleanly |
| `silent_stream_stalls` | Silent stream gives `Stall` at 250 ms; other streams' prefixes are clean |
| `old_epoch_is_ignored_after_a_new_one_starts` | Old-epoch records mixed with new ones are ignored |
| `gap_times_out_through_poll` | A trailing gap is declared lost by `poll` alone |
| `malformed_datagram_changes_no_state` | Stats, events and epoch unchanged by malformed input |
| `stats_of_unknown_stream_are_default` | `stats(3)` and an unstarted pipeline report defaults |
| `steady_chunk_loss_requests_restart_by_chunk_ratio` | Dropping every 5th chunk of one stream (20 %) with the frame rule disabled: the chunk rule alone requests the restart |
| `steady_chunk_loss_is_caught_by_the_default_policy` | The same kind of loss under the default policy is caught by whichever rule fires first, blaming the right stream |
| `heavy_contiguous_loss_counts_several_frames` | A long contiguous loss counts as the several frames it destroyed, not as one discard |
| `threaded_pipeline_matches_single_thread` | One front and three worker threads report the same events, in the same order, as the single-thread pipeline |
| `throughput` (`#[ignore]`) | Prints throughput; asserts 60 frames decoded |

### Running

```text
cargo test -p codec
cargo test -p codec --release -- --ignored --nocapture throughput
```

The first runs the 52 default tests. The second runs the benchmark in release
mode and prints frame count, payload size and rates.

Measured on the developer's machine in release mode, for 60 mixed frames
(1.97 MB) through the full pipeline. These are single-machine figures, and
run-to-run variation is noticeable:

| Configuration | Throughput | Frames per second |
| --- | --- | --- |
| Single thread (`ReceivePipeline`) | about 26 to 32 MB/s | about 800 to 965 |
| Front plus three worker threads | about 76 to 95 MB/s | about 2,300 to 2,900 |
