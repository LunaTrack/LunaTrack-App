//! Shows the calibration dot grid in SteamVR, one dot at a time, for checking
//! placement by eye: `cargo run -p vr --example dots`.
//!
//! Each dot stays for a second, and the angles each eye sees it under are
//! printed. Closing SteamVR ends the example.

use std::thread::sleep;
use std::time::{Duration, Instant};

use vr::{Angles, Status, Vr};

/// The 13-point grid of the plan: ±25° by ±18° and half of that on the axes.
const GRID: [(f32, f32); 13] = [
    (0.0, 0.0),
    (-25.0, 18.0),
    (0.0, 18.0),
    (25.0, 18.0),
    (-25.0, 0.0),
    (25.0, 0.0),
    (-25.0, -18.0),
    (0.0, -18.0),
    (25.0, -18.0),
    (-12.5, 0.0),
    (12.5, 0.0),
    (0.0, 9.0),
    (0.0, -9.0),
];

fn main() -> Result<(), vr::VrError> {
    vr::set_library_dir(env!("VR_RUNTIME_DIR"));
    println!("{:?}", vr::availability());

    let mut vr = Vr::connect()?;
    println!("eyes at {:?}", vr.eye_positions());

    loop {
        for (yaw, pitch) in GRID {
            let at = Angles::new(yaw, pitch);
            let [left, right] = vr.eye_angles(at);

            vr.show_dot("target", at, 1.5, [255, 210, 60])?;
            println!("{at:?}: left eye {left:?}, right eye {right:?}");

            let until = Instant::now() + Duration::from_secs(1);
            while Instant::now() < until {
                if vr.poll() == Status::Quit {
                    println!("SteamVR is closing");
                    return Ok(());
                }
                sleep(Duration::from_millis(50));
            }
        }
    }
}
