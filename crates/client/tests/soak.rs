//! Long-running soak: three streams at 30 fps with low random isolated faults.
//!
//! Ignored by default. Run it with
//! `SOAK_SECS=600 cargo test -p client --release --test soak -- --ignored --nocapture`
//! (the duration defaults to 600 s). A line is printed every 10 s and a
//! summary table at the end.

mod common;

use std::time::{Duration, Instant};

use client::StatsView;
use common::*;
use sim::FaultConfig;

const FPS: f32 = 30.0;
const SAMPLE_EVERY: Duration = Duration::from_secs(10);

/// When thread count and memory are first read, once every pool has spun up.
const BASELINE_AT: Duration = Duration::from_secs(5);

/// Soak length from `SOAK_SECS`.
fn soak_duration() -> Duration {
    let secs = std::env::var("SOAK_SECS")
        .ok()
        .and_then(|v| v.parse::<u64>().ok())
        .unwrap_or(600);

    Duration::from_secs(secs.max(BASELINE_AT.as_secs() + 1))
}

/// One periodic reading.
struct Sample {
    at: Duration,
    stats: StatsView,
    metrics: Option<ProcessMetrics>,
    checked: u64,
}

fn print_sample(sample: &Sample) {
    let streams: Vec<String> = sample
        .stats
        .streams
        .iter()
        .map(|s| format!("s{} {}/{}", s.stream, s.frames_decoded, s.frames_discarded))
        .collect();
    let metrics = sample.metrics.map_or_else(
        || "threads ? mem ?".to_owned(),
        |m| format!("threads {} mem {} KiB", m.threads, m.working_set_kib),
    );

    println!(
        "[{:>5.0} s] decoded/discarded {} | restarts {} | checked {} | {metrics}",
        sample.at.as_secs_f32(),
        streams.join(", "),
        sample.stats.control.restarts,
        sample.checked,
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "long-running; set SOAK_SECS and run with --ignored --nocapture"]
async fn soak_with_low_isolated_faults() {
    // Property: for the whole run, isolated faults never cause a restart, every
    // stream keeps decoding nearly every frame, no delivered frame is corrupt,
    // and neither the thread count nor the memory grows.
    let duration = soak_duration();
    let dir = TempDir::new("soak");
    let port = reserve_port();
    let sim = start_sim(port, None, |c| c.fps = Some(FPS));
    let client = start_client(dir.path(), port, sim.control_addr(), |_| {}).await;
    wait_for(Duration::from_secs(8), "the simulator", || {
        sees_sim(&client)
    })
    .await;
    client
        .pair(sim_id(), KEY.to_owned(), false)
        .await
        .expect("pair");
    let frames = client.take_frame_receiver().expect("frame receiver");

    // Bit flips are left out on purpose: with a repaired CRC they can yield
    // wrong frames (docs/sim-crate.md, 8.1). Loss is about 1 % of the frames.
    sim.set_faults(FaultConfig {
        drop_rate: 0.001,
        duplicate_rate: 0.003,
        reorder_rate: 0.003,
        crc_corrupt_rate: 0.001,
        ..FaultConfig::default()
    });
    let epoch = client.start_capture().await.expect("start capture");

    let started = Instant::now();
    let mut next_sample = SAMPLE_EVERY;
    let mut baseline: Option<ProcessMetrics> = None;
    let mut samples: Vec<Sample> = Vec::new();
    let mut checked = 0u64;
    let mut corrupt = 0u64;
    let mut max_drift = 0i64;
    let mut hint = [0i64; 3];

    while started.elapsed() < duration {
        // Check every frame on arrival, so memory does not depend on the run length.
        while let Ok(frame) = frames.try_recv() {
            let stream = usize::from(frame.stream);
            assert_eq!(frame.epoch, epoch);

            // The last known label lag first; a new lag after a discard is searched.
            if !drift_is(&frame, hint[stream]) {
                let limit = i64::try_from(client.stats().streams[stream].frames_discarded)
                    .unwrap_or(i64::MAX);
                match frame_drift(&frame, limit) {
                    Some(k) => {
                        hint[stream] = k;
                        max_drift = max_drift.max(k.abs());
                    }
                    None => corrupt += 1,
                }
            }
            checked += 1;
        }

        let elapsed = started.elapsed();
        if baseline.is_none() && elapsed >= BASELINE_AT {
            baseline = process_metrics();
        }
        if elapsed >= next_sample {
            next_sample += SAMPLE_EVERY;
            let sample = Sample {
                at: elapsed,
                stats: client.stats(),
                metrics: process_metrics(),
                checked,
            };
            print_sample(&sample);
            samples.push(sample);
        }

        tokio::time::sleep(Duration::from_millis(5)).await;
    }

    let elapsed = started.elapsed();
    let stats = client.stats();
    let end = process_metrics();
    let sent = sim.stats();

    println!(
        "\nSoak summary ({:.0} s, {FPS} fps per stream)",
        elapsed.as_secs_f32()
    );
    println!("stream | expected | decoded | share | discarded | chunks lost | duplicates | stale");
    let expected = f64::from(FPS) * elapsed.as_secs_f64();
    for s in &stats.streams {
        println!(
            "{:>6} | {:>8.0} | {:>7} | {:>4.1}% | {:>9} | {:>11} | {:>10} | {:>5}",
            s.stream,
            expected,
            s.frames_decoded,
            100.0 * s.frames_decoded as f64 / expected,
            s.frames_discarded,
            s.chunks_lost,
            s.duplicates,
            s.stale,
        );
    }
    println!(
        "restarts {} | frames checked {checked} | corrupt {corrupt} | largest index lag {max_drift}",
        stats.control.restarts
    );
    println!(
        "faults applied: dropped {} duplicated {} reordered {} crc-corrupted {}",
        sent.records_dropped,
        sent.records_duplicated,
        sent.records_reordered,
        sent.records_crc_corrupted
    );
    match (baseline, end) {
        (Some(b), Some(e)) => println!(
            "threads {} -> {} | working set {} -> {} KiB ({:+} KiB)",
            b.threads,
            e.threads,
            b.working_set_kib,
            e.working_set_kib,
            e.working_set_kib as i64 - b.working_set_kib as i64
        ),
        _ => println!("process metrics unavailable on this platform"),
    }

    assert_eq!(stats.control.restarts, 0, "{:?}", stats.control);
    assert_eq!(corrupt, 0, "corrupt frames were delivered");
    assert!(checked > 0);
    for s in &stats.streams {
        assert!(
            s.frames_decoded as f64 > 0.9 * expected,
            "stream {} decoded {} of about {expected:.0}",
            s.stream,
            s.frames_decoded
        );
    }
    assert!(sent.records_dropped > 0, "the faults were applied");

    if let (Some(b), Some(e)) = (baseline, end) {
        // A little room for the blocking pool of tokio, which grows and shrinks on demand.
        let busiest = samples
            .iter()
            .filter_map(|s| s.metrics)
            .map(|m| m.threads)
            .max()
            .unwrap_or(e.threads);
        assert!(e.threads <= b.threads + 2, "threads grew: {b:?} -> {e:?}");
        assert!(
            busiest <= b.threads + 4,
            "thread peak {busiest}, baseline {b:?}"
        );

        // Frames and datagrams are recycled; growth near this bound is a leak.
        let allowed = (b.working_set_kib / 2).max(32 * 1024);
        assert!(
            e.working_set_kib <= b.working_set_kib + allowed,
            "memory grew: {b:?} -> {e:?}"
        );
    }
}
