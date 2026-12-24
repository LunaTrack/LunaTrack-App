//! The fetched OpenVR library loads and answers a check that doesn't start SteamVR.

#![cfg(all(windows, target_arch = "x86_64"))]

use vr::{Availability, Image, UPLOADS_PER_CONNECTION, Vr, VrError};

#[test]
fn the_library_loads() {
    // Property: the pinned DLL loads and exports what we call; whether SteamVR is
    // installed depends on the machine, so either answer is fine.
    vr::set_library_dir(env!("VR_RUNTIME_DIR"));

    let availability = vr::availability();

    assert!(
        !matches!(availability, Availability::Unsupported(_)),
        "{availability:?}"
    );
}

/// A 4 px square of one color.
fn square(shade: u8) -> Image {
    Image {
        width: 4,
        height: 4,
        rgba: vec![shade; 4 * 4 * 4],
    }
}

#[test]
#[ignore = "needs SteamVR running; shows nothing in the headset"]
fn a_connection_takes_a_fixed_number_of_uploads() {
    // Property: an unchanged image costs nothing, SteamVR refuses exactly when the count
    // says so, and a new connection starts over.
    vr::set_library_dir(env!("VR_RUNTIME_DIR"));
    let connect = || Vr::connect_if_running().unwrap().expect("SteamVR runs");

    let mut vr = connect();
    for _ in 0..2 * UPLOADS_PER_CONNECTION {
        vr.load_image("test.same", &square(0)).unwrap();
    }
    assert_eq!(vr.uploads_left(), UPLOADS_PER_CONNECTION - 1);

    for shade in 1..UPLOADS_PER_CONNECTION {
        vr.load_image("test.same", &square(shade as u8)).unwrap();
    }
    assert_eq!(vr.uploads_left(), 0);

    let refused = vr.load_image("test.same", &square(0)).unwrap_err();
    assert!(
        matches!(&refused, VrError::Overlay(text) if text.contains("RequestFailed")),
        "{refused}"
    );

    drop(vr);
    connect().load_image("test.same", &square(0)).unwrap();
}
