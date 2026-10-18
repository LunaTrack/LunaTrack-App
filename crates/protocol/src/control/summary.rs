//! One-line summaries of control messages, for logs.
//!
//! Both [`C2S`] and [`S2C`] implement `Display` with the type name first and
//! `key=value` pairs after it, for example
//! `HANDSHAKE mode=session session=a1a2..a7a8 device=0102..0708 data_port=50123`.
//! Identifiers are shortened. Secrets never appear: proofs, trailers and
//! nonces are not part of the text, and the keys are not part of the messages
//! at all. Strings that came from the peer are quoted with escapes, so a
//! hostile name cannot forge a log line.

use std::fmt;

use super::codec::{C2S, RequestKind, S2C};
use super::types::HandshakeMode;

impl fmt::Display for C2S {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Probe { device_filter } => {
                // An all-zero filter matches every device.
                if device_filter.0 == [0; 8] {
                    f.write_str("PROBE filter=any")
                } else {
                    write!(f, "PROBE filter={}", device_filter.short())
                }
            }

            Self::Handshake(request) => {
                match request.mode {
                    HandshakeMode::Key => f.write_str("HANDSHAKE mode=key")?,

                    // The session id is only meaningful in session mode.
                    HandshakeMode::Session => write!(
                        f,
                        "HANDSHAKE mode=session session={}",
                        request.session_id.short()
                    )?,
                }

                write!(
                    f,
                    " device={} data_port={} name={:?}",
                    request.device_id.short(),
                    request.data_port,
                    request.pc_name
                )
            }

            Self::Session(request) => {
                let name = match &request.kind {
                    RequestKind::Ping => "PING",
                    RequestKind::Status => "STATUS",
                    RequestKind::Configure(_) => "CONFIGURE",
                    RequestKind::Start => "START",
                    RequestKind::Stop => "STOP",
                    RequestKind::Restart => "RESTART",
                };
                write!(f, "{name} conn={:#010x}", request.conn_id)?;

                // The configuration body is opaque; only its size is shown.
                if let RequestKind::Configure(body) = &request.kind {
                    write!(f, " config_len={}", body.len())?;
                }

                Ok(())
            }
        }
    }
}

impl fmt::Display for S2C {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Discovery {
                device_id,
                active,
                name,
                ..
            } => write!(
                f,
                "DISCOVERY device={} active={active} name={name:?}",
                device_id.short()
            ),

            Self::Handshake(response) if response.accepted => write!(
                f,
                "HANDSHAKE accepted session={} conn={:#010x}",
                response.session_id.short(),
                response.conn_id
            ),

            Self::Handshake(response) => write!(
                f,
                "HANDSHAKE rejected reason={} text={:?}",
                response.reason.name(),
                response.reason_text
            ),

            Self::Pong {
                conn_id,
                capture_state,
                epoch,
            } => write!(
                f,
                "PONG conn={conn_id:#010x} state={capture_state:?} epoch={epoch}"
            ),

            Self::Ack {
                conn_id,
                request_type,
                result,
            } => write!(
                f,
                "ACK req={} conn={conn_id:#010x} result_len={}",
                request_type.name(),
                result.len()
            ),

            Self::EpochStarted {
                conn_id,
                request_type,
                epoch,
            } => write!(
                f,
                "EPOCH_STARTED req={} conn={conn_id:#010x} epoch={epoch}",
                request_type.name()
            ),

            Self::Nack {
                conn_id,
                request_type,
                reason,
                reason_text,
            } => write!(
                f,
                "NACK req={} conn={conn_id:#010x} reason={} text={reason_text:?}",
                request_type.name(),
                reason.name()
            ),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::codec::{HandshakeRequest, HandshakeResponse, SessionRequest};
    use super::super::types::{CaptureState, ControlType, DeviceId, Nonce, ReasonCode, SessionId};
    use super::*;

    const DEVICE: DeviceId = DeviceId([1, 2, 3, 4, 5, 6, 7, 8]);
    const SESSION: SessionId = SessionId([0xa1, 0xa2, 0xa3, 0xa4, 0xa5, 0xa6, 0xa7, 0xa8]);

