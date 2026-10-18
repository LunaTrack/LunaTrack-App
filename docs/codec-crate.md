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
  the next delimiter.
- **Loss monitor.** [`LossMonitor`](../crates/codec/src/monitor.rs) counts
  decoded and discarded frames per stream over a sliding window and reports
  sustained loss.
- **Receive pipeline.** [`ReceivePipeline`](../crates/codec/src/pipeline.rs)
  chains the protocol sequencer, one decoder per camera and the monitor.
- **Reference encoder.** [`StreamEncoder`](../crates/codec/src/encoder.rs) is
  for the simulator and the tests.

The crate is pure. It has no I/O, threads or clock. Every time value is a
`now_ms: u64` from the caller, on any monotonic origin. Its only dependency is
the `protocol` crate.

**Loss policy.** A single missing, duplicated or reordered record drops at most
the frame it touches. The decoder resynchronises at the next delimiter, and the
stream stays usable. A restart is requested only on sustained loss: a
discarded-frame ratio above the threshold, or a stream that decodes nothing for
the stall interval. Restart requests come only from `LossMonitor::check`, which
the pipeline calls from `poll`.

## 2. Module map

| File | Responsibility | Main public items |
| --- | --- | --- |
| [`lib.rs`](../crates/codec/src/lib.rs) | Module declarations and re-exports | Everything below |
| [`model.rs`](../crates/codec/src/model.rs) | Format constants, predictor, quantizer, zigzag | Constants only (`pub`); functions are `pub(crate)` |
| [`encoder.rs`](../crates/codec/src/encoder.rs) | Reference encoder | `StreamEncoder`, `reconstruct` |
| [`decoder.rs`](../crates/codec/src/decoder.rs) | Bit-serial decoder and recovery | `StreamDecoder`, `Frame`, `DecodeEvent`, `DiscardReason` |
| [`monitor.rs`](../crates/codec/src/monitor.rs) | Window and stall policy | `LossMonitor`, `LossPolicy`, `RestartReason` |
| [`pipeline.rs`](../crates/codec/src/pipeline.rs) | Datagram to frame glue | `ReceivePipeline`, `PipelineConfig`, `PipelineEvent`, `StreamStats` |

## 3. Stream format

### Constants

| Constant | Value | Meaning |
| --- | --- | --- |
| `FRAME_SIZE` | 224 | Width and height. The camera must output this size. |
| `FRAME_PIXELS` | 50 176 | `FRAME_SIZE` squared |
| `NEAR` | 3 | Maximum absolute reconstruction error |
| `NEAR_DENOM` | 7 | Quantizer step, `2 * NEAR + 1` |
| `SQ_SIZE` | 7 | Signed width of the quantized residual; used only to derive `Q_THRESH` |
| `K` | 1 | Rice parameter: low bits after the unary part. Asserted `>= 1`. |
| `Q_THRESH` | 9 | `16 - SQ_SIZE`. Quotients below this are Rice coded. |
| `ESCAPE_MIN` | 18 | `Q_THRESH << K`, the smallest escape-coded zigzag value (crate-private) |
| `ESCAPE_BITS` | 16 | Width of the escape word and of each delimiter word |
| `DELIMITER_FIRST_WORD` | `0x0000` | First delimiter word |
| `DELIMITER_SECOND_WORD` | `0x0001` | Second delimiter word |
| `SYNC_ZERO_RUN` | 31 | Zero-run length that marks a delimiter when hunting |
| `CHUNK_BYTES` | 1400 | Payload of one data record, and the chunk size |

The HDL repository is the source of truth: `docs/SHARED_IMAGE_CODEC.md` and
`logic/sim/verilator/codec_reference.hpp` in `facial_v2_hdl`. The constants and
the encoder are ported from them.

### Per-pixel coding

- **Predictor (MED / LOCO-I)**, [`predict`](../crates/codec/src/model.rs). With
  `a` left, `b` above and `c` upper-left: if `c >= max(a, b)` predict `min(a, b)`;
  if `c <= min(a, b)` predict `max(a, b)`; otherwise `a + b - c`. The first pixel
  predicts 128, the first row uses its left neighbour and the first column its
  upper one.
