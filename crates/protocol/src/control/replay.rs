//! Transaction-id replay window (64 entries).

/// Outcome of a replay check.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReplayVerdict {
    /// First sighting; the window has been updated.
    New,

    /// Already seen inside the window; replay a cached response if any.
    Duplicate,

    /// Too old or txid 0; discard.
    Drop,
}

/// Sliding window of accepted txids.
///
/// Call [`check`](Self::check) only for datagrams whose trailer has already
/// verified: a successful check mutates the window.
#[derive(Clone, Debug, Default)]
pub struct ReplayWindow {
    highest: u32,

    /// Bit `i` set means txid `highest - i` was seen.
    seen: u64,
}

impl ReplayWindow {
    /// Creates an empty window.
    pub fn new() -> Self {
        Self::default()
    }

    /// Classifies `txid` and records it when new.
    pub fn check(&mut self, txid: u32) -> ReplayVerdict {
        // Txid 0 is reserved and never valid.
        if txid == 0 {
            return ReplayVerdict::Drop;
        }

        // A new highest txid slides the window forward; older bits fall off the end.
        if txid > self.highest {
            let shift = txid - self.highest;
            self.seen = if shift >= 64 { 0 } else { self.seen << shift };
            self.seen |= 1;
            self.highest = txid;
            return ReplayVerdict::New;
        }

        // Otherwise the txid is inside or behind the window.
        let age = self.highest - txid;
        if age >= 64 {
            return ReplayVerdict::Drop;
        }
        let bit = 1u64 << age;

        if self.seen & bit != 0 {
            ReplayVerdict::Duplicate
        } else {
            self.seen |= bit;
            ReplayVerdict::New
        }
    }
}