    fn handshake(mode: HandshakeMode) -> C2S {
        C2S::Handshake(HandshakeRequest {
            mode,
            device_id: DEVICE,
            c5_nonce: Nonce([9; 16]),
            pc_nonce: Nonce([7; 16]),
            session_id: SESSION,
            data_port: 50123,
            pc_name: "lab pc".to_owned(),
        })
    }

    #[test]
    fn c2s_summaries_show_the_fields_that_matter() {
        // Property: each request reads as `TYPE key=value ...` with shortened
        // ids and without any nonce.
        let restart = C2S::Session(SessionRequest {
            conn_id: 0x1122_3344,
            kind: RequestKind::Restart,
        });
        let configure = C2S::Session(SessionRequest {
            conn_id: 1,
            kind: RequestKind::Configure(vec![0; 5]),
        });
        let any = C2S::Probe {
            device_filter: DeviceId::default(),
        };
        let one = C2S::Probe {
            device_filter: DEVICE,
        };

        assert_eq!(
            handshake(HandshakeMode::Session).to_string(),
            "HANDSHAKE mode=session session=a1a2..a7a8 device=0102..0708 data_port=50123 name=\"lab pc\""
        );
        assert_eq!(
            handshake(HandshakeMode::Key).to_string(),
            "HANDSHAKE mode=key device=0102..0708 data_port=50123 name=\"lab pc\""
        );
        assert_eq!(restart.to_string(), "RESTART conn=0x11223344");
        assert_eq!(
            configure.to_string(),
            "CONFIGURE conn=0x00000001 config_len=5"
        );
        assert_eq!(any.to_string(), "PROBE filter=any");
        assert_eq!(one.to_string(), "PROBE filter=0102..0708");
    }

    #[test]
    fn s2c_summaries_show_the_fields_that_matter() {
        // Property: responses name the request they answer and quote peer text
        // with escapes.
        let accepted = S2C::Handshake(HandshakeResponse {
            accepted: true,
            reason: ReasonCode::Ok,
            session_id: SESSION,
            conn_id: 0xdead_beef,
            reason_text: String::new(),
        });
        let rejected = S2C::Handshake(HandshakeResponse {
            accepted: false,
            reason: ReasonCode::BadProof,
            session_id: SessionId::default(),
            conn_id: 0,
            reason_text: "bad\nproof".to_owned(),
        });
        let pong = S2C::Pong {
            conn_id: 0x1122_3344,
            capture_state: CaptureState::Running,
            epoch: 5,
        };
        let nack = S2C::Nack {
            conn_id: 0x1122_3344,
            request_type: ControlType::StartCapture,
            reason: ReasonCode::Busy,
            reason_text: "busy".to_owned(),
        };
        let epoch = S2C::EpochStarted {
            conn_id: 0x1122_3344,
            request_type: ControlType::RestartCapture,
            epoch: 6,
        };
        let ack = S2C::Ack {
            conn_id: 0x1122_3344,
            request_type: ControlType::Status,
            result: vec![0; 5],
        };
        let discovery = S2C::Discovery {
            device_id: DEVICE,
            nonce: Nonce([3; 16]),
            active: false,
            name: "sim".to_owned(),
        };

        assert_eq!(
            accepted.to_string(),
            "HANDSHAKE accepted session=a1a2..a7a8 conn=0xdeadbeef"
        );
        assert_eq!(
            rejected.to_string(),
            "HANDSHAKE rejected reason=BAD_PROOF text=\"bad\\nproof\""
        );
        assert_eq!(
            pong.to_string(),
            "PONG conn=0x11223344 state=Running epoch=5"
        );
        assert_eq!(
            nack.to_string(),
            "NACK req=START conn=0x11223344 reason=BUSY text=\"busy\""
        );
        assert_eq!(
            epoch.to_string(),
            "EPOCH_STARTED req=RESTART conn=0x11223344 epoch=6"
        );
        assert_eq!(
            ack.to_string(),
            "ACK req=STATUS conn=0x11223344 result_len=5"
        );
        assert_eq!(
            discovery.to_string(),
            "DISCOVERY device=0102..0708 active=false name=\"sim\""
        );
    }
}
