fn main() {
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
