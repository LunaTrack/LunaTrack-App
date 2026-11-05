//! Times a model on the CPU or the GPU.
//!
//! ```text
//! cargo run --release -p tracking --example bench -- <model.onnx> [cpu|dml] [threads]
//! ```
//!
//! `--with <other.onnx>` runs a second model at the same time on its own thread,
//! and `--gate` makes the two take turns. `--period-ms 40` paces runs like the
//! cameras do; without it each run starts as soon as the last one ends.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Barrier, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use clap::{Parser, ValueEnum};
use tracking::runtime::{self, ModelSession, Provider, SessionOptions};

const WARM_UP_RUNS: usize = 20;
const TIMED_RUNS: usize = 200;

#[derive(Clone, Copy, ValueEnum)]
enum ProviderArg {
    Cpu,
    Dml,
}

#[derive(Parser)]
struct Args {
    model: PathBuf,

    #[arg(value_enum, default_value = "cpu")]
    provider: ProviderArg,

    #[arg(default_value_t = 1)]
    threads: usize,

    /// A second model to run at the same time.
    #[arg(long)]
    with: Option<PathBuf>,

    /// Serialize the runs of the two models with one lock.
    #[arg(long)]
    gate: bool,

    /// Start a run every this many milliseconds.
    #[arg(long, default_value_t = 0)]
    period_ms: u64,
}

/// Results of one model's timed runs.
struct Report {
    name: String,
    load: Duration,
    runs: Vec<Duration>,
    /// The first outputs of the last run, to compare providers by eye.
    first_outputs: Vec<f32>,
}

/// Fixed noise, so every run and every provider sees the same input.
fn noise(len: usize, scale: f32) -> Vec<f32> {
    let mut state = 0x2545_F491_u32;

    (0..len)
        .map(|_| {
            // xorshift32: no dependency, and the same sequence on every run.
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;

            (state & 0xFF) as f32 / 255.0 * scale
        })
        .collect()
}

/// Opens a model and times it. `start` lines up the timed part of both threads.
fn bench(
    path: &Path,
    options: SessionOptions,
    gate: Option<&Mutex<()>>,
    start: &Barrier,
    period: Duration,
) -> Result<Report, String> {
    let bytes = std::fs::read(path).map_err(|error| format!("{}: {error}", path.display()))?;

    let began = Instant::now();
    let mut session = ModelSession::from_memory(&bytes, options).map_err(|e| e.to_string())?;
    let load = began.elapsed();

    let shape: Vec<usize> = session
        .input()
        .map_err(|e| e.to_string())?
        .shape
        .iter()
        // A dimension the file leaves free is the batch here.
        .map(|&dim| usize::try_from(dim).unwrap_or(1))
        .collect();

    // NEXT takes raw bytes, and the others 0..1.
    let raw = session.metadata("preprocess").map_err(|e| e.to_string())?;
    let scale = if raw.as_deref() == Some("rgb-raw-0-255") {
        255.0
    } else {
        1.0
    };
    let input = noise(shape.iter().product(), scale);

    let mut last_output = Vec::new();
    let mut run = || -> Result<Duration, String> {
        // The clock starts before the lock, because waiting for a turn is a cost of the gate.
        let began = Instant::now();
        let _turn = gate.map(|gate| gate.lock());
        last_output = session.run(&shape, &input).map_err(|e| e.to_string())?;

        Ok(began.elapsed())
    };

    for _ in 0..WARM_UP_RUNS {
        run()?;
    }

    start.wait();

    let mut runs = Vec::with_capacity(TIMED_RUNS);
    let mut next = Instant::now();
    for _ in 0..TIMED_RUNS {
        runs.push(run()?);

        next += period;
        if let Some(wait) = next.checked_duration_since(Instant::now()) {
            thread::sleep(wait);
        }
    }

    let name = path.file_name().map_or_else(
        || path.display().to_string(),
        |name| name.to_string_lossy().into_owned(),
    );

    last_output.truncate(4);

    Ok(Report {
        name,
        load,
        runs,
        first_outputs: last_output,
    })
}

