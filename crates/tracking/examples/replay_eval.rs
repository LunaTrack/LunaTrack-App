//! Runs an eye model over a recording, as fast as it goes, and prints what it saw:
//! gaze and lid per eye, and how often LEAP's quality gate dropped the gaze, for
//! tuning the lid and gaze stages.
//!
//! ```text
//! cargo run --release -p tracking --example replay_eval -- <recording.ltrec> <model.onnx>
//!     [--kind leap|next] [--full] [--dml]
//!     [--calibration <calibration.json>] [--lid closed,open[,wide]] [--dead-zone 0.25] [--csv <out.csv>]
//! ```
//!
//! Each eye is cropped as it was while recording (the header's crops, then each change),
//! unless `--full` reads the whole frame.
//!
//! With `--calibration`, the model's values also go through the calibration engine as
//! the app runs them, and the mapped gaze, the lid's gaze factor, the lid before and
//! after the clamp, and an estimate of the eye widen are printed too. `--lid` replaces
//! the eyelid range of both sides, so a stale saved range doesn't skew the numbers.

use std::collections::BTreeSet;
use std::fs::{self, File};
use std::io::{BufReader, BufWriter, Write};
use std::path::PathBuf;
use std::time::{Duration, Instant};

use calib::eye::smoothstep;
use calib::{AxisKey, Calibration, Engine, Layout, MapMode, Outputs};
use clap::{Parser, ValueEnum};
use tracking::adapter::{self, CameraValues, Input, ModelKind};
use tracking::frames::{CameraRole, FRAME_PIXELS, Pixels};
use tracking::preprocess::{Crop, apply_crop};
use tracking::recording::{Record, RecordingReader};
use tracking::runtime::{self, ModelSession, Provider, SessionOptions};

/// Share of the closed-to-open span above open that stands in for the wide level when
/// `--lid` gives none. Babble Frame Runtime seeds 15% above open; LEAP measured 19%.
const FALLBACK_WIDE_SHARE: f32 = 0.2;

const SIDES: [&str; 2] = ["left", "right"];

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

    /// Also run the values through the calibration engine with this calibration file.
    #[arg(long)]
    calibration: Option<PathBuf>,

    /// The eyelid's raw closed and open levels, and optionally its wide level, for both
    /// sides, in place of the saved ones. Needs `--calibration`.
    #[arg(long, value_delimiter = ',', requires = "calibration")]
    lid: Option<Vec<f32>>,

    /// Share of the open-to-wide span that gives no widen yet.
    #[arg(long, default_value_t = 0.25, requires = "calibration")]
    dead_zone: f32,

    /// Write one row per eye frame to this CSV file. Needs `--calibration`.
    #[arg(long, requires = "calibration")]
    csv: Option<PathBuf>,
}

/// What one eye gave over the recording.
#[derive(Default)]
struct EyeSeries {
    frames: usize,
    gaze_x: Vec<f32>,
    gaze_y: Vec<f32>,
    lid: Vec<f32>,

    /// Frames whose gaze the quality gate dropped.
    refused: usize,
}

/// What the calibration engine made of one eye over the recording.
#[derive(Default)]
struct EngineSeries {
    gaze_x: Vec<f32>,
    gaze_y: Vec<f32>,
    factor: Vec<f32>,
    lid_value: Vec<f32>,
    lid_final: Vec<f32>,
    widen: Vec<f32>,
}

/// One eye's lid levels in raw units, and the widen estimate's bounds in mapped units.
#[derive(Clone, Copy)]
struct LidLevels {
    closed: f32,
    open: f32,

    /// Where the widen starts and where it is full, as mapped openness (1 is open).
    widen_from: f32,
    widen_full: f32,
}

impl LidLevels {
    fn new(closed: f32, open: f32, wide: Option<f32>, dead_zone: f32) -> Self {
        let span = open - closed;
        let wide = wide.unwrap_or(open + FALLBACK_WIDE_SHARE * span);

        // In mapped units open is 1, so the wide level is its share of the span past 1.
        let widen_full = (wide - closed) / span;

        Self {
            closed,
            open,
            widen_from: 1.0 + dead_zone * (widen_full - 1.0),
            widen_full,
        }
    }