- **Quantizer**, [`quantize`](../crates/codec/src/model.rs). `q = sign(r) *
  ((|r| + NEAR) / NEAR_DENOM)` with `r = x - p`. The reconstruction is
  `clamp(p + q * NEAR_DENOM, 0, 255)`. Prediction uses reconstructed neighbours,
  so the error stays within `NEAR` and does not accumulate.
- **Zigzag**: `0, -1, 1, -2, ...` maps to `0, 1, 2, 3, ...`.
- **Rice code** for zigzag `z` with quotient `q = z >> K` when `q < 9`: `q`
  zeros, a one, then the `K` low bits. For `K = 1` that is `q + 2` bits.
- **Escape code** when `q >= 9` (so `z >= 18`): the 16-bit word `z`. Since
  `|r| <= 255`, `|q| <= 36` and `z <= 72`, the word has nine leading zeros.
  A Rice code never starts with nine zeros, so the escape is unambiguous.
- **Delimiter** after every frame: `0x0000` then `0x0001`, 32 bits. Frames are
  never padded.

Zigzag values 1 to 17 are never escape coded, and the decoder treats an escape
value in that range as malformed.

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
frame data. The `SYNC_ZERO_RUN` doc comment says the longest natural run is 17
bits. That is an observation on the test corpus, not a proof (see section 9).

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
| `Remainder` | `quotient`, `bits`, `value` | Reading the `K` low bits after the one |
| `Escape` | `bits`, `value` | Reading the 7 value bits after nine zeros |
| `DelimiterTail` | `bits`, `value` | Reading the 16-bit second delimiter word |
| `Hunt` | none | Skipping bits until a delimiter ends |

```mermaid
stateDiagram-v2
    [*] --> Unary
    Unary --> Remainder: one after q zeros (q < 9)
    Unary --> Escape: 9th zero
    Remainder --> Unary: pixel decoded
    Remainder --> Hunt: pixel past 224 x 224 (TooManyPixels)
    Escape --> DelimiterTail: 7 bits are 0
    Escape --> Unary: 7 bits >= 18, pixel decoded
    Escape --> Hunt: 7 bits in 1..17 (BadEscape)
    Escape --> Hunt: pixel past 224 x 224 (TooManyPixels)
    DelimiterTail --> Unary: 0x0001, full frame (Frame)
    DelimiterTail --> Unary: 0x0001, short frame (EarlyDelimiter)
    DelimiterTail --> Hunt: other second word (BadDelimiter)
    Hunt --> Unary: one after 31 or more zeros
```

### Decode loop

`push_chunk` takes halfwords and feeds `push_bit` from bit 15 down to bit 0.
`push_bit` updates `zero_run` first, which counts consecutive zeros across
chunks and is not reset by discards. In `Hunt` the only action is the sync
check. Otherwise the bit advances the grammar and sets `in_progress`.

`finish_pixel` predicts from the frame buffer built so far, reconstructs the
pixel and advances `pos`. `finish_frame` runs at a completed delimiter. A full
frame emits `Frame` with a copy of the buffer. A short frame emits
`Discarded(EarlyDelimiter)`. Both call `start_frame`, so the decoder stays synced.

### Discard reasons

| Reason | Fires when | After |
| --- | --- | --- |
| `Loss` | `mark_loss` runs while a frame is in progress | Hunt |
| `TooManyPixels` | A codeword completes with 50 176 pixels already decoded (the 50 177th) | Hunt |
| `EarlyDelimiter` | A delimiter completes with `pos` below 50 176 | Stays synced |
| `BadDelimiter` | The 16 bits after `0x0000` are not `0x0001` | Hunt |
| `BadEscape` | The 7-bit escape value is in `1..=17` | Hunt |

`EarlyDelimiter` is the only discard that keeps sync, because the delimiter is
a valid frame start. Test `early_delimiter_keeps_sync` checks this. The others
hunt past the rest of the frame to its own delimiter. For `TooManyPixels` that
delimiter comes after the extra codewords.

### Resync rule

While hunting, a `1` after at least `SYNC_ZERO_RUN` (31) zeros starts a frame
(`zeros_before >= 31` in `push_bit`). The counter is outside the grammar, so a
failure that enters hunting carries the zeros it already consumed. Two
consequences:

- `mark_loss` resets `zero_run` to 0, so a gap inside a delimiter's zero run
  makes that delimiter invisible.
