//! Firmware files as the backend checks them, and the words for an update's refusal.

use std::path::PathBuf;

use client::ClientError;
use facial_v2_pc_lib::config::error_text;
use facial_v2_pc_lib::update::read_firmware;
use protocol::ReasonCode;

/// A file named `name` in the OS temp directory, removed on drop.
struct TempFile(PathBuf);

impl TempFile {
    fn new(name: &str, bytes: &[u8]) -> Self {
        let path = std::env::temp_dir().join(format!("fv2-{}-{name}", std::process::id()));
        std::fs::write(&path, bytes).expect("write");

        Self(path)
    }
}

impl Drop for TempFile {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// The start of an application image with a version and an ELF hash.
fn app_image() -> Vec<u8> {
    let mut image = vec![0u8; 512];
    image[0] = 0xE9;
    image[32..36].copy_from_slice(&0xABCD_5432u32.to_le_bytes());
    image[48..53].copy_from_slice(b"1.2.0");
    image[176..180].copy_from_slice(&[0x3f, 0xa8, 0x1c, 0x02]);

    image
}

#[test]
fn an_application_image_is_described() {
    // Property: the file name carries no directory, and the identity is the
    // one the device will report.
    let file = TempFile::new("good.bin", &app_image());

    let (described, image) = read_firmware(&file.0).expect("usable");

    assert_eq!(described.identity, "1.2.0.3fa81c02");
    assert_eq!(described.bytes, 512);
    assert!(described.name.ends_with("good.bin") && !described.name.contains(['/', '\\']));
    assert_eq!(image.len(), 512);
}

#[test]
fn other_files_are_refused_with_a_reason() {
    // Property: an unusable file never reaches the device.
    let file = TempFile::new("text.bin", b"not firmware");

    assert!(
        read_firmware(&file.0)
            .expect_err("refused")
            .contains("not a firmware update")
    );
}

#[test]
fn a_missing_file_is_a_reason_too() {
    // Property: the failure is reported, not a panic.
    let error = read_firmware(&std::env::temp_dir().join("fv2-no-such-file.bin"));

    assert!(error.expect_err("refused").contains("cannot read"));
}

#[test]
fn the_refusal_of_a_running_update_gets_words() {
    // Property: requests refused during a self-test explain themselves, and the
    // UI text of a refusal is ours, not the device's protocol text.
    let nack = |reason| ClientError::Nack {
        reason,
        detail: 0xFF,
        text: "from the device".to_owned(),
    };

    assert!(error_text(&nack(ReasonCode::UpdateActive)).contains("self-test"));
    assert_eq!(
        error_text(&nack(ReasonCode::Busy)),
        "the device is busy; try again"
    );
}
