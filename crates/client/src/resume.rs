//! Whether capture goes on after the device lost its power during it.
//!
//! Plugging a charger in or out can take the power away for a moment. The
//! device then restarts with capture stopped, although the user still wants
//! it. Switching the device off by hand looks the same to the PC at first, so
//! the time without power decides: a moment is an interruption, and a longer
//! time means that the user switched the device off.
//!
//! The device tells its uptime after the reconnect. Together with the time it
//! was last heard, that gives the time without power, however long the boot,
//! the Wi-Fi and the reconnect took.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use protocol::DeviceId;

/// How often capture goes on by itself within [`RESUME_PERIOD`]. A supply that
/// cannot carry capture would otherwise restart the device for ever.
const MAX_RESUMES: usize = 3;

/// The period [`MAX_RESUMES`] counts in.
const RESUME_PERIOD: Duration = Duration::from_secs(300);

/// What happened to a device that was lost during capture.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum LossCheck {
    /// It was without power for this moment: capture goes on.
    Interrupted(Duration),

    /// It was without power for this long: somebody switched it off.
    SwitchedOff(Duration),

    /// It did not restart; only the connection was lost.
    NotRestarted,

    /// It loses power again and again.
    TooOften,
}

/// A device lost during capture.
#[derive(Clone, Copy, Debug)]
struct Loss {
    device_id: DeviceId,

    /// When the device last answered.
    heard: Instant,
}

/// What the session remembers to let capture go on.
#[derive(Debug, Default)]
pub(crate) struct CaptureResume {
    /// Capture runs and nobody asked to stop it.
    wanted: bool,

    /// When the device last answered on this connection.
    heard: Option<Instant>,

    loss: Option<Loss>,

    /// When capture went on by itself, oldest first.
    resumes: VecDeque<Instant>,
}

impl CaptureResume {
    /// The device answered.
    pub fn heard(&mut self, now: Instant) {
        self.heard = Some(now);
    }

    /// The device started an epoch for this client.
    pub fn capturing(&mut self, now: Instant) {
        self.wanted = true;
        self.heard = Some(now);
    }

    /// Capture is not to go on: the user stopped it or left the device, the
    /// device stopped it, or another PC has the device.
    pub fn cancel(&mut self) {
        self.wanted = false;
        self.loss = None;
    }

    /// The connection to `device_id` was lost.
    ///
    /// Power often goes away twice in a row. A loss nobody decided about yet
    /// therefore stays, and its time counts from the last answer.
    pub fn lost(&mut self, device_id: DeviceId) {
        let wanted = self.wanted || self.loss.is_some();

        self.loss = self
            .heard
            .filter(|_| wanted)
            .map(|heard| Loss { device_id, heard });
        self.wanted = false;
    }

    /// A connection to `device_id` was made, with capture stopped. A loss of
    /// another device is over.
    pub fn connected(&mut self, device_id: DeviceId, now: Instant) {
        self.wanted = false;
        self.heard = Some(now);
        self.loss = self.loss.filter(|loss| loss.device_id == device_id);
    }

    /// Whether the connected device was lost during capture.
    pub fn is_pending(&self) -> bool {
        self.loss.is_some()
    }

    /// Decides about the loss, once: `uptime` is what the device tells now, and
    /// `longest` the longest time without power that counts as a moment.
    ///
    /// The result is up to about 2 s too long, because the uptime comes in
    /// whole seconds and the device is heard once a second.
    pub fn check(
        &mut self,
        uptime: Duration,
        longest: Duration,
        now: Instant,
    ) -> Option<LossCheck> {
        let loss = self.loss.take()?;

        // A device up for longer than it was silent did not restart.
        let Some(off) = now.duration_since(loss.heard).checked_sub(uptime) else {
            return Some(LossCheck::NotRestarted);
        };
        if off > longest {
            return Some(LossCheck::SwitchedOff(off));
        }

        self.resumes
            .retain(|at| now.duration_since(*at) < RESUME_PERIOD);
        if self.resumes.len() >= MAX_RESUMES {
            return Some(LossCheck::TooOften);
        }

        Some(LossCheck::Interrupted(off))
    }

