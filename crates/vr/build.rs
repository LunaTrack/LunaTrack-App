//! Fetches Valve's `openvr_api.dll` and its licence from the OpenVR repository.
//!
//! Each file is pinned with a SHA-256 hash. They are kept below the target
//! folder, shared between profiles, and only their folder is passed on: to this
//! crate's tests and examples as `VR_RUNTIME_DIR`, and to the build script of a
//! crate that depends on this one as `DEP_LUNATRACK_OPENVR_DIR`, so the app can
//! bundle them.

use std::env;
use std::fs;
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};
use ureq::tls::{RootCerts, TlsConfig, TlsProvider};

/// The OpenVR release whose interface versions `src/ffi.rs` uses.
const VERSION: &str = "2.15.6";

/// Path in the repository at that tag, name in our folder, and hash.
const FILES: [(&str, &str, &str); 2] = [
    (
        "bin/win64/openvr_api.dll",
        "openvr_api.dll",
        "bab8ac6ef64e68a9ca53315b0014d131088584b2efdfa6db511d67ec03cfcb4a",
    ),
    (
        "LICENSE",
        "openvr-LICENSE.txt",
        "f56ff606104d4ef18e617921a75c73ad73b5a1a1d70c69590c29de16919e04ad",
    ),
];

/// The DLL is under 1 MB.
const DOWNLOAD_LIMIT_BYTES: u64 = 16 * 1024 * 1024;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");

    // The app ships the Windows DLL only, and VR stays off elsewhere.
    let is_windows_x64 = env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows")
        && env::var("CARGO_CFG_TARGET_ARCH").as_deref() == Ok("x86_64");
    if !is_windows_x64 {
        return;
    }

    let dir = runtime_dir();
    for (path, name, sha256) in FILES {
        if let Err(message) = fetch(path, name, sha256, &dir) {
            println!("cargo:error=cannot fetch {path}: {message}");
            std::process::exit(1);
        }
    }

    // Deleting the DLL brings it back on the next build.
    println!(
        "cargo:rerun-if-changed={}",
        dir.join("openvr_api.dll").display()
    );
    println!("cargo:rustc-env=VR_RUNTIME_DIR={}", dir.display());
    println!("cargo:dir={}", dir.display());
}

/// Where the files live: below the target folder, so `cargo clean` removes them,
/// and outside the profile folders, so debug and release share one download.
fn runtime_dir() -> PathBuf {
    let out_dir = PathBuf::from(env::var_os("OUT_DIR").expect("cargo sets OUT_DIR"));

    // OUT_DIR is `<target>/<profile>/build/...`.
    let target_dir = out_dir
        .ancestors()
        .find(|path| path.file_name().is_some_and(|name| name == "build"))
        .and_then(|build| build.parent()?.parent())
        .unwrap_or(&out_dir);

    target_dir.join("openvr").join(VERSION)
}

/// Downloads one file and checks its hash, unless it is already there.
fn fetch(path: &str, name: &str, sha256: &str, dir: &Path) -> Result<(), String> {
    if dir.join(name).exists() {
        return Ok(());
    }

    fs::create_dir_all(dir).map_err(|error| error.to_string())?;

    let bytes = download(path)?;

    let hash: String = Sha256::digest(&bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    if hash != sha256 {
        return Err(format!("hash is {hash}, expected {sha256}"));
    }

    // Through a temporary name, so an interrupted build can't leave half a file
    // that the check above takes for a complete one.
    let temporary = dir.join(format!("{name}.tmp"));
    fs::write(&temporary, &bytes).map_err(|error| error.to_string())?;
    fs::rename(&temporary, dir.join(name)).map_err(|error| error.to_string())
}

/// Reads one file of the tagged release from GitHub.
fn download(path: &str) -> Result<Vec<u8>, String> {
    let url = format!("https://raw.githubusercontent.com/ValveSoftware/openvr/v{VERSION}/{path}");

    // The system's TLS, so the build compiles no second TLS stack.
    let tls = TlsConfig::builder()
        .provider(TlsProvider::NativeTls)
        .root_certs(RootCerts::PlatformVerifier)
        .build();
    let agent = ureq::Agent::config_builder()
        .tls_config(tls)
        .build()
        .new_agent();

    agent
        .get(&url)
        .call()
        .map_err(|error| format!("{url}: {error}"))?
        .into_body()
        .with_config()
        .limit(DOWNLOAD_LIMIT_BYTES)
        .read_to_vec()
        .map_err(|error| format!("{url}: {error}"))
}
