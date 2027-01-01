//! The OSC output end to end: a sender thread, real UDP datagrams on loopback, and a
//! receiver that decodes them. Every wait is bounded, so a failure ends the test.

use std::collections::{BTreeSet, HashMap};
use std::net::UdpSocket;
use std::ops::Deref;
use std::time::{Duration, Instant};

use byteorder::{BigEndian, ByteOrder};
use calib::{AxisKey, AxisOutput, Outputs};
use tracking::axes::{AXES, OscOutput};
use tracking::osc::{Claims, MAX_SEND_HZ, OscSender, OutputSettings};

/// One decoded message: its address and its float.
type Message = (String, f32);

/// A UDP socket on a free loopback port. Each read waits at most 20 ms.
struct Receiver {
    socket: UdpSocket,
}

impl Receiver {
    fn new() -> Self {
        let socket = UdpSocket::bind("127.0.0.1:0").expect("bind the receiver");
        socket
            .set_read_timeout(Some(Duration::from_millis(20)))
            .expect("set the read timeout");

        Self { socket }
    }

    /// The port a sender must target.
    fn port(&self) -> u16 {
        self.socket.local_addr().expect("the local address").port()
    }

    /// The next message, or `None` when none came within the read timeout.
    fn next(&self) -> Option<Message> {
        let mut buffer = [0; 512];
        let len = self.socket.recv(&mut buffer).ok()?;

        decode(&buffer[..len])
    }

    /// Every message that arrives within `span`.
    fn collect(&self, span: Duration) -> Vec<Message> {
        let deadline = Instant::now() + span;
        let mut messages = Vec::new();

        while Instant::now() < deadline {
            messages.extend(self.next());
        }

        messages
    }
}

/// Reads one OSC message holding one float. Returns `None` for anything else.
fn decode(datagram: &[u8]) -> Option<Message> {
    let end = datagram.iter().position(|&byte| byte == 0)?;
    let address = std::str::from_utf8(&datagram[..end]).ok()?.to_owned();

    // The address field ends at the next multiple of four after its NUL.
    let tag = (end + 4) & !3;
    if datagram.get(tag..tag + 4)? != b",f\0\0" {
        return None;
    }

    Some((
        address,
        BigEndian::read_f32(datagram.get(tag + 4..tag + 8)?),
    ))
}

/// The last value of each address in `messages`.
fn last_values(messages: &[Message]) -> HashMap<String, f32> {
    messages
        .iter()
        .map(|(address, value)| (address.clone(), *value))
        .collect()
}

/// Whether `messages` holds `address`.
fn has(messages: &[Message], address: &str) -> bool {
    messages.iter().any(|(sent, _)| sent == address)
}

/// A sender that stops its thread when the test ends, even when the test fails.
struct Running(OscSender);

impl Running {
    fn new() -> Self {
        let sender = OscSender::new();
        sender.spawn().expect("spawn the output thread");

        Self(sender)
    }
}

impl Deref for Running {
    type Target = OscSender;

    fn deref(&self) -> &OscSender {
        &self.0
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        self.0.stop(Duration::from_secs(2));
    }
}

/// Output on, to `port` of loopback, with no prefix.
fn settings_for(port: u16) -> OutputSettings {
    OutputSettings {
        enabled: true,
        port,
        ..OutputSettings::default()
    }
}

/// Outputs with one row per entry: item, side, axis, value and whether it is active.
fn outputs_of(entries: &[(&str, &str, &str, f32, bool)]) -> Outputs {
    Outputs::from_entries(
        entries
            .iter()
            .map(|&(item, side, axis, value, active)| {
                (
                    AxisKey::new(item, side, axis),
                    AxisOutput {
                        final_value: value,
                        active,
                        ..AxisOutput::default()
                    },
                )
            })
            .collect(),
    )
}

/// Outputs for every registry row, all at `value`.
fn all_rows(value: f32, active: bool) -> Outputs {
    Outputs::from_entries(
        AXES.iter()
            .map(|def| {
                (
                    AxisKey::new(def.item, def.side, def.axis),
                    AxisOutput {
                        final_value: value,
                        active,
                        ..AxisOutput::default()
                    },
                )
            })
            .collect(),
    )
}

