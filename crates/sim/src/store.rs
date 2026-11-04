//! Persistent list of issued session ids.

use std::fs;
use std::path::PathBuf;

use protocol::SessionId;
use serde::{Deserialize, Serialize};

use crate::config::{SimError, secure_fill};

/// Sessions kept before the least recently used one is evicted (the spec
/// requires at least four).
pub const SESSION_CAPACITY: usize = 8;

/// On-disk form: hex session ids, least recently used first, and their PC names.
/// A file from before the names has none, which reads as unknown.
#[derive(Serialize, Deserialize, Default)]
struct StoreFile {
    sessions: Vec<String>,

    #[serde(default)]
    names: Vec<String>,
}

/// One issued session.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StoredSession {
    /// Session id.
    pub id: SessionId,

    /// The name in its last handshake; empty when that is not known.
    pub pc_name: String,
}

/// Sessions the simulator has issued, in least-recently-used order.
///
/// The device key is not stored; `session_key` is re-derived from the key and
/// the id whenever it is needed.
#[derive(Debug)]
pub struct SessionStore {
    path: Option<PathBuf>,

    /// Least recently used first.
    sessions: Vec<StoredSession>,
}

impl SessionStore {
    /// Opens the store. A missing file is an empty store; an unreadable or
    /// malformed file is an error, so a damaged store is never overwritten
    /// silently.
    pub fn open(path: Option<PathBuf>) -> Result<Self, SimError> {
        let mut sessions = Vec::new();

        if let Some(file) = &path {
            let fail = |reason: String| SimError::Store {
                path: file.display().to_string(),
                reason,
            };

            match fs::read(file) {
                Ok(bytes) => {
                    let parsed: StoreFile =
                        serde_json::from_slice(&bytes).map_err(|e| fail(e.to_string()))?;

                    for (index, text) in parsed.sessions.iter().enumerate() {
                        let raw = decode_hex8(text)
                            .ok_or_else(|| fail("session id is not 16 hex digits".into()))?;

                        sessions.push(StoredSession {
                            id: SessionId(raw),
                            pc_name: parsed.names.get(index).cloned().unwrap_or_default(),
                        });
                    }

                    // A hand-edited file may exceed the capacity; keep the newest.
                    let excess = sessions.len().saturating_sub(SESSION_CAPACITY);
                    sessions.drain(..excess);
                }
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(e) => return Err(fail(e.to_string())),
            }
        }

        Ok(Self { path, sessions })
    }

    /// Whether `id` was issued.
    pub fn contains(&self, id: &SessionId) -> bool {
        self.sessions.iter().any(|stored| stored.id == *id)
    }

    /// Number of stored sessions.
    pub fn len(&self) -> usize {
        self.sessions.len()
    }

    /// Whether no session is stored.
    pub fn is_empty(&self) -> bool {
        self.sessions.is_empty()
    }

    /// Issues a new random nonzero session id for the PC named `pc_name`, stores
    /// it and evicts the least recently used one when full.
    ///
    /// The id is valid in memory even when writing the file fails, so it is
    /// always returned; the second element reports the persistence result.
    pub fn issue(&mut self, pc_name: &str) -> (SessionId, std::io::Result<()>) {
        // Draw until the id is nonzero and unused.
        let id = loop {
            let mut raw = [0u8; 8];
            secure_fill(&mut raw);

            let candidate = SessionId(raw);
            if raw != [0u8; 8] && !self.contains(&candidate) {
                break candidate;
            }
        };

        self.sessions.push(StoredSession {
            id,
            pc_name: pc_name.to_owned(),
        });
        if self.sessions.len() > SESSION_CAPACITY {
            self.sessions.remove(0);
        }

        (id, self.save())
    }

    /// The stored sessions, least recently used first.
    pub fn sessions(&self) -> &[StoredSession] {
        &self.sessions
    }

    /// Removes `id`; the flag tells whether it was stored.
    pub fn remove(&mut self, id: &SessionId) -> std::io::Result<bool> {
        let Some(pos) = self.sessions.iter().position(|stored| stored.id == *id) else {
            return Ok(false);
        };
        self.sessions.remove(pos);

        self.save().map(|()| true)
    }

    /// Removes every id except `keep` and returns how many were removed.
    pub fn remove_others(&mut self, keep: &SessionId) -> std::io::Result<usize> {
        let before = self.sessions.len();
        self.sessions.retain(|stored| stored.id == *keep);

        self.save().map(|()| before - self.sessions.len())
    }

    /// Removes every id (a factory reset).
    pub fn clear(&mut self) -> std::io::Result<()> {
        self.sessions.clear();

        self.save()
    }

    /// Marks `id` as most recently used, by the PC named `pc_name`.
    pub fn touch(&mut self, id: &SessionId, pc_name: &str) -> std::io::Result<()> {
        if let Some(pos) = self.sessions.iter().position(|stored| stored.id == *id) {
            let mut stored = self.sessions.remove(pos);

            stored.pc_name = pc_name.to_owned();
            self.sessions.push(stored);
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
            sessions: self
                .sessions
                .iter()
                .map(|stored| encode_hex(&stored.id.0))
                .collect(),
            names: self
                .sessions
                .iter()
                .map(|stored| stored.pc_name.clone())
                .collect(),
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
        let first = store.issue("pc").0;
        let second = store.issue("pc").0;

        store.touch(&first, "pc").unwrap();
        for _ in 0..SESSION_CAPACITY - 1 {
            let _ = store.issue("pc");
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
        let (a, b, c) = (
            store.issue("pc").0,
            store.issue("pc").0,
            store.issue("pc").0,
        );

        assert!(store.remove(&a).unwrap());
        assert!(!store.remove(&a).unwrap());
        assert_eq!(store.remove_others(&c).unwrap(), 1);
        assert!(store.contains(&c) && !store.contains(&b));

        store.clear().unwrap();
        assert!(store.is_empty());
    }

    // Property: a session keeps the name of its last handshake, and a file from
    // before the names loads with every name unknown.
    #[test]
    fn a_session_keeps_the_name_of_its_last_handshake() {
        let dir = std::env::temp_dir().join(format!("sim-store-names-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();

        let path = dir.join("sessions.json");
        let mut store = SessionStore::open(Some(path.clone())).unwrap();
        let (id, saved) = store.issue("first-pc");

        saved.unwrap();
        store.touch(&id, "second-pc").unwrap();
        assert_eq!(
            SessionStore::open(Some(path.clone())).unwrap().sessions()[0].pc_name,
            "second-pc"
        );

        fs::write(
            &path,
            format!(r#"{{"sessions":["{}"]}}"#, encode_hex(&id.0)),
        )
        .unwrap();
        assert_eq!(
            SessionStore::open(Some(path)).unwrap().sessions(),
            [StoredSession {
                id,
                pc_name: String::new()
            }]
        );

        fs::remove_dir_all(&dir).unwrap();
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
