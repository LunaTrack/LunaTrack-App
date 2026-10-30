//! Persistent list of issued session ids.

use std::fs;
use std::path::PathBuf;

use protocol::SessionId;
use serde::{Deserialize, Serialize};

use crate::config::{SimError, secure_fill};

/// Sessions kept before the least recently used one is evicted (the spec
/// requires at least four).
pub const SESSION_CAPACITY: usize = 8;

/// On-disk form: hex session ids, least recently used first.
#[derive(Serialize, Deserialize, Default)]
struct StoreFile {
    sessions: Vec<String>,
}

/// Session ids the simulator has issued, in least-recently-used order.
///
/// The device key is not stored; `session_key` is re-derived from the key and
/// the id whenever it is needed.
#[derive(Debug)]
pub struct SessionStore {
    path: Option<PathBuf>,

    /// Least recently used first.
    ids: Vec<SessionId>,
}

impl SessionStore {
    /// Opens the store. A missing file is an empty store; an unreadable or
    /// malformed file is an error, so a damaged store is never overwritten
    /// silently.
    pub fn open(path: Option<PathBuf>) -> Result<Self, SimError> {
        let mut ids = Vec::new();

        if let Some(file) = &path {
            let fail = |reason: String| SimError::Store {
                path: file.display().to_string(),
                reason,
            };

            match fs::read(file) {
                Ok(bytes) => {
                    let parsed: StoreFile =
                        serde_json::from_slice(&bytes).map_err(|e| fail(e.to_string()))?;

                    for text in &parsed.sessions {
                        let raw = decode_hex8(text)
                            .ok_or_else(|| fail("session id is not 16 hex digits".into()))?;
                        ids.push(SessionId(raw));
                    }

                    // A hand-edited file may exceed the capacity; keep the newest.
                    let excess = ids.len().saturating_sub(SESSION_CAPACITY);
                    ids.drain(..excess);
                }
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(e) => return Err(fail(e.to_string())),
            }
        }

        Ok(Self { path, ids })
    }

    /// Whether `id` was issued.
    pub fn contains(&self, id: &SessionId) -> bool {
        self.ids.contains(id)
    }

    /// Number of stored sessions.
    pub fn len(&self) -> usize {
        self.ids.len()
    }

    /// Whether no session is stored.
    pub fn is_empty(&self) -> bool {
        self.ids.is_empty()
    }

    /// Issues a new random nonzero session id, stores it and evicts the least
    /// recently used one when full.
    ///
    /// The id is valid in memory even when writing the file fails, so it is
    /// always returned; the second element reports the persistence result.
    pub fn issue(&mut self) -> (SessionId, std::io::Result<()>) {
        // Draw until the id is nonzero and unused.
        let id = loop {
            let mut raw = [0u8; 8];
            secure_fill(&mut raw);

            let candidate = SessionId(raw);
            if raw != [0u8; 8] && !self.contains(&candidate) {
                break candidate;
            }
        };

        self.ids.push(id);
        if self.ids.len() > SESSION_CAPACITY {
            self.ids.remove(0);
        }

        (id, self.save())
    }

    /// The stored ids, least recently used first.
    pub fn ids(&self) -> &[SessionId] {
        &self.ids
    }

    /// Removes `id`; the flag tells whether it was stored.
    pub fn remove(&mut self, id: &SessionId) -> std::io::Result<bool> {
        let Some(pos) = self.ids.iter().position(|stored| stored == id) else {
            return Ok(false);
        };
        self.ids.remove(pos);

        self.save().map(|()| true)
    }

    /// Removes every id except `keep` and returns how many were removed.
    pub fn remove_others(&mut self, keep: &SessionId) -> std::io::Result<usize> {
        let before = self.ids.len();
        self.ids.retain(|stored| stored == keep);

        self.save().map(|()| before - self.ids.len())
    }

    /// Removes every id (a factory reset).
    pub fn clear(&mut self) -> std::io::Result<()> {
        self.ids.clear();

        self.save()
    }

    /// Marks `id` as most recently used.
    pub fn touch(&mut self, id: &SessionId) -> std::io::Result<()> {
        if let Some(pos) = self.ids.iter().position(|stored| stored == id) {
            let stored = self.ids.remove(pos);
            self.ids.push(stored);
        }

        self.save()
    }

    /// Writes the file through a temporary sibling, so a crash cannot leave a
    /// half-written store.
    fn save(&self) -> std::io::Result<()> {
        let Some(path) = &self.path else {
            return Ok(());
        };

        let file = StoreFile {
            sessions: self.ids.iter().map(|id| encode_hex(&id.0)).collect(),
        };
        let json = serde_json::to_vec_pretty(&file).map_err(std::io::Error::other)?;

        let mut temp = path.clone().into_os_string();
        temp.push(".tmp");
        let temp = PathBuf::from(temp);

        fs::write(&temp, json)?;
        fs::rename(&temp, path)
    }
}

/// Lowercase hex of `bytes`.
pub(crate) fn encode_hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Parses exactly 16 hex digits into 8 bytes.
pub(crate) fn decode_hex8(text: &str) -> Option<[u8; 8]> {
    let digits = text.as_bytes();
    if digits.len() != 16 || !digits.iter().all(u8::is_ascii_hexdigit) {
        return None;
    }

    let mut out = [0u8; 8];
    let (pairs, _) = digits.as_chunks::<2>();
    for (byte, pair) in out.iter_mut().zip(pairs) {
        let pair = std::str::from_utf8(pair).ok()?;
        *byte = u8::from_str_radix(pair, 16).ok()?;
    }

    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    // Property: after more than SESSION_CAPACITY issues the oldest id is
    // evicted, and touching an id protects it.
    #[test]
    fn evicts_least_recently_used() {
        let mut store = SessionStore::open(None).unwrap();
        let first = store.issue().0;
        let second = store.issue().0;

        store.touch(&first).unwrap();
        for _ in 0..SESSION_CAPACITY - 1 {
            let _ = store.issue();
        }

        assert!(store.contains(&first));
        assert!(!store.contains(&second));
        assert_eq!(store.len(), SESSION_CAPACITY);
    }

    // Property: removal drops one id or every id but the kept one, and clear
    // empties the store.
    #[test]
    fn removal_keeps_only_what_is_asked() {
        let mut store = SessionStore::open(None).unwrap();
        let (a, b, c) = (store.issue().0, store.issue().0, store.issue().0);

        assert!(store.remove(&a).unwrap());
        assert!(!store.remove(&a).unwrap());
        assert_eq!(store.remove_others(&c).unwrap(), 1);
        assert!(store.contains(&c) && !store.contains(&b));

        store.clear().unwrap();
        assert!(store.is_empty());
    }

    // Property: hex parsing accepts exactly 16 hex digits.
    #[test]
    fn hex_parsing_is_strict() {
        assert_eq!(
            decode_hex8("0102030405060708"),
            Some([1, 2, 3, 4, 5, 6, 7, 8])
        );
        assert_eq!(decode_hex8("01020304050607"), None);
        assert_eq!(decode_hex8("zz02030405060708"), None);
        assert_eq!(decode_hex8("+102030405060708"), None);
    }
}
