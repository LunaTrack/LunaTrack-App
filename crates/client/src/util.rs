//! Small shared helpers: hex, wall clock, randomness and the shutdown signal.

use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{SystemTime, UNIX_EPOCH};

use rand::Rng;
use tokio::sync::watch;

/// Lowercase hex of `bytes`.
pub(crate) fn to_hex(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";

    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        out.push(char::from(DIGITS[usize::from(byte >> 4)]));
        out.push(char::from(DIGITS[usize::from(byte & 0x0f)]));
    }

    out
}

/// Parses exactly `2 * N` hex digits (either case) into `N` bytes.
pub(crate) fn from_hex<const N: usize>(text: &str) -> Option<[u8; N]> {
    let digits = text.as_bytes();
    if digits.len() != N * 2 {
        return None;
    }

    let mut out = [0u8; N];
    for (index, byte) in out.iter_mut().enumerate() {
        let high = char::from(digits[index * 2]).to_digit(16)?;
        let low = char::from(digits[index * 2 + 1]).to_digit(16)?;
        *byte = (high * 16 + low) as u8;
    }

    Some(out)
}

/// Milliseconds since the Unix epoch; 0 if the clock is before it.
pub(crate) fn unix_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

/// `N` bytes from the OS-seeded CSPRNG.
pub(crate) fn random_bytes<const N: usize>() -> [u8; N] {
    let mut out = [0u8; N];
    rand::rng().fill_bytes(&mut out);

    out
}

/// The longest prefix of `text` that fits in `max` bytes and ends on a
/// character boundary.
pub(crate) fn truncate_utf8(text: &str, max: usize) -> &str {
    if text.len() <= max {
        return text;
    }

    let mut end = max;
    while !text.is_char_boundary(end) {
        end -= 1;
    }

    &text[..end]
}

/// Locks a mutex, ignoring poisoning: every guarded value here stays valid
/// after a panic elsewhere.
pub(crate) fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Sender half of the shutdown signal.
pub(crate) struct ShutdownTrigger(watch::Sender<bool>);

impl ShutdownTrigger {
    /// Creates an unset signal and its first listener.
    pub(crate) fn new() -> (Self, Shutdown) {
        let (tx, rx) = watch::channel(false);

        (Self(tx), Shutdown(rx))
    }

    /// Sets the signal for every listener.
    pub(crate) fn fire(&self) {
        self.0.send_replace(true);
    }
}

/// Listener half of the shutdown signal.
#[derive(Clone)]
pub(crate) struct Shutdown(watch::Receiver<bool>);

impl Shutdown {
    /// Resolves once the signal is set (or its sender is gone).
    pub(crate) async fn wait(&mut self) {
        while !*self.0.borrow_and_update() {
            if self.0.changed().await.is_err() {
                return;
            }
        }
    }
}
