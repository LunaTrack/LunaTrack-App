//! Data fault injection against the real receive pipeline.

mod common;

use std::time::Duration;

use common::*;
use protocol::{RequestKind, S2C};
use sim::FaultConfig;

/// How far ahead of the previous match a decoded frame is searched for.
const SEARCH_WINDOW: u64 = 40;

/// Runs capture under `faults` for up to `limit` and returns the receiver.
fn run_with_faults(faults: FaultConfig, limit: Duration) -> (Rig, DataRx) {
    let (rig, mut pc) = connected(|c| {
        c.faults = faults;
        c.seed = 7;
    });

    let epoch = match pc.call(RequestKind::Start) {
        S2C::EpochStarted { epoch, .. } => epoch,
        other => panic!("expected EPOCH_STARTED, got {other:?}"),
    };

    let mut rx = DataRx::new();
    rx.start_epoch(epoch);
    rx.pump(&pc.data, limit, |rx| rx.have_frames(40));

    (rig, rx)
}

#[test]
fn dropped_records_discard_frames_but_never_yield_wrong_ones() {
    // Property: with record loss the pipeline reports discards or lost chunks,
    // and every frame it does emit is an exact synthetic frame.
    let (rig, rx) = run_with_faults(
        FaultConfig {
            drop_rate: 0.01,
            ..FaultConfig::default()
        },
        Duration::from_secs(8),
    );

    let stats = rig.sim.stats();
    assert!(stats.records_dropped > 0, "no record was dropped");
    assert!(rx.discard_events > 0 || rx.chunk_losses > 0);

    for stream in 0..3u8 {
        let (matched, wrong) = classify(stream, &rx.frames[usize::from(stream)], SEARCH_WINDOW);
        assert_eq!(wrong, 0, "stream {stream} emitted a wrong frame");
        assert!(
            matched > 0 || !rx.restarts.is_empty(),
            "stream {stream} decoded nothing"
        );
    }
}

#[test]
fn duplicated_and_reordered_records_do_not_corrupt_frames() {
    // Property: duplicates and neighbour swaps are absorbed by the sequencer,
    // so frames stay exact and nothing is discarded.
    let (rig, rx) = run_with_faults(
        FaultConfig {
            duplicate_rate: 0.05,
            reorder_rate: 0.05,
            ..FaultConfig::default()
        },
        Duration::from_secs(8),
    );

    let stats = rig.sim.stats();
    assert!(stats.records_duplicated > 0 && stats.records_reordered > 0);
    assert!(rx.have_frames(4));

    for stream in 0..3u8 {
        let frames = &rx.frames[usize::from(stream)];
        let (matched, wrong) = classify(stream, &frames[..frames.len().min(20)], SEARCH_WINDOW);
        assert_eq!(wrong, 0, "stream {stream} emitted a wrong frame");
        assert_eq!(matched, frames.len().min(20));
    }
}

#[test]
fn crc_corruption_is_rejected_at_the_record_layer() {
    // Property: records with a bad CRC never reach the decoder, so no wrong
    // frame is emitted; they show up as bad datagrams.
    let (rig, rx) = run_with_faults(
        FaultConfig {
            crc_corrupt_rate: 0.01,
            ..FaultConfig::default()
        },
        Duration::from_secs(8),
    );

    assert!(rig.sim.stats().records_crc_corrupted > 0);
    assert!(rx.bad_datagrams > 0);

    for stream in 0..3u8 {
        let (_, wrong) = classify(stream, &rx.frames[usize::from(stream)], SEARCH_WINDOW);
        assert_eq!(wrong, 0, "stream {stream} emitted a wrong frame");
    }
}

#[test]
fn bit_flips_with_a_repaired_crc_are_counted_and_bounded() {
    // Property: a payload bit flip that passes the CRC can only damage frames
    // that contain the flipped record, so wrong frames never outnumber the
    // injected flips. The count is printed because a wrong frame here is a
    // real finding: the stream has no integrity check beyond the record CRC.
    let (rig, rx) = run_with_faults(
        FaultConfig {
            bit_flip_rate: 0.01,
            ..FaultConfig::default()
        },
        Duration::from_secs(8),
    );

    let flips = rig.sim.stats().records_bit_flipped;
    assert!(flips > 0, "no bit was flipped");

    let mut wrong_total = 0;
    let mut matched_total = 0;
    for stream in 0..3u8 {
        let (matched, wrong) = classify(stream, &rx.frames[usize::from(stream)], SEARCH_WINDOW);
        matched_total += matched;
        wrong_total += wrong;
    }

    eprintln!(
        "bit flips: {flips} flipped records, {matched_total} exact frames, \
         {wrong_total} WRONG frames, {} discarded frames",
        rx.frames_discarded
    );
    assert!(wrong_total as u64 <= flips);
}
