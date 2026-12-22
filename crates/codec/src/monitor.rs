//! Sustained-loss detection with injected time.

/// Width of one time bucket of the sliding window, in milliseconds.
///
/// The window is kept as counts per bucket, so memory is bounded and recording
/// an event is O(1). The window edge is therefore accurate to one bucket.
const BUCKET_MS: u64 = 100;

/// Upper bound on the number of buckets, which caps the window at about 7 minutes.
const MAX_BUCKETS: u64 = 4096;

/// Thresholds for requesting a capture restart.
#[derive(Clone, Copy, Debug)]
pub struct LossPolicy {
    /// Length of the sliding window over which frames and chunks are counted,
    /// in milliseconds. It is kept in 100 ms buckets, so it is rounded up to a
    /// whole number of them (at least one, at most 4096).
    pub window_ms: u64,

    /// Restart when the discarded fraction of the window's frames exceeds this.
    pub max_discard_ratio: f32,

    /// The frame ratio is not judged while the window holds fewer frames than
    /// this.
    pub min_frames: u32,

    /// Restart when the lost fraction of the window's chunks exceeds this.
    pub max_chunk_loss_ratio: f32,

    /// The chunk ratio is not judged while the window holds fewer chunks than
    /// this.
    pub min_chunks: u32,

    /// Restart when a stream decodes no frame for this long, in milliseconds.
    pub stall_ms: u64,
}

impl Default for LossPolicy {
    fn default() -> Self {
        Self {
            window_ms: 2000,
            max_discard_ratio: 0.30,
            min_frames: 10,
            max_chunk_loss_ratio: 0.10,
            min_chunks: 100,
            stall_ms: 1000,
        }
    }
}

/// Why the monitor asks for a capture restart.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum RestartReason {
    /// Too many frames were discarded inside the window.
    LossRate {
        /// Offending stream.
        stream: u8,

        /// Frames discarded inside the window.
        discarded: u32,

        /// Frames decoded or discarded inside the window.
        total: u32,
    },

    /// Too many chunks were lost inside the window.
    ///
    /// This catches steady loss that the frame ratio underrates, such as a
    /// little loss in every frame.
    ChunkLoss {
        /// Offending stream.
        stream: u8,

        /// Chunks lost inside the window.
        lost: u32,

        /// Chunks received or lost inside the window.
        total: u32,
    },

    /// A stream produced no decoded frame for the stall interval.
    Stall {
        /// Offending stream.
        stream: u8,

        /// How long the stream has been silent, in milliseconds.
        since_ms: u64,
    },
}

/// Counts of one time bucket.
#[derive(Clone, Copy, Debug)]
struct Bucket {
    /// Time of the bucket in units of [`BUCKET_MS`], or [`Bucket::EMPTY_INDEX`].
    index: u64,

    decoded: u32,
    discarded: u32,
    received: u32,
    lost: u32,
}

impl Bucket {
    /// Marks a bucket that holds nothing yet.
    const EMPTY_INDEX: u64 = u64::MAX;

    /// A bucket that holds nothing.
    const EMPTY: Self = Self::at(Self::EMPTY_INDEX);

    /// A zeroed bucket for time `index`.
    const fn at(index: u64) -> Self {
        Self {
            index,
            decoded: 0,
            discarded: 0,
            received: 0,
            lost: 0,
        }
    }
}

/// Sums of the buckets inside the window.
#[derive(Clone, Copy, Debug, Default)]
struct WindowSums {
    decoded: u32,
    discarded: u32,
    received: u32,
    lost: u32,
}

/// Watches the decode outcomes of one stream and decides when to restart.
///
/// Pure: the caller supplies timestamps (milliseconds from any monotonic
/// origin) and acts on the returned [`RestartReason`]. One monitor per stream
/// lets each stream live on its own worker.
#[derive(Debug)]
pub struct StreamLossMonitor {
    stream: u8,
    policy: LossPolicy,
    running: bool,

    /// Ring of buckets; the bucket for time index `i` lives in slot `i % len`.
    buckets: Vec<Bucket>,

    /// Latest time seen by a recording call or a check, where the window ends.
    latest_ms: u64,

    /// Time of the last decoded frame, or of the epoch start.
    last_progress_ms: u64,
}

impl StreamLossMonitor {
    /// Creates a stopped monitor for `stream`; call [`start`](Self::start) to
    /// arm it. The stream id only labels the [`RestartReason`]s.
    pub fn new(stream: u8, policy: LossPolicy) -> Self {
        let slots = policy.window_ms.div_ceil(BUCKET_MS).clamp(1, MAX_BUCKETS);

        Self {
            stream,
            policy,
            running: false,
            buckets: vec![Bucket::EMPTY; slots as usize],
            latest_ms: 0,
            last_progress_ms: 0,
        }
    }

    /// An epoch started at `now_ms`: clears history and starts the stall clock.
    pub fn start(&mut self, now_ms: u64) {
        self.running = true;
        self.buckets.fill(Bucket::EMPTY);
        self.latest_ms = now_ms;
        self.last_progress_ms = now_ms;
    }

