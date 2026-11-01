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

use super::bodies::{Configure, DeviceAction, Event};
use super::codec::{C2S, RequestKind, S2C};
use super::types::{DATA_FLAG_ENCRYPTED, HandshakeMode};

/// Writes ` op=SET entries=3` for a configure body.
fn configure(f: &mut fmt::Formatter<'_>, body: &Configure) -> fmt::Result {
    write!(f, " op={} entries={}", body.op.name(), body.entries.len())
}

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
                )?;

                // Plain requests are the common case; only the request for
                // encryption is worth a word.
                if request.encrypt_data {
                    f.write_str(" encrypt")?;
                }
                if request.takeover {
                    f.write_str(" takeover")?;
                }
                Ok(())
            }

            Self::Session(request) => {
                write!(
                    f,
                    "{} conn={:#010x}",
                    request.kind.control_type().name(),
                    request.conn_id
                )?;

                // The tail of each kind in a few words; values stay out.
                match &request.kind {
                    RequestKind::ConfigureCapture(body) | RequestKind::ConfigureDevice(body) => {
                        configure(f, body)
                    }
                    RequestKind::DeviceAction(action) => {
                        write!(f, " action={}", action.name())?;
                        if let DeviceAction::Other { action, .. } = action {
                            write!(f, "({action})")?;
                        }
                        Ok(())
                    }
                    RequestKind::UpdateBegin(update) => write!(
                        f,
                        " bytes={} version={:?}",
                        update.image_bytes, update.version
                    ),
                    RequestKind::LogRead(read) => write!(
                        f,
                        " area={} generation={} offset={}",
                        read.area.name(),
                        read.generation,
                        read.offset
                    ),
                    _ => Ok(()),
                }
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
                "HANDSHAKE accepted session={} conn={:#010x} encrypted={}",
                response.session_id.short(),
                response.conn_id,
                response.data_flags & DATA_FLAG_ENCRYPTED != 0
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
                detail,
                reason_text,
            } => {
                write!(
                    f,
                    "NACK req={} conn={conn_id:#010x} reason={}",
                    request_type.name(),
                    reason.name()
                )?;

                // 0xFF means "no entry"; anything else names the bad entry.
                if *detail != 0xFF {
                    write!(f, " entry={detail}")?;
                }
                write!(f, " text={reason_text:?}")
            }

            Self::Log(line) => {
                write!(
                    f,
                    "LOG conn={:#010x} source={} level={}",
                    line.conn_id,
                    line.source.name(),
                    line.level.name()
                )?;

                // Only a line in parts says which part this is.
                if line.part != 0 {
                    write!(
                        f,
                        " part={}{}",
                        line.part_index(),
                        if line.more_parts() { "+" } else { "" }
                    )?;
                }
                write!(f, " text={:?}", String::from_utf8_lossy(&line.text))
            }

            Self::Event { conn_id, event } => {
                write!(f, "EVENT conn={conn_id:#010x} event={}", event.name())?;
                if let Event::Other { event, .. } = event {
                    write!(f, "({event})")?;
                }
                Ok(())
            }

            Self::LogData { conn_id, chunk } => write!(
                f,
                "LOG_DATA conn={conn_id:#010x} area={} generation={} offset={} bytes={} total={}{}",
                chunk.area.name(),
                chunk.generation,
                chunk.offset,
                chunk.data.len(),
                chunk.total,
                if chunk.end { " end" } else { "" }
            ),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::bodies::{ConfigEntry, ConfigOp, LogLevel, LogLine, LogSource};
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
            encrypt_data: mode == HandshakeMode::Session,
            takeover: false,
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
            kind: RequestKind::ConfigureCapture(Configure {
                op: ConfigOp::Set,
                entries: vec![ConfigEntry::numeric(0x11, 0, 1)],
            }),
        });
        let any = C2S::Probe {
            device_filter: DeviceId::default(),
        };
        let one = C2S::Probe {
            device_filter: DEVICE,
        };

        assert_eq!(
            handshake(HandshakeMode::Session).to_string(),
            "HANDSHAKE mode=session session=a1a2..a7a8 device=0102..0708 data_port=50123 name=\"lab pc\" encrypt"
        );
        assert_eq!(
            handshake(HandshakeMode::Key).to_string(),
            "HANDSHAKE mode=key device=0102..0708 data_port=50123 name=\"lab pc\""
        );
        assert_eq!(restart.to_string(), "RESTART conn=0x11223344");
        assert_eq!(
            configure.to_string(),
            "CONFIGURE conn=0x00000001 op=SET entries=1"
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
            data_flags: DATA_FLAG_ENCRYPTED,
            reason_text: String::new(),
        });
        let rejected = S2C::Handshake(HandshakeResponse {
            accepted: false,
            reason: ReasonCode::BadProof,
            session_id: SessionId::default(),
            conn_id: 0,
            data_flags: 0,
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
            detail: 0xFF,
            reason_text: "busy".to_owned(),
        };
        let invalid = S2C::Nack {
            conn_id: 0x1122_3344,
            request_type: ControlType::ConfigureCapture,
            reason: ReasonCode::InvalidParam,
            detail: 2,
            reason_text: "range".to_owned(),
        };
        let log = S2C::Log(LogLine {
            conn_id: 0x1122_3344,
            source: LogSource::Ag32,
            level: LogLevel::Info,
            dropped: 0,
            uptime_ms: 1,
            part: 0,
            text: b"hi".to_vec(),
        });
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
            "HANDSHAKE accepted session=a1a2..a7a8 conn=0xdeadbeef encrypted=true"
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
            invalid.to_string(),
            "NACK req=CONFIGURE conn=0x11223344 reason=INVALID_PARAM entry=2 text=\"range\""
        );
        assert_eq!(
            log.to_string(),
            "LOG conn=0x11223344 source=AG32 level=info text=\"hi\""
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
