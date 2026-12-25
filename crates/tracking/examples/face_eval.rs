//! Runs a face model over a recording, as fast as it goes, and prints the two cheek
//! puffs and the run times, for checking the cheek puff model.
//!
//! ```text
//! cargo run --release -p tracking --example face_eval -- <recording.ltrec> <model.onnx>
//!     [--cheek <model.onnx>] [--dml] [--threads 1] [--csv <out.csv>]
//! ```
//!
//! The face is cropped as it was while recording. With `--cheek`, that second face model
//! runs only while the app would run it, and the times are split by whether it did.

use std::fs::{self, File};
use std::io::{BufReader, BufWriter, Write};
use std::path::PathBuf;
use std::time::Duration;

use calib::AxisKey;
use clap::Parser;
use tracking::adapter::{self, CameraValues, Input, ModelKind};
use tracking::frames::{CameraRole, FRAME_PIXELS, Pixels};
use tracking::preprocess::apply_crop;
use tracking::recording::{Record, RecordingReader};
use tracking::runtime::{self, ModelSession, Provider, SessionOptions};

#[derive(Parser)]
struct Args {
    recording: PathBuf,
    model: PathBuf,

    /// A second face model for puffs of one cheek.
    #[arg(long)]
    cheek: Option<PathBuf>,

    /// Run on the GPU.
    #[arg(long)]
    dml: bool,

    /// Threads of one CPU run.
    #[arg(long, default_value_t = 1)]
    threads: usize,

    /// Write one row per face frame to this CSV file.
    #[arg(long)]
    csv: Option<PathBuf>,
}

/// Prints how many frames took how long inside ONNX Runtime.
fn print_times(name: &str, times: &mut [Duration]) {
    times.sort();

    let Some(last) = times.len().checked_sub(1) else {
        println!("{name:<24} no frames");
        return;
    };
    let ms = |at: usize| times[at].as_secs_f64() * 1000.0;

    println!(
        "{name:<24} {:>5} frames, p50 {:.2} ms, p95 {:.2} ms",
        times.len(),
        ms(last / 2),
        ms(last * 95 / 100)
    );
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args = Args::parse();

    // Cargo builds examples into a folder of their own, without the DLLs beside them.
    if let Some(dir) = option_env!("TRACKING_RUNTIME_DIR") {
        runtime::set_library_dir(dir);
    }

    let options = SessionOptions {
        provider: if args.dml {
            Provider::DirectMl
        } else {
            Provider::Cpu
        },
        cpu_threads: args.threads,
    };
    let mut session = ModelSession::from_memory(&fs::read(&args.model)?, options)?;
    let mut adapter = match &args.cheek {
        Some(path) => adapter::create_face_with_cheek(&session, &fs::read(path)?, options)?,
        None => adapter::create(ModelKind::BabbleFace, &session)?,
    };
    if let Some(error) = adapter.take_cheek_error() {
        return Err(error.into());
    }

    let mut csv = match &args.csv {
        Some(path) => {
            let mut file = BufWriter::new(File::create(path)?);
            writeln!(file, "t_us,left,right,cheek_ran")?;

            Some(file)
        }
        None => None,
    };

    let mut reader = RecordingReader::new(BufReader::new(File::open(&args.recording)?))?;
    let mut crop = reader.header().crops[CameraRole::Face.index()];

    let mut raw: Box<Pixels> = Box::new([0; FRAME_PIXELS]);
    let mut cropped: Box<Pixels> = Box::new([0; FRAME_PIXELS]);
    let mut out: Vec<CameraValues> = Vec::new();
    let mut alone = Vec::new();
    let mut together = Vec::new();
    let mut highest = [f32::NEG_INFINITY; 2];

    while let Some(record) = reader.next_record(&mut raw)? {
        let t_us = match record {
            Record::Crop {
                camera, crop: new, ..
            } => {
                if usize::from(camera) == CameraRole::Face.index() {
                    crop = new;
                }
                continue;
            }
            Record::Frame { stream, t_us } => {
                if usize::from(stream) != CameraRole::Face.index() {
                    continue;
                }

                t_us
            }
        };

        apply_crop(&raw, crop, &mut cropped);

        out.clear();
        session.take_run_time();
        adapter.run(
            &mut session,
            &Input {
                frames: [None, None, Some(&*cropped)],
                updated: [false, false, true],
            },
            &mut out,
        )?;
        if let Some(error) = adapter.take_cheek_error() {
            return Err(error.into());
        }

        let time = session.take_run_time();
        let ran = out.iter().any(|values| values.cheek_ran == Some(true));
        if ran {
            together.push(time);
        } else {
            alone.push(time);
        }

        for values in &out {
            let cheeks = ["left", "right"].map(|side| {
                values
                    .frame
                    .get(&AxisKey::new("cheek_puff", side, "amount"))
                    .unwrap_or(f32::NAN)
            });

            for (highest, cheek) in highest.iter_mut().zip(cheeks) {
                *highest = highest.max(cheek);
            }
            if let Some(file) = &mut csv {
                writeln!(file, "{t_us},{},{},{}", cheeks[0], cheeks[1], u8::from(ran))?;
            }
        }
    }

    print_times("face model alone", &mut alone);
    if args.cheek.is_some() {
        print_times("with the cheek model", &mut together);
    }
    println!(
        "highest cheek puff: left {:.2}, right {:.2}",
        highest[0], highest[1]
    );

    Ok(())
}
