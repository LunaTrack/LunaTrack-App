//! Small shared helpers: hex, wall clock, randomness and the shutdown signal.

use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use rand::Rng;
use tokio::sync::watch;

/// Receive buffer that holds any UDP datagram.
///
/// Windows fails a receive into a buffer smaller than the datagram, and any host
/// on the network can send one. With this size such a datagram arrives whole and
/// is dropped by the usual checks.
pub(crate) const MAX_DATAGRAM_BYTES: usize = 65_536;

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

/// Limits a kind of repetitive log line to one per interval.
///
/// Each kind is limited on its own. The line that gets through reports how
/// many were swallowed since the previous one, so nothing is lost silently.
pub(crate) struct LogThrottle {
    interval: Duration,
    kinds: HashMap<&'static str, Window>,
}

/// Throttle state of one kind.
struct Window {
    opened: Instant,
    suppressed: u64,
}

impl LogThrottle {
    /// A throttle that lets one line per `interval` and kind through.
    pub(crate) fn new(interval: Duration) -> Self {
        Self {
            interval,
            kinds: HashMap::new(),
        }
    }

    /// Whether a line of `kind` may be logged now. `Some(n)` means yes, with
    /// `n` lines of that kind suppressed since the last one that got through.
    pub(crate) fn allow(&mut self, kind: &'static str) -> Option<u64> {
        self.allow_at(kind, Instant::now())
    }

    /// [`allow`](Self::allow) with an explicit clock, for tests.
    fn allow_at(&mut self, kind: &'static str, now: Instant) -> Option<u64> {
        let Some(window) = self.kinds.get_mut(kind) else {
            self.kinds.insert(
                kind,
                Window {
                    opened: now,
                    suppressed: 0,
                },
            );

            return Some(0);
        };

        // Inside the interval: swallow the line and count it.
        if now.saturating_duration_since(window.opened) < self.interval {
            window.suppressed += 1;

            return None;
        }

        let suppressed = window.suppressed;
        window.opened = now;
        window.suppressed = 0;

        Some(suppressed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn throttle_passes_one_line_per_interval_and_kind() {
        // Property: the first line passes, the rest of the interval is
        // counted, the next interval's line reports the count, and kinds do
        // not affect each other.
        let mut throttle = LogThrottle::new(Duration::from_secs(1));
        let start = Instant::now();

        assert_eq!(throttle.allow_at("crc", start), Some(0));
        assert_eq!(
            throttle.allow_at("crc", start + Duration::from_millis(10)),
            None
        );
        assert_eq!(
            throttle.allow_at("crc", start + Duration::from_millis(900)),
            None
        );
        assert_eq!(
            throttle.allow_at("magic", start + Duration::from_millis(900)),
            Some(0)
        );
        assert_eq!(
            throttle.allow_at("crc", start + Duration::from_millis(1000)),
            Some(2)
        );
        assert_eq!(
            throttle.allow_at("crc", start + Duration::from_millis(1001)),
            None
        );
    }
}
