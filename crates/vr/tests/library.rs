//! The fetched OpenVR library loads and answers a check that doesn't start SteamVR.

#![cfg(all(windows, target_arch = "x86_64"))]

use vr::Availability;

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
