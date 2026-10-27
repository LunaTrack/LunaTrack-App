//! Key derivation. Key bytes never appear in `Debug` output.
//!
//! Spec field names keep the device names (`c5_nonce`, `pc_nonce`).

use core::fmt;

use hmac::{Hmac, KeyInit, Mac};
use sha2::Sha256;

use super::types::{DeviceId, Nonce, SessionId};

pub(crate) type HmacSha256 = Hmac<Sha256>;

/// Shortest and longest accepted device key, in bytes. The key doubles as the
/// WPA2 passphrase of the C5 setup access point, which allows at most 63.
pub const DEVICE_KEY_LEN: core::ops::RangeInclusive<usize> = 16..=63;

/// A device key of unacceptable length.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[error("device key length {0} is outside 16..=63 bytes")]
pub struct KeyError(pub usize);

/// Checks that a device key is 16 to 63 bytes long.
pub fn validate_device_key(key: &[u8]) -> Result<(), KeyError> {
    // Ranges include both ends, so 16 and 63 bytes are accepted.
    if DEVICE_KEY_LEN.contains(&key.len()) {
        Ok(())
    } else {
        Err(KeyError(key.len()))
    }
}

/// Per-pairing key, stored by the PC.
#[derive(Clone)]
pub struct SessionKey([u8; 32]);

/// Per-connection key signing every session packet.
#[derive(Clone)]
pub struct ConnKey([u8; 32]);

/// Per-connection AES-128 key of encrypted data records.
#[derive(Clone)]
pub struct DataKey([u8; 16]);

macro_rules! key_newtype {
    ($name:ident, $len:literal) => {
        impl $name {
            /// Wraps raw key bytes (for example loaded from storage).
            pub fn from_bytes(bytes: [u8; $len]) -> Self {
                Self(bytes)
            }

            /// Raw key bytes.
            pub fn as_bytes(&self) -> &[u8; $len] {
                &self.0
            }
        }

        // Redacted on purpose: key bytes must never reach logs.
        impl fmt::Debug for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                write!(f, concat!(stringify!($name), "(..)"))
            }
        }
    };
}

key_newtype!(SessionKey, 32);
key_newtype!(ConnKey, 32);
key_newtype!(DataKey, 16);

/// Creates an HMAC-SHA256 instance. HMAC accepts keys of any length, so this cannot fail.
pub(crate) fn new_mac(key: &[u8]) -> HmacSha256 {
    // `KeyInit` comes from the `digest` 0.11 re-export in `hmac` 0.13.
    HmacSha256::new_from_slice(key).expect("HMAC accepts keys of any length")
}

/// HMAC-SHA256 over the concatenation of `parts`, keyed by `key`.
fn hmac_parts(key: &[u8], parts: &[&[u8]]) -> [u8; 32] {
    let mut mac = new_mac(key);

    for part in parts {
        mac.update(part);
    }

    mac.finalize().into_bytes().into()
}

/// `session_key = HMAC(key, "FV2SK" || device_id || session_id)`.
pub fn derive_session_key(key: &[u8], device_id: &DeviceId, session_id: &SessionId) -> SessionKey {
    SessionKey(hmac_parts(key, &[b"FV2SK", &device_id.0, &session_id.0]))
}

/// `conn_key = HMAC(session_key, "FV2CK" || c5_nonce || pc_nonce)`.
pub fn derive_conn_key(session_key: &SessionKey, c5_nonce: &Nonce, pc_nonce: &Nonce) -> ConnKey {
    ConnKey(hmac_parts(
        &session_key.0,
        &[b"FV2CK", &c5_nonce.0, &pc_nonce.0],
    ))
}

/// `data_key = HMAC(conn_key, "FV2DK")[:16]`.
pub fn derive_data_key(conn_key: &ConnKey) -> DataKey {
    let full = hmac_parts(&conn_key.0, &[b"FV2DK"]);

    let mut key = [0u8; 16];
    key.copy_from_slice(&full[..16]);
    DataKey(key)
}
