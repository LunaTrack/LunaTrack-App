/// The ONNX Runtime and DirectML files `tauri.windows.conf.json` bundles.
const RUNTIME_FILES: [&str; 6] = [
    "onnxruntime.dll",
    "DirectML.dll",
    "onnxruntime-LICENSE.txt",
    "onnxruntime-ThirdPartyNotices.txt",
    "DirectML-LICENSE.txt",
    "DirectML-ThirdPartyNotices.txt",
];

/// Copies the files the `tracking` crate fetched to where the config can name them
/// without knowing the profile or the target folder.
fn copy_runtime_files() {
    // Set only on Windows, the one system `tracking` fetches them for.
    let Some(source) = std::env::var_os("DEP_LUNATRACK_ONNXRUNTIME_DIR") else {
        return;
    };
    let (source, destination) = (
        std::path::Path::new(&source),
        std::path::Path::new("runtime"),
    );

    std::fs::create_dir_all(destination).expect("cannot create src-tauri/runtime");

    for name in RUNTIME_FILES {
        let (from, to) = (source.join(name), destination.join(name));

        // Skipped when unchanged, so `tauri dev` has no new file time to react to.
        let size = |path: &std::path::Path| std::fs::metadata(path).map(|data| data.len()).ok();
        if size(&from) != size(&to) {
            std::fs::copy(&from, &to).expect("cannot copy a runtime file");
        }
    }
}

fn main() {
    // Before tauri_build, which checks that bundled files exist.
    copy_runtime_files();

    tauri_build::build();

    // Test executables link the webview stack, which needs Common Controls
    // v6; without a manifest they fail to load (STATUS_ENTRYPOINT_NOT_FOUND).
    // Application binaries get theirs from `tauri_build`. Cargo offers this
    // link argument only for integration tests, hence the `tests/` directory.
    let target_os = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    let target_env = std::env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default();
    let manifest_dir = std::env::var("CARGO_MANIFEST_DIR").unwrap_or_default();
    if target_os == "windows" && target_env == "msvc" {
        println!("cargo:rerun-if-changed=windows-tests.manifest");
        println!("cargo:rustc-link-arg-tests=/MANIFEST:EMBED");
        let manifest = std::path::Path::new(&manifest_dir).join("windows-tests.manifest");
        println!(
            "cargo:rustc-link-arg-tests=/MANIFESTINPUT:{}",
            manifest.display()
        );
    }
}