    /// The open level at the eye's gaze, as a share of the open level straight ahead,
    /// read back from the engine's moved sample. `None` where it can't be told.
    fn factor(&self, raw: f32, moved: f32) -> Option<f32> {
        let (moved_off, raw_off) = (moved - self.closed, raw - self.closed);

        // Near the closed level the share is 0/0.
        if moved_off.abs() < 1e-4 || raw_off.abs() < 1e-4 {
            return None;
        }

        Some((raw_off * (self.open - self.closed) / moved_off + self.closed) / self.open)
    }

    /// The widen estimate for the filtered, unclamped mapped openness `value`.
    fn widen(&self, value: f32) -> f32 {
        if self.widen_full <= self.widen_from {
            return 0.0;
        }

        smoothstep(self.widen_from, self.widen_full, value)
    }
}

/// The calibration engine the model's values go through, and what it put out.
struct EngineRun {
    engine: Engine,
    calibration: Calibration,
    levels: [LidLevels; 2],
    series: [EngineSeries; 2],
    csv: Option<BufWriter<File>>,
}

impl EngineRun {
    fn new(
        args: &Args,
        kind: ModelKind,
        cameras: &[u8],
    ) -> Result<Self, Box<dyn std::error::Error>> {
        let path = args.calibration.as_ref().ok_or("no calibration")?;
        let layout = Layout::embedded();
        let mut calibration =
            serde_json::from_str::<Calibration>(&fs::read_to_string(path)?)?.resolve(&layout);

        if let Some(lid) = &args.lid {
            if !(2..=3).contains(&lid.len()) {
                return Err("--lid takes closed,open or closed,open,wide".into());
            }

            let range = [lid[0], lid[1]];
            if range[1] - range[0] < 1e-3 {
                return Err("--lid needs open above closed".into());
            }

            for side in SIDES {
                let side_calib = calibration
                    .items
                    .get_mut("eyelid")
                    .and_then(|item| item.sides.get_mut(side))
                    .ok_or("the calibration has no eyelid side")?;

                // A graph curve caps at 1, which would hide everything above open.
                side_calib.mode = MapMode::Simple;
                if let Some(params) = side_calib.axes.get_mut("openness") {
                    params.range = range;
                }
            }
        }

        let levels = SIDES.map(|side| {
            let range = calibration
                .items
                .get("eyelid")
                .and_then(|item| item.sides.get(side))
                .and_then(|side| side.axes.get("openness"))
                .map_or([0.0, 1.0], |params| params.range);
            let wide = args.lid.as_ref().and_then(|lid| lid.get(2).copied());

            LidLevels::new(range[0], range[1], wide, args.dead_zone)
        });

        let mut engine = Engine::new(&layout);

        // Only the recorded eyes provide axes, so the other eye doesn't count as held at 0.
        let mask: BTreeSet<AxisKey> = adapter::provided(kind)
            .into_iter()
            .filter(|(_, role)| cameras.contains(&(role.index() as u8)))
            .map(|(key, _)| key)
            .collect();
        engine.set_active(Some(&mask));

        let csv = match &args.csv {
            Some(path) => {
                let mut file = BufWriter::new(File::create(path)?);
                writeln!(
                    file,
                    "t_s,side,raw_gaze_x,raw_gaze_y,centered_gaze_x,centered_gaze_y,raw_lid,gaze_x,gaze_y,lid_moved,lid_factor,lid_value,lid_final,widen"
                )?;
                Some(file)
            }
            None => None,
        };

        Ok(Self {
            engine,
            calibration,
            levels,
            series: Default::default(),
            csv,
        })
    }

    /// Feeds one frame's values at time `t` and records the updated eyes.
    fn step(&mut self, t: f64, values: &[CameraValues]) -> std::io::Result<()> {
        for camera in values {
            self.engine.ingest(&camera.frame, t, &self.calibration);
        }

        let outputs = self.engine.tick(t, &self.calibration);

        for camera in values {
            let index = camera.role.index();
            if index > 1 {
                continue;
            }

            self.record(t, index, &outputs)?;
        }

        Ok(())
    }