/// Publishes `outputs` for `span`, collecting what arrives. Stops early once `done`
/// holds for everything collected so far.
fn publish_for(
    sender: &OscSender,
    receiver: &Receiver,
    outputs: &Outputs,
    span: Duration,
    done: impl Fn(&[Message]) -> bool,
) -> Vec<Message> {
    let deadline = Instant::now() + span;
    let mut seen = Vec::new();

    while Instant::now() < deadline {
        sender.publish(outputs);
        seen.extend(receiver.collect(Duration::from_millis(10)));

        if done(&seen) {
            break;
        }
    }

    seen
}

/// Waits up to `span` for the status to satisfy `done`, and returns it.
fn wait_status(
    sender: &OscSender,
    span: Duration,
    done: impl Fn(&tracking::osc::OutputStatus) -> bool,
) -> tracking::osc::OutputStatus {
    let deadline = Instant::now() + span;

    loop {
        let status = sender.status();
        if done(&status) || Instant::now() >= deadline {
            return status;
        }

        std::thread::sleep(Duration::from_millis(10));
    }
}

/// Every address the registry sends: each `Split` gives two.
fn registry_addresses() -> BTreeSet<String> {
    AXES.iter()
        .flat_map(|def| match def.osc {
            OscOutput::Direct(address)
            | OscOutput::Positive(address)
            | OscOutput::Negative(address) => vec![address],
            OscOutput::Split { positive, negative } => vec![positive, negative],
        })
        .map(str::to_owned)
        .collect()
}

// Property: a Direct row sends its value unchanged, a Positive row sends zero for a negative value, a Negative row sends
// only the negative side as an amount, and a Split row sends each direction on its own address.
#[test]
fn each_row_sends_its_values_by_its_kind() {
    let receiver = Receiver::new();
    let sender = Running::new();
    sender.configure(settings_for(receiver.port()));

    // Both directions of jaw_x, one per phase, a Positive row with a negative value,
    // and a lowered and a raised brow.
    let first = outputs_of(&[
        ("gaze", "left", "x", 0.25, true),
        ("gaze", "right", "x", -0.25, true),
        ("jaw_z", "center", "z", -0.5, true),
        ("jaw_x", "center", "x", 0.5, true),
        ("brow", "left", "level", -0.5, true),
        ("brow", "right", "level", 0.5, true),
    ]);
    let wanted = [
        "/LeftEyeBrow",
        "/RightEyeBrow",
        "/LeftEyeX",
        "/RightEyeX",
        "/jawForward",
        "/jawRight",
        "/jawLeft",
    ];
    let seen = publish_for(&sender, &receiver, &first, Duration::from_secs(3), |m| {
        wanted.iter().all(|address| has(m, address))
    });
    let values = last_values(&seen);

    assert_eq!(values["/LeftEyeX"], 0.25);
    assert_eq!(values["/RightEyeX"], -0.25, "Direct keeps the sign");
    assert_eq!(
        values["/jawForward"], 0.0,
        "Positive clips a negative value"
    );
    assert_eq!(values["/jawRight"], 0.5, "+0.5 goes to the right of jaw_x");
    assert_eq!(
        values["/LeftEyeBrow"], 0.5,
        "a lowered brow is sent as a lowering amount"
    );
    assert_eq!(
        values["/RightEyeBrow"], 0.0,
        "a raised brow can't be sent, so it lowers nothing"
    );
    assert_eq!(
        values["/jawLeft"], 0.0,
        "+0.5 leaves the left of jaw_x at zero"
    );

    // The other way round: the left direction now carries the value.
    let second = outputs_of(&[
        ("jaw_z", "center", "z", 0.5, true),
        ("jaw_x", "center", "x", -0.5, true),
    ]);
    let seen = publish_for(&sender, &receiver, &second, Duration::from_secs(3), |m| {
        has(m, "/jawLeft") && has(m, "/jawForward")
    });
    let values = last_values(&seen);

    assert_eq!(values["/jawForward"], 0.5);
    assert_eq!(
        values["/jawRight"], 0.0,
        "-0.5 leaves the right of jaw_x at zero"
    );
    assert_eq!(values["/jawLeft"], 0.5, "-0.5 goes to the left of jaw_x");
}

