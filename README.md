<img src="static/logo/LunaColoredBg.svg" alt="" width="96">

# LunaTrack

[한국어](README.ko.md)

LunaTrack is an open eye and face tracker for VRChat that you build yourself and fit to your headset. Three small cameras watch your eyes and the lower half of your face, and your avatar follows them.

This repository is the PC app. It receives the pictures from the tracker over Wi-Fi, runs the tracking models and sends the result to VRCFaceTracking, which passes it on to your avatar.

| Repository                                                    | What it is                                                          |
| ------------------------------------------------------------- | ------------------------------------------------------------------- |
| **This one**                                                  | PC app: tracking models, calibration, output to VRCFaceTracking     |
| [LunaTrack-HDL](https://github.com/LunaTrack/LunaTrack-HDL)   | Boards, FPGA logic, AG32 firmware, and the protocol all parts share |
| [LunaTrack-C5](https://github.com/LunaTrack/LunaTrack-C5)     | Firmware of the ESP32-C5: Wi-Fi, setup page, updates                |
| [LunaTrack-LEAP](https://github.com/LunaTrack/LunaTrack-LEAP) | The recommended eye model, which the app downloads for you          |

The case is not public yet.

> [!IMPORTANT]
> LunaTrack is a design, not a finished product. It lights up your eyes with infrared LEDs, and nobody has tested or certified the tracker you built. Read the [safety notice](SAFETY.md) before you wear it. A board built exactly from the published schematic must not be worn before its LED circuit is changed.

## What the app does

- Finds the tracker on your network, sets it up and updates its firmware.
- Shows the three cameras, with their crop, brightness and exposure.
- Runs the eye and face models on the processor or the graphics card.
- Calibrates gaze and eyelids with dots in the headset, or by hand.
- Shows the result on an avatar and sends it to VRCFaceTracking over OSC.

On the first start it leads you through all of this, from the tracker's Wi-Fi to the first values in VRCFaceTracking. It speaks English and Korean.

## What you need

- A PC with 64-bit Windows, on the same network as the tracker
- A LunaTrack tracker: [the boards](https://github.com/LunaTrack/LunaTrack-HDL#boards), with [the firmware](https://github.com/LunaTrack/LunaTrack-C5/releases/latest) installed
- SteamVR, for adjusting the cameras and calibrating with the headset on
- [VRCFaceTracking](https://docs.vrcft.io/docs/intro/getting-started) with the Babble module: [how to set it up](docs/guide/vrcfacetracking.md)
- Tracking models, which don't come with the app: [which ones, and where to get them](docs/guide/models.md)

## Install it

1. Download `LunaTrack_<version>_x64-setup.exe` from the [latest release](https://github.com/LunaTrack/LunaTrack-App/releases/latest) and run it.
2. The installer is not signed, so Windows may say that it protected your PC. If you downloaded the file from that page, press **More info** and then **Run anyway**.
3. Start LunaTrack and follow its steps.

The app tells you when there is a newer version. To update, run the new installer; your settings stay.

## Build it

You only have to build the app if you want to change it. Besides Git, this needs

- what [Tauri needs on Windows](https://tauri.app/start/prerequisites/): the Microsoft C++ Build Tools and a recent version of Rust (so far, only nightly was used),
- Node.js 22.12 or newer, and [pnpm](https://pnpm.io/installation), and
- [Git LFS](https://git-lfs.com/), for the avatar of the preview. Without it, only the preview stays empty.

```sh
pnpm install
pnpm tauri build
```

The installer is then in `target/release/bundle/`. The first build downloads about 215 MB for ONNX Runtime, DirectML and OpenVR.

## Work on it

| Command                                              | What it does                                                                                                |
| ---------------------------------------------------- | ----------------------------------------------------------------------------------------------------------- |
| `pnpm tauri dev`                                     | Runs the app and rebuilds it on changes.                                                                    |
| `pnpm tauri:dev:sim`                                 | The same, with a simulated tracker. Start it in **Settings > Developer**, with the developer mode on.       |
| `pnpm dev`                                           | Runs only the interface, at `http://localhost:1420` with made-up data. `?mock=first` shows the first start. |
| `pnpm check`, `pnpm test`                            | Checks the types and runs the tests of the interface.                                                       |
| `cargo clippy --workspace`, `cargo test --workspace` | Checks and tests the Rust code.                                                                             |

| Folder                             | What is in it                            |
| ---------------------------------- | ---------------------------------------- |
| `src/`                             | The interface, in Svelte and TypeScript  |
| `src-tauri/`                       | The app around it, in Rust               |
| `crates/protocol`, `crates/client` | The connection to the tracker            |
| `crates/codec`                     | The decoder of the camera pictures       |
| `crates/tracking`                  | The models                               |
| `crates/calib`                     | Filters and calibration                  |
| `crates/vr`                        | The dots in the headset                  |
| `crates/sim`                       | The simulated tracker                    |
| `spec/`                            | The format of what goes over the network |
| `docs/`                            | How each part works, and why             |

Good places to start in `docs/` are [frontend.md](docs/frontend.md), [design.md](docs/design.md), [app-backend.md](docs/app-backend.md), [tracking.md](docs/tracking.md) and [calibration.md](docs/calibration.md). [AGENTS.md](AGENTS.md) has the rules for code and branches.

## Licence

LunaTrack's PC app is under the [Apache License 2.0](LICENSE). What others made is listed in the app under **Settings > About**, and the notices of every library are in the `licenses` folder where the app is installed.

The tracking models are not part of LunaTrack and have licences of their own, which allow non-commercial use only.
