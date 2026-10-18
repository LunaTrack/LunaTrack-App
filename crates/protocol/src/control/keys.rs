//! Key derivation. Key bytes never appear in `Debug` output.

use core::fmt;

use hmac::{Hmac, Mac};
use sha2::Sha256;

use super::types::{DeviceId, Nonce, SessionId};

pub(crate) type HmacSha256 = Hmac<Sha256>;

/// Shortest and longest accepted device key, in bytes.
pub const DEVICE_KEY_LEN: core::ops::RangeInclusive<usize> = 16..=64;

/// A device key of unacceptable length.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[error("device key length {0} is outside 16..=64 bytes")]
pub struct KeyError(pub usize);

/// Checks that a device key is 16 to 64 bytes long.
pub fn validate_device_key(key: &[u8]) -> Result<(), KeyError> {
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

macro_rules! key_newtype {
    ($name:ident) => {
        impl $name {
            /// Wraps raw key bytes (for example loaded from storage).
            pub fn from_bytes(bytes: [u8; 32]) -> Self {
                Self(bytes)
            }

            /// Raw key bytes.
            pub fn as_bytes(&self) -> &[u8; 32] {
                &self.0
            }
        }

        impl fmt::Debug for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                write!(f, concat!(stringify!($name), "(..)"))
            }
        }
    };
}

key_newtype!(SessionKey);
key_newtype!(ConnKey);

/// Creates an HMAC-SHA256 instance. HMAC accepts keys of any length, so this cannot fail.
pub(crate) fn new_mac(key: &[u8]) -> HmacSha256 {
    HmacSha256::new_from_slice(key).expect("HMAC accepts keys of any length")
}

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