/// CPU time this process has used so far, on all its threads.
#[cfg(windows)]
fn process_cpu_time() -> Duration {
    use windows_sys::Win32::Foundation::FILETIME;
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, GetProcessTimes};

    const ZERO: FILETIME = FILETIME {
        dwLowDateTime: 0,
        dwHighDateTime: 0,
    };
    let (mut created, mut exited, mut kernel, mut user) = (ZERO, ZERO, ZERO, ZERO);

    // SAFETY: the pseudo-handle is always valid, and the pointers are to live locals.
    let ok = unsafe {
        GetProcessTimes(
            GetCurrentProcess(),
            &raw mut created,
            &raw mut exited,
            &raw mut kernel,
            &raw mut user,
        )
    };
    if ok == 0 {
        return Duration::ZERO;
    }

    // FILETIME counts in units of 100 ns.
    let ticks =
        |time: FILETIME| (u64::from(time.dwHighDateTime) << 32) | u64::from(time.dwLowDateTime);

    Duration::from_nanos((ticks(kernel) + ticks(user)) * 100)
}

#[cfg(not(windows))]
fn process_cpu_time() -> Duration {
    Duration::ZERO
}

fn print_report(report: &Report) {
    let mut sorted = report.runs.clone();
    sorted.sort_unstable();

    let at = |fraction: f64| sorted[((sorted.len() - 1) as f64 * fraction) as usize];
    let ms = |time: Duration| time.as_secs_f64() * 1000.0;

    println!(
        "{}: load {:.0} ms, p50 {:.2} ms, p95 {:.2} ms, max {:.2} ms, first outputs {:?}",
        report.name,
        ms(report.load),
        ms(at(0.50)),
        ms(at(0.95)),
        ms(at(1.0)),
        report.first_outputs,
    );
}

fn main() -> Result<(), String> {
    let args = Args::parse();

    // Cargo runs examples from its own folders, so the DLLs aren't beside them.
    if let Some(dir) = option_env!("TRACKING_RUNTIME_DIR") {
        runtime::set_library_dir(dir);
    }

    let options = SessionOptions {
        provider: match args.provider {
            ProviderArg::Cpu => Provider::Cpu,
            ProviderArg::Dml => Provider::DirectMl,
        },
        cpu_threads: args.threads,
    };
    let period = Duration::from_millis(args.period_ms);
    let gate = args.gate.then(|| Arc::new(Mutex::new(())));

    let models: Vec<PathBuf> = std::iter::once(args.model).chain(args.with).collect();
    let start = Arc::new(Barrier::new(models.len() + 1));

    let workers: Vec<_> = models
        .into_iter()
        .map(|model| {
            let (gate, start) = (gate.clone(), Arc::clone(&start));

            thread::spawn(move || bench(&model, options, gate.as_deref(), &start, period))
        })
        .collect();

    // Warm-up is over once every worker reaches the barrier, so CPU and wall
    // time count only the timed runs.
    start.wait();
    let (cpu_began, wall_began) = (process_cpu_time(), Instant::now());

    let mut reports = Vec::new();
    for worker in workers {
        reports.push(worker.join().map_err(|_| "a worker panicked")??);
    }

    let (cpu, wall) = (process_cpu_time() - cpu_began, wall_began.elapsed());

    println!(
        "{}, {} threads, {}, period {} ms",
        options.provider,
        options.cpu_threads,
        if args.gate { "gate on" } else { "gate off" },
        args.period_ms,
    );
    for report in &reports {
        print_report(report);
    }

    let runs: usize = reports.iter().map(|report| report.runs.len()).sum();
    println!(
        "process CPU {:.2} ms per run, {:.0}% of one core",
        cpu.as_secs_f64() * 1000.0 / runs as f64,
        cpu.as_secs_f64() / wall.as_secs_f64() * 100.0,
    );

    Ok(())
}