    /// Starts over inside a running epoch; a stopped monitor stays stopped.
    pub fn rearm(&mut self, now_ms: u64) {
        if self.running {
            self.start(now_ms);
        }
    }

    /// Capture is not running: no restart is requested until the next `start`.
    pub fn stop(&mut self) {
        self.running = false;
    }

    /// Records a decoded frame.
    pub fn frames_decoded(&mut self, now_ms: u64) {
        self.last_progress_ms = now_ms;

        if let Some(bucket) = self.bucket_for(now_ms) {
            bucket.decoded = bucket.decoded.saturating_add(1);
        }
    }

    /// Records `count` discarded frames. Discards are not progress.
    pub fn frames_discarded(&mut self, count: u32, now_ms: u64) {
        if let Some(bucket) = self.bucket_for(now_ms) {
            bucket.discarded = bucket.discarded.saturating_add(count);
        }
    }

    /// Records `count` chunks that arrived.
    pub fn chunks_received(&mut self, count: u32, now_ms: u64) {
        if let Some(bucket) = self.bucket_for(now_ms) {
            bucket.received = bucket.received.saturating_add(count);
        }
    }

    /// Records `count` chunks that were declared lost.
    pub fn chunks_lost(&mut self, count: u32, now_ms: u64) {
        if let Some(bucket) = self.bucket_for(now_ms) {
            bucket.lost = bucket.lost.saturating_add(count);
        }
    }

    /// Returns the violation of the policy at `now_ms`, if any.
    ///
    /// The frame ratio is judged first, then the chunk ratio, then the stall.
    pub fn check(&mut self, now_ms: u64) -> Option<RestartReason> {
        if !self.running {
            return None;
        }

        // Checking advances the window, so the reads below agree with it.
        self.latest_ms = self.latest_ms.max(now_ms);
        let sums = self.sums(self.latest_ms);

        // Frame ratio: only judged once the window holds enough frames.
        let frames = sums.decoded.saturating_add(sums.discarded);

        if frames >= self.policy.min_frames.max(1)
            && sums.discarded as f32 / frames as f32 > self.policy.max_discard_ratio
        {
            return Some(RestartReason::LossRate {
                stream: self.stream,
                discarded: sums.discarded,
                total: frames,
            });
        }

        // Chunk ratio: catches loss spread thinly over many frames.
        let chunks = sums.received.saturating_add(sums.lost);

        if chunks >= self.policy.min_chunks.max(1)
            && sums.lost as f32 / chunks as f32 > self.policy.max_chunk_loss_ratio
        {
            return Some(RestartReason::ChunkLoss {
                stream: self.stream,
                lost: sums.lost,
                total: chunks,
            });
        }

        // Stall: no decoded frame since the last one (or the epoch start).
        let silent_ms = now_ms.saturating_sub(self.last_progress_ms);

        if silent_ms >= self.policy.stall_ms {
            return Some(RestartReason::Stall {
                stream: self.stream,
                since_ms: silent_ms,
            });
        }

        None
    }

    /// Returns (decoded, discarded) frame counts inside the window.
    ///
    /// The window ends at the latest time passed to a recording call or a
    /// check, so it does not move while the monitor is only being read.
    pub fn window_counts(&self) -> (u32, u32) {
        let sums = self.sums(self.latest_ms);

        (sums.decoded, sums.discarded)
    }

    /// Returns (received, lost) chunk counts inside the window, which ends as for
    /// [`window_counts`](Self::window_counts).
    pub fn chunk_counts(&self) -> (u32, u32) {
        let sums = self.sums(self.latest_ms);

        (sums.received, sums.lost)
    }

    /// Bucket that holds time `now_ms`, recycled if it still holds an old
    /// window. `None` for an event older than the bucket's current content.
    fn bucket_for(&mut self, now_ms: u64) -> Option<&mut Bucket> {
        self.latest_ms = self.latest_ms.max(now_ms);

        let index = now_ms / BUCKET_MS;
        let slot = (index % self.buckets.len() as u64) as usize;
        let bucket = &mut self.buckets[slot];

        if bucket.index != index {
            // A late event must not wipe a newer bucket.
            if bucket.index != Bucket::EMPTY_INDEX && bucket.index > index {
                return None;
            }

            *bucket = Bucket::at(index);
        }

        Some(bucket)
    }

    /// Sums the buckets whose time lies inside the window ending at `at_ms`.
    fn sums(&self, at_ms: u64) -> WindowSums {
        let current = at_ms / BUCKET_MS;
        let span = self.buckets.len() as u64;
        let mut sums = WindowSums::default();

        for bucket in &self.buckets {
            // Older buckets are pruned by simply not being counted.
            if bucket.index > current || current - bucket.index >= span {
                continue;
            }

            sums.decoded = sums.decoded.saturating_add(bucket.decoded);
            sums.discarded = sums.discarded.saturating_add(bucket.discarded);
            sums.received = sums.received.saturating_add(bucket.received);
            sums.lost = sums.lost.saturating_add(bucket.lost);
        }

        sums
    }
}