// Property: every address the registry defines arrives when all its axes are active, and nothing else is sent.
#[test]
fn every_registry_address_arrives_when_all_axes_are_active() {
    let receiver = Receiver::new();
    let sender = Running::new();
    sender.configure(settings_for(receiver.port()));

    let expected = registry_addresses();
    let seen = publish_for(
        &sender,
        &receiver,
        &all_rows(0.1, true),
        Duration::from_secs(3),
        |m| expected.iter().all(|address| has(m, address)),
    );
    let got: BTreeSet<String> = seen.into_iter().map(|(address, _)| address).collect();

    assert_eq!(got, expected);
}

// Property: an inactive axis is not sent, all axes inactive sends nothing, and an axis sends again once it is active.
#[test]
fn inactive_axes_are_not_sent_and_sending_resumes() {
    let receiver = Receiver::new();
    let sender = Running::new();
    sender.configure(settings_for(receiver.port()));

    let mixed = outputs_of(&[
        ("gaze", "left", "x", 0.3, true),
        ("gaze", "left", "y", 0.6, false),
    ]);
    let seen = publish_for(&sender, &receiver, &mixed, Duration::from_secs(3), |m| {
        has(m, "/LeftEyeX")
    });
    let more = publish_for(
        &sender,
        &receiver,
        &mixed,
        Duration::from_millis(300),
        |_| false,
    );

    assert!(has(&seen, "/LeftEyeX"));
    assert!(!has(&seen, "/LeftEyeY"), "an inactive axis was sent");
    assert!(!has(&more, "/LeftEyeY"), "an inactive axis was sent");

    // Drained, so the last round of the phase above doesn't count in the next one.
    receiver.collect(Duration::from_millis(100));

    let none = outputs_of(&[("gaze", "left", "x", 0.3, false)]);
    let silent = publish_for(
        &sender,
        &receiver,
        &none,
        Duration::from_millis(300),
        |_| false,
    );
    assert!(silent.is_empty(), "all inactive still sent {silent:?}");

    let resumed = publish_for(&sender, &receiver, &mixed, Duration::from_secs(3), |m| {
        has(m, "/LeftEyeX")
    });
    assert!(has(&resumed, "/LeftEyeX"), "sending did not resume");
}

// Property: disabled output sends nothing, and enabling it takes effect without a restart.
#[test]
fn disabled_sends_nothing_and_enabling_needs_no_restart() {
    let receiver = Receiver::new();
    let sender = Running::new();
    sender.configure(OutputSettings {
        enabled: false,
        ..settings_for(receiver.port())
    });

    let silent = publish_for(
        &sender,
        &receiver,
        &all_rows(0.1, true),
        Duration::from_millis(300),
        |_| false,
    );
    assert!(silent.is_empty(), "disabled output sent {silent:?}");

    sender.configure(settings_for(receiver.port()));
    let seen = publish_for(
        &sender,
        &receiver,
        &all_rows(0.1, true),
        Duration::from_secs(3),
        |m| has(m, "/LeftEyeX"),
    );

    assert!(has(&seen, "/LeftEyeX"), "enabling did not start sending");
}

// Property: changing the port moves the output to the new receiver, and the old one gets nothing after the change.
#[test]
fn a_port_change_moves_the_output() {
    let first = Receiver::new();
    let second = Receiver::new();
    let sender = Running::new();
    sender.configure(settings_for(first.port()));

    let seen = publish_for(
        &sender,
        &first,
        &all_rows(0.1, true),
        Duration::from_secs(3),
        |m| has(m, "/LeftEyeX"),
    );
    assert!(has(&seen, "/LeftEyeX"));

    sender.configure(settings_for(second.port()));
    first.collect(Duration::from_millis(100));

    let moved = publish_for(
        &sender,
        &second,
        &all_rows(0.1, true),
        Duration::from_secs(3),
        |m| has(m, "/LeftEyeX"),
    );
    assert!(has(&moved, "/LeftEyeX"), "the new port got nothing");

    let stale = publish_for(
        &sender,
        &first,
        &all_rows(0.1, true),
        Duration::from_millis(300),
        |_| false,
    );
    assert!(stale.is_empty(), "the old port still got {stale:?}");
}