    fn record(&mut self, t: f64, index: usize, outputs: &Outputs) -> std::io::Result<()> {
        let side = SIDES[index];
        let get = |item: &str, axis: &str| outputs.get(&AxisKey::new(item, side, axis)).copied();
        let (Some(gaze_x), Some(gaze_y), Some(lid)) = (
            get("gaze", "x"),
            get("gaze", "y"),
            get("eyelid", "openness"),
        ) else {
            return Ok(());
        };

        let levels = self.levels[index];
        let factor = levels.factor(lid.raw, lid.centered);
        let widen = levels.widen(lid.value);

        let series = &mut self.series[index];
        series.gaze_x.push(gaze_x.final_value);
        series.gaze_y.push(gaze_y.final_value);
        series.factor.extend(factor);
        series.lid_value.push(lid.value);
        series.lid_final.push(lid.final_value);
        series.widen.push(widen);

        if let Some(csv) = &mut self.csv {
            writeln!(
                csv,
                "{t:.4},{side},{},{},{},{},{},{},{},{},{},{},{},{}",
                gaze_x.raw,
                gaze_y.raw,
                gaze_x.centered,
                gaze_y.centered,
                lid.raw,
                gaze_x.final_value,
                gaze_y.final_value,
                lid.centered,
                factor.map_or(String::new(), |factor| factor.to_string()),
                lid.value,
                lid.final_value,
                widen,
            )?;
        }

        Ok(())
    }

    fn print(&self) {
        for (index, series) in self.series.iter().enumerate() {
            if series.lid_final.is_empty() {
                continue;
            }

            let levels = self.levels[index];
            println!(
                "\n{} eye through the engine: lid closed {:.4}, open {:.4}; widen from {:.3} to {:.3} (mapped)",
                SIDES[index], levels.closed, levels.open, levels.widen_from, levels.widen_full
            );
            print_header();
            print_row("gaze x", &series.gaze_x);
            print_row("gaze y", &series.gaze_y);
            print_row("factor", &series.factor);
            print_row("lid val", &series.lid_value);
            print_row("lid fin", &series.lid_final);
            print_row("widen", &series.widen);
        }
    }
}

/// The value at fraction `at` of the sorted values, by nearest rank.
fn percentile(sorted: &[f32], at: f32) -> f32 {
    let index = ((sorted.len() - 1) as f32 * at).round() as usize;

    sorted[index]
}

fn print_header() {
    println!(
        "  {:<8} {:>8} {:>8} {:>8} {:>8} {:>8} {:>8}",
        "", "p2", "p25", "p50", "p75", "p98", "mean"
    );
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

    let mut engine = match args.calibration {
        Some(_) => Some(EngineRun::new(&args, kind, &reader.header().cameras)?),
        None => None,
    };

    let mut raw: Box<Pixels> = Box::new([0; FRAME_PIXELS]);
    let mut cropped: [Box<Pixels>; 2] = [Box::new([0; FRAME_PIXELS]), Box::new([0; FRAME_PIXELS])];
    let mut seen = [false; 2];
    let mut series = [EyeSeries::default(), EyeSeries::default()];
    let mut out: Vec<CameraValues> = Vec::new();
    let mut run_time = Duration::ZERO;

    while let Some(record) = reader.next_record(&mut raw)? {
        let (stream, t_us) = match record {
            Record::Crop { camera, crop, .. } => {
                if !args.full
                    && let Some(slot) = crops.get_mut(usize::from(camera))
                {
                    *slot = crop;
                }
                continue;
            }
            Record::Frame { stream, t_us } => (usize::from(stream), t_us),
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

            if values.gaze_refused {
                eye.refused += 1;
            }
        }

        // The recorded time, so the filters see the cadence the cameras had.
        if let Some(engine) = &mut engine {
            engine.step(t_us as f64 / 1e6, &out)?;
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
            "\n{name}: {} frames, gaze refused in {} ({:.1}%)",
            eye.frames,
            eye.refused,
            eye.refused as f64 * 100.0 / eye.frames as f64
        );
        print_header();
        print_row("gaze x", &eye.gaze_x);
        print_row("gaze y", &eye.gaze_y);
        print_row("lid", &eye.lid);
    }

    if let Some(engine) = &mut engine {
        if let Some(csv) = &mut engine.csv {
            csv.flush()?;
        }
        engine.print();
    }

    Ok(())
}