- `discard` does not reset `zero_run`, so zeros consumed by a malformed frame
  count toward a sync (limitation (c)).

Uniqueness is checked by `delimiter_is_the_only_long_zero_run` in
[roundtrip.rs](../crates/codec/tests/roundtrip.rs). It encodes 17 frames of mixed
content and scans the bits. It asserts that the delimiter count matches the
frame count (or one more, for the filler), that the longest natural zero run is
below 31 and at most 17. The observed maximum is 17 bits. The argument is
empirical; no bound was derived from the codeword structure.

### `mark_loss`

`mark_loss(&mut events)` handles a gap in the stream.

- If a frame is in progress (at least one of its bits consumed), it pushes
  `Discarded(Loss)`.
- If the decoder is hunting or has consumed nothing of the next frame, it emits
  nothing. Tests `loss_at_frame_start_emits_nothing` and
  `loss_mid_frame_emits_one_loss` cover these.
- It always switches to `Hunt` and resets `zero_run` to 0.

### `reset` and odd bytes

`reset()` calls `start_frame` (`Unary { zeros: 0 }`, `pos = 0`,
`in_progress = false`) and resets `zero_run`. It is the epoch start. It keeps
the pixel buffer, which is safe because prediction reads only pixels before
`pos`. `is_hunting()` reports whether the state is `Hunt`.

`push_chunk` silently ignores a trailing odd byte (limitation (c)).

## 6. Loss monitor

### Policy

| Field | Default | Meaning |
| --- | --- | --- |
| `window_ms` | 2000 | Window over which decoded and discarded frames are counted |
| `max_discard_ratio` | 0.30 | Restart when `discarded / total` exceeds this |
| `min_frames` | 4 | The ratio is judged only with at least this many frames (0 acts as 1) |
| `stall_ms` | 1000 | Restart when a stream decodes no frame for this long |

### API

| Method | Behaviour |
| --- | --- |
| `new(LossPolicy)` | Creates a stopped monitor |
| `start(now_ms)` | Arms the monitor. Clears events and sets every `last_progress_ms` to `now_ms`, which starts the stall clocks. |
| `stop()` | Disarms; `check` returns `None` until the next `start`. Events are kept. |
| `frame_decoded(stream, now_ms)` | Records a decoded frame and sets `last_progress_ms`. Prunes. |
| `frame_discarded(stream, now_ms)` | Records a discard. Does not touch `last_progress_ms`. Prunes. |
| `check(now_ms)` | Returns the first violation in stream order, or `None` |
| `window_counts(stream)` | `(decoded, discarded)` in the stored events; `(0, 0)` out of range |

Recording calls ignore streams outside 0 to 2.

### Comparison semantics

- **Pruning** removes events whose age is strictly greater than `window_ms`. An
  event exactly `window_ms` old is kept.
- **Loss rate** fires when `total >= max(min_frames, 1)` and
  `discarded as f32 / total as f32 > max_discard_ratio`. The comparison is
  strict: 3 of 10 (exactly 30 %) does not fire (`below_threshold_no_restart`).
- **Stall** fires when `now_ms - last_progress_ms >= stall_ms`. The comparison
  is inclusive. Discards do not count as progress (`discards_do_not_reset_stall`).

### Check order

`check` returns `None` at once when stopped, without pruning. Otherwise it
visits streams 0, 1, 2. For each stream it prunes, tests the loss rate, then the
stall. It returns the first violation. Later streams are not visited.

`window_counts` returns `(total - discarded, discarded)` and does not prune. Its
values are as current as the last recording call or `check`.

## 7. Receive pipeline

### Types and API

| Item | Role |
| --- | --- |
| `PipelineConfig { sequencer, loss }` | `SequencerConfig` from `protocol` and `LossPolicy`. Derives `Default`. |
| `PipelineEvent` | `Frame { stream, frame }`, `FrameDiscarded { stream, reason }`, `ChunksLost { stream, first, count }` |
| `StreamStats` | `sequencer`, `frames_decoded` and `frames_discarded` (session totals), `window_decoded` and `window_discarded` (monitor) |
| `new(PipelineConfig)` | Creates a stopped pipeline |
| `start_epoch(epoch: u16, now_ms)` | Accepts the epoch, resets every decoder to a frame start, arms the monitor |
| `stop()` | Stops the sequencer and the monitor. Records are dropped until the next `start_epoch`. |
| `epoch() -> Option<u16>` | The accepted epoch |
| `push_datagram(&[u8], now_ms, &mut Vec<PipelineEvent>) -> Result<PushOutcome, DataError>` | Parses one record and offers it to the sequencer |
| `poll(now_ms, &mut Vec<PipelineEvent>) -> Option<RestartReason>` | Periodic tick: releases timed-out gaps, then checks the monitor |
| `stats(stream: u8) -> StreamStats` | Counters; all zero for a stream id outside 0 to 2 |