// Property: the prefix goes before every address, with no slash lost or doubled.
#[test]
fn the_prefix_is_prepended() {
    let receiver = Receiver::new();
    let sender = Running::new();
    sender.configure(OutputSettings {
        prefix: "/tracking".to_owned(),
        ..settings_for(receiver.port())
    });

    let seen = publish_for(
        &sender,
        &receiver,
        &outputs_of(&[("gaze", "left", "x", 0.3, true)]),
        Duration::from_secs(3),
        |m| has(m, "/tracking/LeftEyeX"),
    );

    assert!(has(&seen, "/tracking/LeftEyeX"));
    assert!(
        !has(&seen, "/LeftEyeX"),
        "the address went out without its prefix"
    );
}

// Property: the output sends at most MAX_SEND_HZ rounds, so a publisher in a tight loop doesn't flood the network.
#[test]
fn rounds_are_rate_limited() {
    let receiver = Receiver::new();
    let sender = Running::new();
    sender.configure(settings_for(receiver.port()));

    // One address, so each round is one datagram of it.
    let outputs = outputs_of(&[("jaw_open", "center", "openness", 0.4, true)]);
    let started = Instant::now();
    while started.elapsed() < Duration::from_millis(500) {
        sender.publish(&outputs);
    }

    let rounds = receiver
        .collect(Duration::from_millis(200))
        .iter()
        .filter(|(address, _)| address == "/jawOpen")
        .count();

    // 0.5 s at MAX_SEND_HZ is 30 rounds; the bound allows for timer slack.
    assert!(
        rounds <= 45,
        "{rounds} rounds in 0.5 s, the limit is {MAX_SEND_HZ} per second"
    );
    assert!(
        rounds >= 15,
        "only {rounds} rounds in 0.5 s, so the output barely sent"
    );
}

// Property: a host that doesn't resolve sets the error, and a host that does clears it.
#[test]
fn a_bad_host_sets_the_error_and_a_good_one_clears_it() {
    let receiver = Receiver::new();
    let sender = Running::new();
    sender.configure(OutputSettings {
        host: "host.invalid".to_owned(),
        ..settings_for(receiver.port())
    });

    let status = wait_status(&sender, Duration::from_secs(5), |s| s.error.is_some());
    assert_eq!(
        status.error.as_deref(),
        Some("can't find the host host.invalid")
    );
    assert!(!status.sending);

    sender.configure(settings_for(receiver.port()));
    let status = wait_status(&sender, Duration::from_secs(5), |s| s.error.is_none());
    assert_eq!(status.error, None);
}

// Property: a receiver that isn't listening is normal and sets no error, because the module is often closed.
#[test]
fn a_closed_receiver_is_not_an_error() {
    let port = Receiver::new().port();
    let sender = Running::new();
    sender.configure(settings_for(port));

    let outputs = all_rows(0.1, true);
    let started = Instant::now();
    while started.elapsed() < Duration::from_millis(300) {
        sender.publish(&outputs);
        std::thread::sleep(Duration::from_millis(5));
    }

    assert_eq!(sender.status().error, None);
}

// Property: stop returns quickly, and nothing is sent after it returns.
#[test]
fn stop_is_quick_and_silences_the_output() {
    let receiver = Receiver::new();
    let sender = Running::new();
    sender.configure(settings_for(receiver.port()));

    let seen = publish_for(
        &sender,
        &receiver,
        &all_rows(0.1, true),
        Duration::from_secs(3),
        |m| has(m, "/LeftEyeX"),
    );
    assert!(has(&seen, "/LeftEyeX"));

    let started = Instant::now();
    assert!(
        sender.stop(Duration::from_secs(2)),
        "stop did not end the thread"
    );
    assert!(started.elapsed() < Duration::from_secs(1), "stop was slow");

    receiver.collect(Duration::from_millis(100));
    let after = publish_for(
        &sender,
        &receiver,
        &all_rows(0.1, true),
        Duration::from_millis(300),
        |_| false,
    );
    assert!(after.is_empty(), "sent after stop: {after:?}");
}

