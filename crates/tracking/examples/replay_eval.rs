//! Runs an eye model over a recording, as fast as it goes, and prints what it saw:
//! gaze, lid and the eye aspect ratio per eye, for tuning the lid and gaze stages.
//!
//! ```text
//! cargo run --release -p tracking --example replay_eval -- <recording.ltrec> <model.onnx> [--kind leap|next] [--full] [--dml]
//! ```
//!
//! Each eye is cropped as it was while recording (the header's crops, then each change),
//! unless `--full` reads the whole frame.

use std::fs::{self, File};
use std::io::BufReader;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use calib::AxisKey;
use clap::{Parser, ValueEnum};
use tracking::adapter::{self, CameraValues, EyeLandmarks, Input, ModelKind};
use tracking::frames::{CameraRole, FRAME_PIXELS, Pixels};
use tracking::preprocess::{Crop, apply_crop};
use tracking::recording::{Record, RecordingReader};
use tracking::runtime::{self, ModelSession, Provider, SessionOptions};

#[derive(Clone, Copy, ValueEnum)]
enum KindArg {
    Leap,
    Next,
}

#[derive(Parser)]
struct Args {
    recording: PathBuf,
    model: PathBuf,

    #[arg(long, value_enum, default_value = "leap")]
    kind: KindArg,

    /// Read the whole frame instead of the recorded crops.
    #[arg(long)]
    full: bool,

    /// Run on the GPU.
    #[arg(long)]
    dml: bool,
}

/// What one eye gave over the recording.
#[derive(Default)]
struct EyeSeries {
    frames: usize,
    gaze_x: Vec<f32>,
    gaze_y: Vec<f32>,
    lid: Vec<f32>,
    ear: Vec<f32>,

    /// Frames whose model gave no usable points.
    no_points: usize,
}

/// The eye aspect ratio: the lid gaps between points 1 and 5 and between 2 and 4, over
/// the width between the corners 0 and 3.
fn eye_aspect_ratio(points: &EyeLandmarks) -> Option<f32> {
    let distance =
        |a: usize, b: usize| (points[a][0] - points[b][0]).hypot(points[a][1] - points[b][1]);
    let width = distance(0, 3);

    (width > 1e-4).then(|| (distance(1, 5) + distance(2, 4)) / (2.0 * width))
}

/// The value at fraction `at` of the sorted values, by nearest rank.
fn percentile(sorted: &[f32], at: f32) -> f32 {
    let index = ((sorted.len() - 1) as f32 * at).round() as usize;

    sorted[index]
}

fn print_row(name: &str, values: &[f32]) {
    if values.is_empty() {
        println!("  {name:<8} -");
        return;
    }

    let mut sorted = values.to_vec();
    sorted.sort_by(f32::total_cmp);

    let mean = sorted.iter().sum::<f32>() / sorted.len() as f32;
    let row: Vec<String> = [0.02, 0.25, 0.5, 0.75, 0.98]
        .into_iter()
        .map(|at| format!("{:>8.4}", percentile(&sorted, at)))
        .collect();

    println!("  {name:<8} {} {mean:>8.4}", row.join(" "));
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args = Args::parse();

    // Cargo builds examples into a folder of their own, without the DLLs beside them.
    if let Some(dir) = option_env!("TRACKING_RUNTIME_DIR") {
        runtime::set_library_dir(dir);
    }

    let kind = match args.kind {
        KindArg::Leap => ModelKind::EtvrLeap,
        KindArg::Next => ModelKind::EtvrNext,
    };
    let options = SessionOptions {
        provider: if args.dml {
            Provider::DirectMl
        } else {
            Provider::Cpu
        },
        cpu_threads: 4,
    };
    let mut session = ModelSession::from_memory(&fs::read(&args.model)?, options)?;
    let mut adapter = adapter::create(kind, &session)?;

    let mut reader = RecordingReader::new(BufReader::new(File::open(&args.recording)?))?;
    let mut crops = if args.full {
        [Crop::FULL; 3]
    } else {
        reader.header().crops
    };

    let mut raw: Box<Pixels> = Box::new([0; FRAME_PIXELS]);
    let mut cropped: [Box<Pixels>; 2] = [Box::new([0; FRAME_PIXELS]), Box::new([0; FRAME_PIXELS])];
    let mut seen = [false; 2];
    let mut series = [EyeSeries::default(), EyeSeries::default()];
    let mut out: Vec<CameraValues> = Vec::new();
    let mut run_time = Duration::ZERO;

    while let Some(record) = reader.next_record(&mut raw)? {
        let stream = match record {
            Record::Crop { camera, crop, .. } => {
                if !args.full
                    && let Some(slot) = crops.get_mut(usize::from(camera))
                {
                    *slot = crop;
                }
                continue;
            }
            Record::Frame { stream, .. } => usize::from(stream),
        };

        // Only the eyes: the face camera has no eye model.
        if stream > 1 {
            continue;
        }

        apply_crop(&raw, crops[stream], &mut cropped[stream]);
        seen[stream] = true;

        let mut updated = [false; 3];
        updated[stream] = true;
        let input = Input {
            frames: [
                seen[0].then_some(&*cropped[0]),
                seen[1].then_some(&*cropped[1]),
                None,
            ],
            updated,
        };

        out.clear();
        let started = Instant::now();
        adapter.run(&mut session, &input, &mut out)?;
        run_time += started.elapsed();

        for values in &out {
            let index = values.role.index();
            let side = if values.role == CameraRole::LeftEye {
                "left"
            } else {
                "right"
            };
            let eye = &mut series[index];
            let get = |item: &str, axis: &str| values.frame.get(&AxisKey::new(item, side, axis));

            eye.frames += 1;
            eye.gaze_x.extend(get("gaze", "x"));
            eye.gaze_y.extend(get("gaze", "y"));
            eye.lid.extend(get("eyelid", "openness"));

            match values.landmarks.as_ref().and_then(eye_aspect_ratio) {
                Some(ear) => eye.ear.push(ear),
                None => eye.no_points += 1,
            }
        }
    }

    let runs: usize = series.iter().map(|eye| eye.frames).sum();
    println!(
        "{} runs, {:.2} ms each",
        runs,
        run_time.as_secs_f64() * 1000.0 / runs.max(1) as f64
    );

    for (name, eye) in ["left eye", "right eye"].into_iter().zip(&series) {
        if eye.frames == 0 {
            continue;
        }

        println!(
            "\n{name}: {} frames, no points in {} ({:.1}%)",
            eye.frames,
            eye.no_points,
            eye.no_points as f64 * 100.0 / eye.frames as f64
        );
        println!(
            "  {:<8} {:>8} {:>8} {:>8} {:>8} {:>8} {:>8}",
            "", "p2", "p25", "p50", "p75", "p98", "mean"
        );
        print_row("gaze x", &eye.gaze_x);
        print_row("gaze y", &eye.gaze_y);
        print_row("lid", &eye.lid);
        print_row("EAR", &eye.ear);
    }

    Ok(())
}