A datagram that fails `DataRecord::parse` returns `Err` and changes no state.
Sequencer semantics are in [section 7 of the protocol notes](protocol-crate.md#7-sequencer).

### Dataflow

```text
UDP datagram (1418 bytes)
   |
   v
DataRecord::parse ------------- Err(DataError): returned, no state change
   |
   v
Sequencer::push (push_datagram)        Sequencer::poll (poll)
   |  SequencerEvent::Lost  -> ChunksLost event, decoder.mark_loss
   |  SequencerEvent::Chunk -> decoder.push_chunk (1400 bytes)
   v
StreamDecoder[stream]  (one per camera)
   |  DecodeEvent::Frame / DecodeEvent::Discarded
   v
report(): totals, LossMonitor::frame_decoded / frame_discarded,
          PipelineEvent::Frame / FrameDiscarded
   |
   v   (poll only)
LossMonitor::check --Some(reason)--> stop(), reason returned
```

`push_datagram` never checks the monitor, so a restart request waits for the
next `poll`. Within a stream, events follow the sequencer's release order. For a
loss, `ChunksLost` is pushed before the discard it causes.

### Poll semantics

`poll` runs in two steps. It first calls `Sequencer::poll`, which declares gaps
lost once their oldest held record has waited `max_wait_ms`. The resulting events
are dispatched like pushed records. It then calls `LossMonitor::check`. A
`Some` result stops the pipeline and is returned. After the stop, `check`
returns `None` and the sequencer answers `OtherEpoch`, so a restart is returned
once per epoch. Decoders are not reset by a restart; the next `start_epoch`
resets them.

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

**(a) Undercounted losses.** The monitor counts only the `Discarded` events,
and one event can stand for several lost frames.

- A gap that begins at a frame start emits nothing, since no bit of that frame
  was consumed. If the gap covers that frame's body and delimiter, the next frame
  is also lost. Two frames are gone and no event is emitted.
- A gap that covers a frame's delimiter and the body of the next frame gives one
  `Loss`. The following frame's delimiter then syncs the decoder, so the frame
  after the gap is lost silently. Two frames are gone and one `Discarded` is
  counted.

Under heavy loss the discard ratio is therefore a lower bound.

The stall rule is only a backstop for total starvation. It fires when a stream
has decoded no frame for `stall_ms`. A stream that still decodes an occasional
frame between undercounted losses never stalls, and the restart then depends on
the undercounted ratio. This follows from the code. No test covers an undercount.

**(b) Epoch-start assumption.** `reset()` syncs at a frame start, and
`start_epoch` expects sequence 0. The decoder assumes each stream begins at the
first codeword of a frame. If a stream starts mid-frame, the partial frame is
decoded as if it began at pixel 0. It ends in a short delimiter or a malformed
code, so it yields a `Discarded` event and no frame. No test covers this, and
the crate does not check it.

**(c) Other limitations.**

- **Zero run survives a discard.** `discard` keeps `zero_run`. A malformed
  `DelimiterTail` of 16 zeros gives a run of 32 zeros, and the next one bit syncs
  immediately, mid-frame. Clean streams do not produce this, but corrupted input
  can. No test covers it.
- **Window counts are not pruned on read.** `window_counts` does not prune, and
  `check` returns before pruning when stopped. After a restart, `stats()` shows
  the window as it was at the restart. That is probably intended, but it is not
  documented.
- **Stall clock starts at epoch start,** not at the first frame. The default
  1000 ms must cover camera start-up and the time to the first complete frame.
  The crate does not know the frame rate, so this margin is unchecked.
- **Odd trailing byte is dropped silently** by `push_chunk`. The sequencer only
  passes 1400-byte payloads, so this matters only for other callers.
- **Frame copy per frame.** `finish_frame` clones the 50 176-byte buffer for each
  decoded frame. That is simple, not a defect.
- **Corrupted datagrams become losses late.** A CRC failure is rejected by
  `DataRecord::parse`, so the sequencer sees a gap. It is declared lost only when
  a later record arrives or `poll` times out, after `max_wait_ms`.

## 9. Tests

There are 38 `#[test]` functions: 37 run by default and one is `#[ignore]`.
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
| `delimiter_is_the_only_long_zero_run` | Delimiter count; longest natural zero run below 31 and at most 17 |
| `frame_pixel_count_is_exact` | One frame decodes as `Frame`, not `EarlyDelimiter` |

### [recovery.rs](../crates/codec/tests/recovery.rs): 10 tests

| Test | Covers |
| --- | --- |
| `resync_after_loss_at_every_chunk` | Drops each chunk in turn; no wrong frame, and frames with surviving delimiters decode |
| `loss_at_frame_start_emits_nothing` | `mark_loss` at a frame start only hunts |
| `loss_mid_frame_emits_one_loss` | One `Loss`; a second loss while hunting adds nothing |
| `hunting_skips_garbage_then_decodes_next_frame` | Hunting skips a whole frame and syncs on the next |
| `bad_escape_value_is_discarded` | Escape value 5: `BadEscape`, then recovery |
| `missing_second_delimiter_word_is_discarded` | `0x0000` then `0x0002`: `BadDelimiter`, then recovery |
| `too_many_pixels_is_discarded` | 50 177 codewords: `TooManyPixels`, then recovery |
| `early_delimiter_keeps_sync` | 100 pixels then a delimiter: `EarlyDelimiter`, next frame decodes |
| `reset_mid_frame_then_fresh_stream` | `reset` mid-frame and while hunting |
| `encoder_chunks_feed_decoder` | Encoder chunks and pending tail feed the decoder |

### [monitor.rs](../crates/codec/tests/monitor.rs): 8 tests

| Test | Covers |
| --- | --- |
| `below_threshold_no_restart` | Exactly 30 % does not fire; window counts |
| `ratio_over_threshold_requests_restart` | 4 of 10 fires `LossRate` with the right counts |
| `ratio_needs_min_frames` | Three of three is ignored; the fourth frame fires |
| `window_prunes_old_events` | Old events stop counting |
| `stall_after_silence` | `Stall` at exactly `stall_ms`; a decoded frame resets it |
| `discards_do_not_reset_stall` | Discards are not progress |
| `stop_suppresses_and_start_resets` | No restart while stopped; `start` clears history |
| `bad_stream_id_is_ignored` | Out-of-range ids ignored without panic |

### [pipeline.rs](../crates/codec/tests/pipeline.rs): 11 tests (one ignored)

| Test | Covers |
| --- | --- |
| `clean_run_decodes_everything` | Three interleaved streams: all frames, no events, no restart |
| `dropped_datagram_costs_one_frame` | One dropped chunk: one frame lost, one `ChunksLost` |
| `duplicate_and_reorder_lose_nothing` | Swap and duplicate cost nothing; counters record them |
| `corrupted_datagram_is_a_loss` | CRC failure costs one frame |
| `sustained_loss_requests_one_restart_then_stops` | One `LossRate` restart, then `OtherEpoch`; new epoch decodes cleanly |
| `silent_stream_stalls` | Silent stream gives `Stall` at 250 ms; other streams' prefixes are clean |
| `old_epoch_is_ignored_after_a_new_one_starts` | Old-epoch records mixed with new ones are ignored |
| `gap_times_out_through_poll` | A trailing gap is declared lost by `poll` alone |
| `malformed_datagram_changes_no_state` | Stats, events and epoch unchanged by malformed input |
| `stats_of_unknown_stream_are_default` | `stats(3)` and an unstarted pipeline report defaults |
| `throughput` (`#[ignore]`) | Prints throughput; asserts 60 frames |

### Running

```text
cargo test -p codec
cargo test -p codec --release -- --ignored --nocapture throughput
```

The first runs the 37 default tests. The second runs the benchmark in release
mode and prints frame count, payload size and rates.

Measured on the developer's machine in release mode: about 25.6 MB/s and about
780 frames per second, for 60 frames of mixed content (20 per stream) through the
full pipeline. These are single-machine figures.