// Property: sending is reported for a second after the last value, and no longer after that.
#[test]
fn sending_goes_false_after_a_second_without_values() {
    let receiver = Receiver::new();
    let sender = Running::new();
    sender.configure(settings_for(receiver.port()));

    let seen = publish_for(
        &sender,
        &receiver,
        &all_rows(0.1, true),
        Duration::from_secs(3),
        |m| has(m, "/LeftEyeX"),
    );
    assert!(has(&seen, "/LeftEyeX"));
    assert!(
        sender.status().sending,
        "values went out, so sending should be true"
    );

    std::thread::sleep(Duration::from_millis(1200));
    assert!(
        !sender.status().sending,
        "still sending a second after the last value"
    );
}

/// Reads the module request: the eyes, then the face. Returns `None` for anything else.
fn decode_request(datagram: &[u8]) -> Option<Claims> {
    let tags = datagram.strip_prefix(b"/vrcft/initialize\0\0\0")?;
    let on = |tag: u8| tag == b'T';

    (tags.len() == 4).then(|| Claims {
        eyes: on(tags[1]),
        face: on(tags[2]),
    })
}

/// Every module request that arrives within `span`.
fn requests(receiver: &Receiver, span: Duration) -> Vec<Claims> {
    let deadline = Instant::now() + span;
    let mut seen = Vec::new();

    while Instant::now() < deadline {
        let mut buffer = [0; 512];

        if let Ok(len) = receiver.socket.recv(&mut buffer) {
            seen.extend(decode_request(&buffer[..len]));
        }
    }

    seen
}

// Property: the module is asked about once a second without any values, a change of the claims is followed, and nothing
// is asked while nothing is claimed or output is off. A request is not reported as sending.
#[test]
fn the_module_is_asked_while_output_is_on() {
    const EYES: Claims = Claims {
        eyes: true,
        face: false,
    };
    const BOTH: Claims = Claims {
        eyes: true,
        face: true,
    };

    let receiver = Receiver::new();
    let sender = Running::new();
    sender.configure(settings_for(receiver.port()));
    assert_eq!(requests(&receiver, Duration::from_millis(200)), []);

    sender.set_claims(EYES);
    let repeated = requests(&receiver, Duration::from_millis(2500));
    assert!(
        (2..=4).contains(&repeated.len()) && repeated.iter().all(|claims| *claims == EYES),
        "2.5 seconds gave {repeated:?}"
    );
    assert!(!sender.status().sending, "a request counted as sending");

    sender.set_claims(BOTH);
    let changed = requests(&receiver, Duration::from_millis(1300));
    assert_eq!(changed.last(), Some(&BOTH));

    sender.configure(OutputSettings {
        enabled: false,
        ..settings_for(receiver.port())
    });
    requests(&receiver, Duration::from_millis(100));
    assert_eq!(requests(&receiver, Duration::from_millis(1300)), []);
}

// Property: a receiver with a prefix is not the Babble module, so it is not asked, and its values still arrive.
#[test]
fn a_receiver_with_a_prefix_is_not_asked() {
    let receiver = Receiver::new();
    let sender = Running::new();
    sender.set_claims(Claims {
        eyes: true,
        face: true,
    });
    sender.configure(OutputSettings {
        prefix: "/tracking".to_owned(),
        ..settings_for(receiver.port())
    });

    assert_eq!(requests(&receiver, Duration::from_millis(1300)), []);

    let seen = publish_for(
        &sender,
        &receiver,
        &all_rows(0.1, true),
        Duration::from_secs(3),
        |m| has(m, "/tracking/LeftEyeX"),
    );
    assert!(has(&seen, "/tracking/LeftEyeX"));
}