    /// Capture went on by itself.
    pub fn resumed(&mut self, now: Instant) {
        self.resumes.push_back(now);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DEVICE: DeviceId = DeviceId([1; 8]);
    const OTHER: DeviceId = DeviceId([2; 8]);
    const LONGEST: Duration = Duration::from_secs(10);

    fn secs(value: u64) -> Duration {
        Duration::from_secs(value)
    }

    /// Capture that ran until `at`, when the device was last heard, and a
    /// connection to the same device made later.
    fn interrupted(at: Instant) -> CaptureResume {
        let mut resume = CaptureResume::default();
        resume.capturing(at);
        resume.lost(DEVICE);
        resume.connected(DEVICE, at + secs(1));

        resume
    }

    #[test]
    fn the_time_without_power_decides_not_the_time_to_reconnect() {
        // Property: only the time without power counts. A device back after
        // 2 s goes on, even when the reconnect took a minute; one that was off
        // for longer than the limit does not, even when it reconnected fast.
        let start = Instant::now();

        assert_eq!(
            interrupted(start).check(secs(58), LONGEST, start + secs(60)),
            Some(LossCheck::Interrupted(secs(2)))
        );
        assert_eq!(
            interrupted(start).check(secs(5), LONGEST, start + secs(15)),
            Some(LossCheck::Interrupted(secs(10)))
        );
        assert_eq!(
            interrupted(start).check(secs(5), LONGEST, start + secs(16)),
            Some(LossCheck::SwitchedOff(secs(11)))
        );
    }

    #[test]
    fn a_device_that_kept_running_is_not_interrupted() {
        // Property: an uptime that reaches back before the loss means that only
        // the connection was lost.
        let start = Instant::now();

        assert_eq!(
            interrupted(start).check(secs(600), LONGEST, start + secs(6)),
            Some(LossCheck::NotRestarted)
        );
    }

    #[test]
    fn a_loss_is_decided_once() {
        let start = Instant::now();
        let mut resume = interrupted(start);

        assert!(resume.is_pending());
        assert!(resume.check(secs(3), LONGEST, start + secs(5)).is_some());

        assert!(!resume.is_pending());
        assert_eq!(resume.check(secs(3), LONGEST, start + secs(5)), None);
    }

    #[test]
    fn a_second_loss_before_the_decision_keeps_the_wish() {
        // Property: power that goes away again right after the reconnect does
        // not end the wish, and only the second time without power counts.
        let start = Instant::now();
        let mut resume = interrupted(start);
        resume.heard(start + secs(20));
        resume.lost(DEVICE);
        resume.connected(DEVICE, start + secs(28));

        assert_eq!(
            resume.check(secs(7), LONGEST, start + secs(29)),
            Some(LossCheck::Interrupted(secs(2)))
        );
    }

    #[test]
    fn capture_nobody_wants_does_not_go_on() {
        // Property: without capture, after a stop before or after the loss, and
        // on another device there is nothing to go on with.
        let start = Instant::now();

        let mut idle = CaptureResume::default();
        idle.connected(DEVICE, start);
        idle.lost(DEVICE);
        assert!(!idle.is_pending());

        let mut stopped = CaptureResume::default();
        stopped.capturing(start);
        stopped.cancel();
        stopped.lost(DEVICE);
        assert!(!stopped.is_pending());

        let mut stopped_later = interrupted(start);
        stopped_later.cancel();
        assert!(!stopped_later.is_pending());

        let mut elsewhere = CaptureResume::default();
        elsewhere.capturing(start);
        elsewhere.lost(DEVICE);
        elsewhere.connected(OTHER, start + secs(1));
        assert!(!elsewhere.is_pending());
    }

    #[test]
    fn a_device_losing_power_again_and_again_is_left_stopped() {
        // Property: the fourth loss within five minutes does not go on; it does
        // again once the first ones are old enough.
        let start = Instant::now();
        let mut resume = CaptureResume::default();

        let mut lose = |at: Instant| {
            resume.capturing(at);
            resume.lost(DEVICE);
            resume.connected(DEVICE, at + secs(4));

            let check = resume.check(secs(3), LONGEST, at + secs(5));
            if matches!(check, Some(LossCheck::Interrupted(_))) {
                resume.resumed(at + secs(5));
            }

            check
        };

        for round in 0..3 {
            assert_eq!(
                lose(start + secs(20 * round)),
                Some(LossCheck::Interrupted(secs(2)))
            );
        }
        assert_eq!(lose(start + secs(60)), Some(LossCheck::TooOften));

        assert_eq!(
            lose(start + secs(301)),
            Some(LossCheck::Interrupted(secs(2)))
        );
    }
}
