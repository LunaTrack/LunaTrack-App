//! DEBUG logging of control packets.
//!
//! Every control datagram the client sends or accepts for decoding gets one
//! line: direction, peer, txid, attempt, flags, body length and the message
//! summary from the protocol crate (`Display` of `C2S` and `S2C`). Datagrams
//! that are dropped get a line with the reason. The target is
//! `client::packets`, so `RUST_LOG=client::packets=debug` shows exactly these.
//!
//! The summaries never contain keys, proofs, nonces or trailers.

use std::fmt::Display;
use std::net::SocketAddr;

use protocol::{CONTROL_HEADER_BYTES, Decoded, TRAILER_BYTES, decode_c2s};

/// Logs a datagram that was just sent to `peer`.
///
/// It decodes the datagram again to read the header and message, which is why
/// it does nothing unless DEBUG is enabled.
pub(crate) fn sent(peer: SocketAddr, datagram: &[u8]) {
    if !tracing::enabled!(tracing::Level::DEBUG) {
        return;
    }

    if let Ok(decoded) = decode_c2s(datagram) {
        log("C2S", peer, &decoded, datagram.len());
    }
}

/// Logs a decoded datagram received from `peer`.
pub(crate) fn received<M: Display>(peer: SocketAddr, decoded: &Decoded<M>, datagram_len: usize) {
    log("S2C", peer, decoded, datagram_len);
}

/// Logs a datagram from `peer` that was dropped, and why.
pub(crate) fn dropped(peer: SocketAddr, datagram_len: usize, reason: &'static str) {
    tracing::debug!(peer = %peer, len = datagram_len, "dropped control datagram: {reason}");
}

/// [`dropped`] with a detail, such as the decode error or the expected value.
pub(crate) fn dropped_with(
    peer: SocketAddr,
    datagram_len: usize,
    reason: &'static str,
    detail: impl Display,
) {
    tracing::debug!(
        peer = %peer,
        len = datagram_len,
        "dropped control datagram: {reason} ({detail})"
    );
}

/// The shared line format.
fn log<M: Display>(direction: &str, peer: SocketAddr, decoded: &Decoded<M>, datagram_len: usize) {
    // The trailer is the only variable-size part besides the body.
    let trailer = if decoded.trailer.is_some() {
        TRAILER_BYTES
    } else {
        0
    };
    let body_len = datagram_len.saturating_sub(CONTROL_HEADER_BYTES + trailer);
    let header = &decoded.header;

    tracing::debug!(
        dir = direction,
        peer = %peer,
        txid = header.txid,
        attempt = header.attempt,
        flags = %format_args!("{:#04x}", header.flags),
        body_len,
        "{}",
        decoded.message
    );
}
