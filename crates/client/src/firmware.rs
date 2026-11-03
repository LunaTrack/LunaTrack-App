//! Firmware update helpers: the identity of an image file and the TCP
//! transfer that follows an accepted `UPDATE_BEGIN`.

use std::io::ErrorKind;
use std::net::SocketAddr;
use std::time::Duration;

use protocol::UpdateTicket;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::time::timeout;

use crate::error::ClientError;
use crate::util::to_hex;

/// Offset of the version string in an ESP-IDF app image (inside `esp_app_desc_t`).
const VERSION_OFFSET: usize = 48;

/// Length of the version field, NUL-terminated when shorter.
const VERSION_BYTES: usize = 32;

/// Offset of the app ELF SHA-256 in the app description.
const ELF_SHA_OFFSET: usize = 176;

/// Bytes of the ELF SHA-256 that the identity keeps (8 hexadecimal digits).
const ELF_SHA_PREFIX_BYTES: usize = 4;

/// Longest version in an identity: the C5 cuts it so that the dot and the hash
/// fit the 32 bytes of the protocol's field.
const IDENTITY_VERSION_BYTES: usize = 23;

/// First byte of an ESP image.
const IMAGE_MAGIC: u8 = 0xE9;

/// Where the app description starts, and the word it starts with. A bootloader
/// image has the first magic too, but not this.
const APP_DESC_OFFSET: usize = 32;
const APP_DESC_MAGIC: u32 = 0xABCD_5432;

/// The C5 only waits this long for the TCP connection (`UPDATE_BEGIN`).
const CONNECT_WAIT: Duration = Duration::from_secs(10);

/// Upper bound for sending the image. The C5 aborts a stalled transfer after
/// 10 s itself; this only keeps a dead network from blocking the caller.
const SEND_WAIT: Duration = Duration::from_secs(120);

/// How long the C5 may take to verify the image and close the connection.
const CLOSE_WAIT: Duration = Duration::from_secs(30);

/// The C5 identity of an image file: the app description version (32 bytes at
/// offset 48, NUL-terminated) and the first 4 bytes of the app ELF SHA-256 (at
/// offset 176) in lower-case hex, joined by a dot, for example
/// `1.2.0+g1a2b3c4.3fa81c02`. A version longer than 23 bytes is cut, as the C5
/// cuts it.
///
/// This is what the device reports in `DEVICE_INFO` and as the `target` of an
/// update, so the caller can tell that the new image is the one running.
/// `None` if the image is too short or the version is not UTF-8.
pub fn firmware_identity(image: &[u8]) -> Option<String> {
    let field = image.get(VERSION_OFFSET..VERSION_OFFSET + VERSION_BYTES)?;
    let hash = image.get(ELF_SHA_OFFSET..ELF_SHA_OFFSET + ELF_SHA_PREFIX_BYTES)?;

    // A short version is padded with NULs; a full 32-byte one has none.
    let end = field.iter().position(|&b| b == 0).unwrap_or(field.len());
    let version = std::str::from_utf8(&field[..end.min(IDENTITY_VERSION_BYTES)]).ok()?;

    Some(format!("{version}.{}", to_hex(hash)))
}

/// Why a file cannot be a firmware update.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum ImageRefusal {
    /// It is not an ESP-IDF application image.
    #[error(
        "this file is not a C5 application image (use facial_v2.bin, not a bootloader or merged image)"
    )]
    NotAnApp,

    /// The version in it cannot be read.
    #[error("this image has no readable version")]
    NoIdentity,
}

/// Checks that `image` can be an update and returns its C5 identity. The device
/// checks the rest: the partition size and the image's own checksum.
///
/// # Errors
/// Why the file cannot be used.
pub fn inspect_image(image: &[u8]) -> Result<String, ImageRefusal> {
    let app_magic = image
        .get(APP_DESC_OFFSET..APP_DESC_OFFSET + 4)
        .map(|word| u32::from_le_bytes([word[0], word[1], word[2], word[3]]));

    if image.first() != Some(&IMAGE_MAGIC) || app_magic != Some(APP_DESC_MAGIC) {
        return Err(ImageRefusal::NotAnApp);
    }

    firmware_identity(image).ok_or(ImageRefusal::NoIdentity)
}

