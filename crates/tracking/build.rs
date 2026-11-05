//! Fetches the ONNX Runtime and DirectML DLLs from NuGet.
//!
//! Each package version is pinned with a SHA-256 hash. The DLLs are kept below
//! the target folder, shared between profiles, and only their folder is passed
//! on: to this crate's tests and examples as `TRACKING_RUNTIME_DIR`, and to the
//! build script of a crate that depends on this one as
//! `DEP_LUNATRACK_ONNXRUNTIME_DIR`, so the app can bundle them.

use std::env;
use std::fs;
use std::io::{Cursor, Read};
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};
use ureq::tls::{RootCerts, TlsConfig, TlsProvider};
use zip::ZipArchive;

/// One NuGet package and the files we take from it.
struct Package {
    id: &'static str,
    version: &'static str,
    sha256: &'static str,
    /// Path in the package, and name in our folder.
    files: &'static [(&'static str, &'static str)],
}

/// The last ONNX Runtime with a DirectML package, and the DirectML it asks for.
const PACKAGES: [Package; 2] = [
    Package {
        id: "microsoft.ml.onnxruntime.directml",
        version: "1.24.4",
        sha256: "57e9f11b73437bef7a309496135d4c1f96b1a8e9ddba60013fa27bfc1d788681",
        files: &[
            ("runtimes/win-x64/native/onnxruntime.dll", "onnxruntime.dll"),
            ("LICENSE", "onnxruntime-LICENSE.txt"),
            ("ThirdPartyNotices.txt", "onnxruntime-ThirdPartyNotices.txt"),
        ],
    },
    Package {
        id: "microsoft.ai.directml",
        version: "1.15.4",
        sha256: "4e7cb7ddce8cf837a7a75dc029209b520ca0101470fcdf275c1f49736a3615b9",
        files: &[
            ("bin/x64-win/DirectML.dll", "DirectML.dll"),
            ("LICENSE.txt", "DirectML-LICENSE.txt"),
            ("ThirdPartyNotices.txt", "DirectML-ThirdPartyNotices.txt"),
        ],
    },
];

/// The DirectML package is about 200 MB, most of it for other platforms.
const DOWNLOAD_LIMIT_BYTES: u64 = 400 * 1024 * 1024;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");

    // There is no such package for other systems, and tracking stays off there.
    let is_windows_x64 = env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows")
        && env::var("CARGO_CFG_TARGET_ARCH").as_deref() == Ok("x86_64");
    if !is_windows_x64 {
        return;
    }

    let dir = runtime_dir();
    for package in &PACKAGES {
        if let Err(message) = fetch(package, &dir) {
            println!("cargo:error=cannot fetch {}: {message}", package.id);
            std::process::exit(1);
        }
    }

    // Deleting the DLLs brings them back on the next build.
    println!(
        "cargo:rerun-if-changed={}",
        dir.join("onnxruntime.dll").display()
    );
    println!("cargo:rustc-env=TRACKING_RUNTIME_DIR={}", dir.display());
    println!("cargo:dir={}", dir.display());
}

/// Where the DLLs live: below the target folder, so `cargo clean` removes them,
/// and outside the profile folders, so debug and release share one download.
fn runtime_dir() -> PathBuf {
    let out_dir = PathBuf::from(env::var_os("OUT_DIR").expect("cargo sets OUT_DIR"));

    // OUT_DIR is `<target>/<profile>/build/...`.
    let target_dir = out_dir
        .ancestors()
        .find(|path| path.file_name().is_some_and(|name| name == "build"))
        .and_then(|build| build.parent()?.parent())
        .unwrap_or(&out_dir);

    let versions: Vec<_> = PACKAGES.iter().map(|package| package.version).collect();

    target_dir.join("onnxruntime").join(versions.join("-"))
}

/// Downloads a package and extracts its files, unless they are already there.
fn fetch(package: &Package, dir: &Path) -> Result<(), String> {
    if package
        .files
        .iter()
        .all(|(_, name)| dir.join(name).exists())
    {
        return Ok(());
    }

    fs::create_dir_all(dir).map_err(|error| error.to_string())?;

    let bytes = download(package)?;

    let hash: String = Sha256::digest(&bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    if hash != package.sha256 {
        return Err(format!("hash is {hash}, expected {}", package.sha256));
    }

    let mut archive = ZipArchive::new(Cursor::new(bytes)).map_err(|error| error.to_string())?;
    for (entry, name) in package.files {
        let mut contents = Vec::new();
        archive
            .by_name(entry)
            .map_err(|error| format!("{entry}: {error}"))?
            .read_to_end(&mut contents)
            .map_err(|error| format!("{entry}: {error}"))?;

        // Through a temporary name, so an interrupted build can't leave half a
        // file that the check above takes for a complete one.
        let temporary = dir.join(format!("{name}.tmp"));
        fs::write(&temporary, &contents).map_err(|error| error.to_string())?;
        fs::rename(&temporary, dir.join(name)).map_err(|error| error.to_string())?;
    }

    Ok(())
}

/// Reads a whole package from NuGet.
fn download(package: &Package) -> Result<Vec<u8>, String> {
    let Package { id, version, .. } = package;
    let url = format!("https://api.nuget.org/v3-flatcontainer/{id}/{version}/{id}.{version}.nupkg");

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
