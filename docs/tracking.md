# Tracking runtime

How the app runs tracking models, and what they cost. The plan is in
[real-tracking/PLAN.md](real-tracking/PLAN.md).

## Linking

The app loads ONNX Runtime at run time (`ort` with `load-dynamic`), from two DLLs
beside the executable.

| File | Package | Version |
|---|---|---|
| `onnxruntime.dll` | `Microsoft.ML.OnnxRuntime.DirectML` | 1.24.4 |
| `DirectML.dll` | `Microsoft.AI.DirectML` | 1.15.4 |

- **Why not static:** `ort`'s prebuilt static library (ONNX Runtime 1.31) doesn't link
  on Visual Studio 17.8, because it needs `__std_*` functions from a newer MSVC STL. It
  would tie every builder to a recent Visual Studio, and it's a 360 MB library to link.
- **Why 1.24.4:** it's the newest DirectML package. `ort` is built with `api-24` to match.
- **Fetching:** `crates/tracking/build.rs` downloads both packages from NuGet once, checks
  their pinned SHA-256 hashes, and keeps the DLLs and licence files in
  `target/onnxruntime/`. The first build needs a network connection and about 215 MB of
  download. `cargo clean` removes them.
- **Bundling:** `src-tauri/build.rs` copies them to the git-ignored `src-tauri/runtime/`,
  and `src-tauri/tauri.windows.conf.json` bundles them. `tauri_build` also puts the DLLs
  beside the executable in development builds.
- **Tests and examples** run from cargo's own folders, so they call
  `runtime::set_library_dir` with the `TRACKING_RUNTIME_DIR` value from the build script.
- **Installer size:** the two DLLs add 36 MB on disk, and about 12.5 MiB to the
  18.8 MiB installer.
- **Loading by full path:** Windows has its own `DirectML.dll` and `onnxruntime.dll` in
  System32. `runtime.rs` loads ours by full path, so those are never used.
- **Missing DLLs:** opening a session returns an error. The app doesn't crash.
- **Telemetry:** ONNX Runtime's is turned off when the environment is created.

`cargo run -p tracking --example bench` and `pnpm tauri build` both work with this setup.
`pnpm tauri build --features runtime-selftest --bundles nsis` builds an installer whose
app, started with `LUNATRACK_RUNTIME_SELFTEST=<report file>`, opens a CPU and a DirectML
session, writes the result and exits.

## Model files are checked first

ONNX Runtime has no switch to turn external weights off. A model loaded from memory looks
for them relative to the working directory, and is refused later and only on some graphs.
So `model_check.rs` reads the file first and refuses any tensor stored outside it, including
tensors in subgraphs and functions. Custom operators are refused by ONNX Runtime, because
none are ever registered.

## Timings

Measured with `crates/tracking/examples/bench.rs` on a Ryzen 5 5500X3D and an
RX 6700 XT, idle, on fixed noise: 20 warm-up runs, then 200 timed. These are upstream models,
which aren't in this repo.

### One after another, in milliseconds

| Model | Input | CPU 1 thread p50 / p95 | CPU 2 threads | CPU 4 threads | DirectML p50 / p95 |
|---|---|---|---|---|---|
| Babble `faceModel` | 224 | 17.93 / 20.10 | 10.24 / 11.53 | 7.94 / 9.34 | 1.38 / 6.90 |
| LEAP `pfld-sim`, one eye | 112 | 9.73 / 10.59 | 6.08 / 7.30 | 5.22 / 6.65 | 1.55 / 7.74 |
| NEXT `HYBRID` | 160 | 2.75 / 3.36 | 2.32 / 2.74 | 2.53 / 3.34 | 0.79 / 4.51 |
| NEXT `TINY_SMALL` | 128 | 1.71 / 1.96 | 1.22 / 1.43 | 1.14 / 1.42 | 0.60 / 3.68 |
| NEXT `TINY_MINI` | 96 | 0.63 / 0.86 | 0.50 / 0.63 | 0.58 / 0.82 | 0.60 / 0.90 |
| NEXT `TINY_MICRO` | 64 | 0.34 / 0.53 | 0.31 / 0.43 | 0.37 / 0.57 | 0.42 / 0.83 |
| NEXT `TINY_NANO` | 64 | 0.17 / 0.29 | 0.18 / 0.23 | 0.20 / 0.34 | 0.35 / 0.68 |

### Paced like the cameras, in milliseconds

A run every 40 ms, or 20 ms for LEAP, since it runs twice per frame. The GPU drops its clocks
between runs, so DirectML is several times slower than when it runs back to back. The CPU
barely changes.

| Model | CPU 1 thread p50 / p95 | CPU cores used | DirectML p50 / p95 | CPU cores used |
|---|---|---|---|---|
| Babble `faceModel` with NEXT `HYBRID` alongside | 18.61 / 21.93 | 0.55 for both | 12.53 / 24.01 | 0.02 for both |
| NEXT `HYBRID` with Babble alongside | 3.55 / 4.83 | as above | 6.87 / 16.46 | as above |
| Babble `faceModel` alone | not measured | | 6.05 / 13.00 | 0.01 |
| NEXT `HYBRID` alone | 2.87 / 3.40 | 0.07 | 2.20 / 5.13 | 0.01 |
| LEAP `pfld-sim` alone | 9.86 / 12.21 | 0.48 | 3.53 / 8.66 | 0.02 |

What this means:

- **The GPU's gain is CPU time, not always speed.** NEXT is as fast on one CPU thread. The
  face model and LEAP use about half a core on the CPU, and almost nothing on the GPU.
- **Benchmarks have to be paced.** Back-to-back runs make DirectML look far better than it
  will be in use.
- **More threads help little.** Four threads cost more CPU in total, and do nothing for NEXT.

### DirectML gives the same answers

The first outputs match the CPU's to about 4 or 5 significant digits on the same input. For
example, Babble's first output is 2.91366 on the CPU and 2.91367 on DirectML. Windows' GPU
counters showed the process using the card's 3D engine during a DirectML run.

### No DirectML gate

Two DirectML sessions ran at once with no errors, each from its own thread, and a lock
between them made no clear difference, in milliseconds:

| Babble with NEXT, paced at 40 ms | Babble p50 / p95 / max | NEXT p50 / p95 / max |
|---|---|---|
| No lock | 12.56 / 20.58 / 24.49 | 7.43 / 14.54 / 23.95 |
| No lock, second run | 12.53 / 24.01 / 27.53 | 6.87 / 16.46 / 27.86 |
| Lock | 11.61 / 20.51 / 29.45 | 6.76 / 21.65 / 30.95 |
| Lock, second run | 11.06 / 21.81 / 39.82 | 6.48 / 18.52 / 40.00 |

So the app has no gate. The time includes waiting for the lock. The soak in T8 checks this
over a longer run.