/// Sends the update token and `image` to the C5 update socket at `addr`, then
/// waits for the C5 to close the connection.
///
/// It does not judge the outcome: the C5 closes the connection after a
/// failure too, and `UPDATE_STATUS` tells which it was.
pub(crate) async fn send_image(
    addr: SocketAddr,
    ticket: &UpdateTicket,
    image: &[u8],
) -> Result<(), ClientError> {
    let io_error = |what: &str, e: std::io::Error| ClientError::Io(format!("update {what}: {e}"));

    let mut stream = timeout(CONNECT_WAIT, TcpStream::connect(addr))
        .await
        .map_err(|_| ClientError::Io("update connect: no TCP connection within 10 s".to_owned()))?
        .map_err(|e| io_error("connect", e))?;

    // The token first, so the C5 can turn a stray connection away early.
    let send = async {
        stream.write_all(&ticket.token).await?;
        stream.write_all(image).await?;

        // Half-close: the C5 sees the end of the image and the PC still reads.
        stream.shutdown().await
    };
    timeout(SEND_WAIT, send)
        .await
        .map_err(|_| ClientError::Io("update send: transfer stalled".to_owned()))?
        .map_err(|e| io_error("send", e))?;

    // The C5 closes once it has verified and stored the image.
    let wait_for_close = async {
        let mut sink = [0u8; 64];

        loop {
            match stream.read(&mut sink).await {
                Ok(0) => return Ok(()),
                Ok(_) => {}

                // An abort is a close too; the failure shows in UPDATE_STATUS.
                Err(e)
                    if matches!(
                        e.kind(),
                        ErrorKind::ConnectionReset | ErrorKind::ConnectionAborted
                    ) =>
                {
                    return Ok(());
                }
                Err(e) => return Err(e),
            }
        }
    };
    timeout(CLOSE_WAIT, wait_for_close)
        .await
        .map_err(|_| {
            ClientError::Io("update close: the device kept the connection open".to_owned())
        })?
        .map_err(|e| io_error("close", e))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An image of `len` bytes with `version` and a known ELF hash prefix.
    fn image(len: usize, version: &[u8]) -> Vec<u8> {
        let mut image = vec![0xEE; len];
        image[VERSION_OFFSET..VERSION_OFFSET + VERSION_BYTES].fill(0);
        image[VERSION_OFFSET..VERSION_OFFSET + version.len()].copy_from_slice(version);
        image[ELF_SHA_OFFSET..ELF_SHA_OFFSET + 4].copy_from_slice(&[0x3f, 0xa8, 0x1c, 0x02]);

        image
    }

    #[test]
    fn identity_joins_version_and_elf_hash_prefix() {
        // Property: NUL-terminated version, a dot, and 8 lower-case hex digits.
        let identity = firmware_identity(&image(512, b"1.2.0+g1a2b3c4"));

        assert_eq!(identity.as_deref(), Some("1.2.0+g1a2b3c4.3fa81c02"));
    }

    #[test]
    fn identity_cuts_a_long_version_as_the_device_does() {
        // Property: a version that fills all 32 bytes has no terminator, and the
        // identity still fits the 32 bytes of the protocol's field.
        let version = [b'v'; VERSION_BYTES];

        let identity = firmware_identity(&image(512, &version)).unwrap();

        assert_eq!(identity, format!("{}.3fa81c02", "v".repeat(23)));
        assert_eq!(identity.len(), 32);
    }

    /// `image` with the marks of an application image.
    fn app_image(version: &[u8]) -> Vec<u8> {
        let mut image = image(512, version);
        image[0] = IMAGE_MAGIC;
        image[APP_DESC_OFFSET..APP_DESC_OFFSET + 4].copy_from_slice(&APP_DESC_MAGIC.to_le_bytes());

        image
    }

    #[test]
    fn inspection_accepts_an_application_image() {
        // Property: an image with both marks yields its identity.
        assert_eq!(
            inspect_image(&app_image(b"1.2.0+g1a2b3c4")).as_deref(),
            Ok("1.2.0+g1a2b3c4.3fa81c02")
        );
    }

    #[test]
    fn inspection_refuses_what_cannot_be_an_update() {
        // Property: no magic, or a bootloader's image magic without the app
        // description's, is refused here; an unreadable version too.
        let mut bootloader = app_image(b"1.0");
        bootloader[APP_DESC_OFFSET] = 0;

        assert_eq!(
            inspect_image(&image(512, b"1.0")),
            Err(ImageRefusal::NotAnApp)
        );
        assert_eq!(inspect_image(&bootloader), Err(ImageRefusal::NotAnApp));
        assert_eq!(inspect_image(&[]), Err(ImageRefusal::NotAnApp));
        assert_eq!(
            inspect_image(&app_image(&[0xFF, 0xFE, b'1'])),
            Err(ImageRefusal::NoIdentity)
        );
    }

    #[test]
    fn identity_rejects_short_or_non_utf8_images() {
        // Property: no identity without the full fields or with a bad version.
        assert_eq!(firmware_identity(&image(512, b"1.0")[..179]), None);
        assert_eq!(firmware_identity(&[]), None);
        assert_eq!(firmware_identity(&image(512, &[0xFF, 0xFE, b'1'])), None);
    }
}
