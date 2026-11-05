//! One thread per slot: wait for frames, prepare them, run the model, publish.
//!
//! Each slot has its own thread, so a 17 ms face run can't delay the eyes, and a
//! settings change rebuilds only that slot. The thread blocks while no model is
//! loaded, so an idle app costs nothing.
//!
//! `panic = "abort"` means a panic here would end the app, so this path has no
//! `unwrap`. A native crash in a GPU driver can't be caught at all. The CPU fallback
//! only covers errors ONNX Runtime returns.

use std::collections::VecDeque;
use std::io;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender, TryRecvError};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use calib::{AxisKey, RawFrame};
use serde::{Deserialize, Serialize};

use crate::adapter::{self, Adapter, Input, ModelKind, TrackingSlot, provided};
use crate::frames::{CameraRole, FRAME_PIXELS, FrameSlots, Pixels};
use crate::preprocess::apply_view;
use crate::runtime::{ModelSession, Provider, RuntimeError, SessionOptions};
use crate::stats::{SlotStats, StatsWindow};

/// How long a wait for frames lasts before looking at the commands again.
const FRAME_WAIT: Duration = Duration::from_millis(50);

/// Errors in a row that end a session's use of its provider.
const MAX_RUN_ERRORS: u32 = 3;

/// Results kept while nothing reads them. The engine reads about 120 times a second,
/// so these only pile up while the simulated source is chosen.
const MAX_QUEUED: usize = 16;

/// A model to open.
#[derive(Debug, Clone)]
pub struct LoadRequest {
    pub kind: ModelKind,
    pub bytes: Arc<[u8]>,
    pub provider: Provider,
    pub cpu_threads: usize,
}

/// Gaze directions to turn around. Calibration can't do it: it swaps range ends
/// that are the wrong way round, and mounting decides the direction.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Flips {
    pub left_x: bool,
    pub left_y: bool,
    pub right_x: bool,
    pub right_y: bool,
}

/// What a slot is doing.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum SlotState {
    /// No model.
    #[default]
    Off,
    Loading,
    Running,
    /// Stopped by an error, with its message.
    Failed(String),
}

/// A slot's state, as the UI shows it.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SlotStatus {
    pub state: SlotState,
    pub kind: Option<ModelKind>,

    /// Where it really runs, which may differ from what was asked.
    pub provider: Option<Provider>,

    /// Why the GPU isn't in use although it was asked for.
    pub gpu_error: Option<String>,
}

/// Values ready for the engine, stamped with the frame's arrival.
#[derive(Debug, Clone)]
pub(crate) struct Published {
    pub generation: u64,
    pub arrived: Instant,
    pub frame: RawFrame,
}

/// What the worker and the source share.
#[derive(Debug, Default)]
struct Outbox {
    results: VecDeque<Published>,
    status: SlotStatus,
    provided: Arc<[(AxisKey, CameraRole)]>,
    stats: StatsWindow,
}

/// The shared side of a worker.
#[derive(Debug, Default)]
pub(crate) struct SlotShared {
    /// Bumped at each load or unload, before the command is even sent, so results
    /// of the old model stop counting at once.
    generation: AtomicU64,
    outbox: Mutex<Outbox>,
}

impl SlotShared {
    fn lock(&self) -> MutexGuard<'_, Outbox> {
        self.outbox.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(crate) fn generation(&self) -> u64 {
        self.generation.load(Ordering::Acquire)
    }

    fn next_generation(&self) -> u64 {
        self.generation.fetch_add(1, Ordering::AcqRel) + 1
    }

    /// Adds results, dropping the oldest when nothing reads them.
    pub(crate) fn publish(&self, results: impl Iterator<Item = Published>) {
        let mut outbox = self.lock();

        outbox.results.extend(results);
        while outbox.results.len() > MAX_QUEUED {
            outbox.results.pop_front();
        }
    }

    /// Takes the waiting results of the current model. Results of an older one mean
    /// nothing now, because their values are on another scale.
    pub(crate) fn take_results(&self, into: &mut Vec<Published>) {
        let generation = self.generation();
        let mut outbox = self.lock();

        into.extend(
            outbox
                .results
                .drain(..)
                .filter(|result| result.generation == generation),
        );
    }

    /// The axes provided while the slot runs, and whether it does.
    pub(crate) fn provided(&self) -> Option<Arc<[(AxisKey, CameraRole)]>> {
        let outbox = self.lock();

        (outbox.status.state == SlotState::Running).then(|| Arc::clone(&outbox.provided))
    }

    fn set_status(&self, status: SlotStatus, provided: Arc<[(AxisKey, CameraRole)]>) {
        let mut outbox = self.lock();

        outbox.status = status;
        outbox.provided = provided;
        outbox.stats = StatsWindow::default();
    }
}

enum Command {
    Load(LoadRequest, u64),
    Unload,
    SetFlips(Flips),
    Stop,
}

/// Controls one slot's thread.
pub struct Worker {
    slot: TrackingSlot,
    frames: Arc<FrameSlots>,
    shared: Arc<SlotShared>,
    commands: Sender<Command>,

    /// Taken by `spawn`.
    receiver: Mutex<Option<Receiver<Command>>>,
    thread: Mutex<Option<(JoinHandle<()>, Receiver<()>)>>,
}

impl Worker {
    /// A worker whose thread hasn't started. Commands wait for [`Self::spawn`].
    pub fn new(slot: TrackingSlot, frames: Arc<FrameSlots>) -> Self {
        let (commands, receiver) = mpsc::channel();

        Self {
            slot,
            frames,
            shared: Arc::default(),
            commands,
            receiver: Mutex::new(Some(receiver)),
            thread: Mutex::new(None),
        }
    }

    pub(crate) fn shared(&self) -> Arc<SlotShared> {
        Arc::clone(&self.shared)
    }

    /// Starts the thread. Later calls change nothing.
    pub fn spawn(&self) -> io::Result<()> {
        let Some(commands) = self
            .receiver
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take()
        else {
            return Ok(());
        };

        let (done, finished) = mpsc::channel();
        let mut body = Body {
            slot: self.slot,
            frames: Arc::clone(&self.frames),
            shared: Arc::clone(&self.shared),
            commands,
            flips: Flips::default(),
            buffers: Buffers::new(),
        };

        let name = match self.slot {
            TrackingSlot::Eye => "tracking-eye",
            TrackingSlot::Face => "tracking-face",
        };
        let handle = thread::Builder::new()
            .name(name.to_owned())
            .spawn(move || {
                body.run();

                // The session is gone by now, so waiting for this means it was freed.
                let _ = done.send(());
            })?;

        *self.thread.lock().unwrap_or_else(PoisonError::into_inner) = Some((handle, finished));

        Ok(())
    }

    fn send(&self, command: Command) {
        // Only fails once the thread has ended, when nothing is left to command.
        let _ = self.commands.send(command);

        self.frames.wake();
    }

    /// Opens a model in this slot, replacing the current one.
    pub fn load(&self, request: LoadRequest) {
        let generation = self.shared.next_generation();

        self.shared.set_status(
            SlotStatus {
                state: SlotState::Loading,
                kind: Some(request.kind),
                ..SlotStatus::default()
            },
            Arc::new([]),
        );
        self.send(Command::Load(request, generation));
    }

    /// Closes the model of this slot.
    pub fn unload(&self) {
        self.shared.next_generation();
        self.shared.set_status(SlotStatus::default(), Arc::new([]));
        self.send(Command::Unload);
    }

    /// Closes the model of this slot and shows why it isn't running. Used when a
    /// stored file can't be read, so the slot says what went wrong.
    pub fn fail(&self, kind: ModelKind, message: String) {
        self.shared.next_generation();
        self.shared.set_status(
            SlotStatus {
                state: SlotState::Failed(message),
                kind: Some(kind),
                ..SlotStatus::default()
            },
            Arc::new([]),
        );
        // The thread only drops its session here. The status above is already set.
        self.send(Command::Unload);
    }

    /// Sets which gaze directions to turn around. This applies from the next run.
    pub fn set_flips(&self, flips: Flips) {
        self.send(Command::SetFlips(flips));
    }

    /// The slot's state.
    pub fn status(&self) -> SlotStatus {
        self.shared.lock().status.clone()
    }

    /// The slot's timings.
    pub fn stats(&self, now: Instant) -> SlotStats {
        self.shared.lock().stats.snapshot(now)
    }

    /// Tells the thread to end, without waiting for it.
    pub fn request_stop(&self) {
        self.send(Command::Stop);
    }

    /// Ends the thread and frees its session. A driver stuck in a run can't be
    /// interrupted, so after `timeout` this leaves the thread to the process's exit.
    /// Returns whether it ended.
    pub fn stop(&self, timeout: Duration) -> bool {
        self.send(Command::Stop);

        let Some((handle, finished)) = self
            .thread
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take()
        else {
            return true;
        };

        match finished.recv_timeout(timeout) {
            Ok(()) | Err(RecvTimeoutError::Disconnected) => {
                let _ = handle.join();

                true
            }
            Err(RecvTimeoutError::Timeout) => false,
        }
    }
}

/// Frame buffers, allocated once.
struct Buffers {
    raw: Box<Pixels>,
    viewed: [Box<Pixels>; 3],
    values: Vec<adapter::CameraValues>,
}

impl Buffers {
    fn new() -> Self {
        let frame = || Box::new([0; FRAME_PIXELS]);

        Self {
            raw: frame(),
            viewed: [frame(), frame(), frame()],
            values: Vec::new(),
        }
    }
}

/// An open model.
struct Running {
    request: LoadRequest,
    generation: u64,
    session: ModelSession,
    adapter: Box<dyn Adapter>,
    provider: Provider,

    /// Newest frame number and arrival time per camera that was read.
    seen: [u64; 3],
    arrived: [Option<Instant>; 3],
    errors_in_a_row: u32,
}

/// The thread's state.
struct Body {
    slot: TrackingSlot,
    frames: Arc<FrameSlots>,
    shared: Arc<SlotShared>,
    commands: Receiver<Command>,
    flips: Flips,
    buffers: Buffers,
}

impl Body {
    fn run(&mut self) {
        let mut running: Option<Running> = None;

        loop {
            // Without a model there's nothing to do until a command comes.
            let command = if running.is_some() {
                match self.commands.try_recv() {
                    Ok(command) => Some(command),
                    Err(TryRecvError::Empty) => None,
                    Err(TryRecvError::Disconnected) => break,
                }
            } else {
                match self.commands.recv() {
                    Ok(command) => Some(command),
                    Err(_) => break,
                }
            };

            match command {
                Some(Command::Load(request, generation)) => {
                    // The old session goes first, so two don't hold GPU memory at once.
                    drop(running.take());
                    running = self.open(request, generation);
                }
                Some(Command::Unload) => {
                    running = None;
                    self.frames.set_wanted(self.slot.roles(), false);
                }
                Some(Command::SetFlips(flips)) => self.flips = flips,
                Some(Command::Stop) => break,
                None => {
                    if let Some(active) = running.as_mut()
                        && self
                            .frames
                            .wait_for_new(self.slot.roles(), &active.seen, FRAME_WAIT)
                        && !self.handle_frames(&mut running)
                    {
                        running = None;
                    }
                }
            }
        }

        self.frames.set_wanted(self.slot.roles(), false);
    }

    /// Opens a model, on the CPU if the GPU can't do it.
    fn open(&self, request: LoadRequest, generation: u64) -> Option<Running> {
        let attempt = |provider| {
            let options = SessionOptions {
                provider,
                cpu_threads: request.cpu_threads,
            };
            let session = ModelSession::from_memory(&request.bytes, options)?;
            let adapter = adapter::create(request.kind, &session)?;

            Ok::<_, RuntimeError>((session, adapter))
        };

        let mut gpu_error = None;
        let mut provider = request.provider;
        let mut opened = attempt(provider);

        // A refused file fails the same way on the CPU, and says why there.
        if provider == Provider::DirectMl
            && let Err(error) = &opened
        {
            gpu_error = Some(error.to_string());
            provider = Provider::Cpu;
            opened = attempt(provider);
        }

        let status = SlotStatus {
            kind: Some(request.kind),
            provider: Some(provider),
            gpu_error,
            state: SlotState::Running,
        };

        // A load or unload that came meanwhile has a newer generation and its own status.
        let current = self.shared.generation() == generation;

        match opened {
            Ok((session, adapter)) => {
                self.frames.set_wanted(self.slot.roles(), true);

                if current {
                    self.shared
                        .set_status(status, provided(request.kind).into());
                }

                Some(Running {
                    request,
                    generation,
                    session,
                    adapter,
                    provider,
                    seen: [0; 3],
                    arrived: [None; 3],
                    errors_in_a_row: 0,
                })
            }
            Err(error) => {
                self.frames.set_wanted(self.slot.roles(), false);

                if current {
                    self.shared.set_status(
                        SlotStatus {
                            state: SlotState::Failed(error.to_string()),
                            provider: None,
                            ..status
                        },
                        Arc::new([]),
                    );
                }

                None
            }
        }
    }

    /// Reads what's new and runs the model. Returns whether the session is still usable.
    fn handle_frames(&mut self, running: &mut Option<Running>) -> bool {
        let Some(active) = running.as_mut() else {
            return false;
        };

        match self.step(active) {
            Ok(()) => {
                active.errors_in_a_row = 0;

                true
            }
            Err(error) => {
                active.errors_in_a_row += 1;
                if active.errors_in_a_row < MAX_RUN_ERRORS {
                    return true;
                }

                self.after_repeated_errors(running, error)
            }
        }
    }

    /// A removed GPU keeps failing, so a session on it moves to the CPU. A session
    /// already on the CPU has nowhere to go, and stops with its error.
    fn after_repeated_errors(
        &mut self,
        running: &mut Option<Running>,
        error: RuntimeError,
    ) -> bool {
        let Some(active) = running.take() else {
            return false;
        };

        let Running {
            request,
            generation,
            provider,
            ..
        } = active;

        if provider == Provider::DirectMl {
            let reopened = LoadRequest {
                provider: Provider::Cpu,
                ..request
            };
            let message = error.to_string();

            *running = self.open(reopened, generation);

            if running.is_some() {
                self.shared.lock().status.gpu_error = Some(message);
            }

            return running.is_some();
        }

        self.frames.set_wanted(self.slot.roles(), false);

        if self.shared.generation() == generation {
            self.shared.set_status(
                SlotStatus {
                    state: SlotState::Failed(error.to_string()),
                    kind: Some(request.kind),
                    provider: None,
                    gpu_error: None,
                },
                Arc::new([]),
            );
        }

        false
    }

    /// One pass: prepare the new frames, run, turn gaze around, publish.
    fn step(&mut self, active: &mut Running) -> Result<(), RuntimeError> {
        let started = Instant::now();
        let mut updated = [false; 3];

        let mut skipped = 0;
        for role in self.slot.roles() {
            let index = role.index();
            let seen = active.seen[index];

            let Some(info) = self
                .frames
                .copy_if_newer(*role, seen, &mut self.buffers.raw)
            else {
                continue;
            };

            apply_view(
                &self.buffers.raw,
                info.view,
                &mut self.buffers.viewed[index],
            );

            // The first frame after a load skips nothing that was meant for this model.
            if seen > 0 {
                skipped += info.seq - seen - 1;
            }

            active.seen[index] = info.seq;
            active.arrived[index] = Some(info.arrived);
            updated[index] = true;
        }

        let prepared = Instant::now();

        // The other eye's latest frame stays usable until it counts as missing.
        let mut frames: [Option<&Pixels>; 3] = [None; 3];
        for role in self.slot.roles() {
            let index = role.index();

            if active.arrived[index].is_some() && self.frames.is_fresh(*role, prepared) {
                frames[index] = Some(&*self.buffers.viewed[index]);
            }
        }

        let input = Input { frames, updated };

        self.buffers.values.clear();
        active.session.take_run_time();
        active
            .adapter
            .run(&mut active.session, &input, &mut self.buffers.values)?;

        let done = Instant::now();
        let run_time = active.session.take_run_time();

        for (role, frame) in &mut self.buffers.values {
            turn_gaze_around(frame, *role, self.flips);
        }

        let arrived = active.arrived;
        let generation = active.generation;

        self.shared
            .publish(self.buffers.values.drain(..).filter_map(|(role, frame)| {
                Some(Published {
                    generation,
                    arrived: arrived[role.index()]?,
                    frame,
                })
            }));

        let oldest = updated
            .iter()
            .zip(arrived)
            .filter_map(|(updated, arrived)| arrived.filter(|_| *updated))
            .min();

        let mut outbox = self.shared.lock();
        outbox.stats.record_input(prepared, skipped);
        outbox.stats.record_run(
            done,
            prepared - started,
            run_time,
            (done - prepared).saturating_sub(run_time),
            oldest.map_or(Duration::ZERO, |arrived| done - arrived),
        );

        Ok(())
    }
}

/// Applies the flip settings to one camera's raw values.
fn turn_gaze_around(frame: &mut RawFrame, role: CameraRole, flips: Flips) {
    let (side, flip_x, flip_y) = match role {
        CameraRole::LeftEye => ("left", flips.left_x, flips.left_y),
        CameraRole::RightEye => ("right", flips.right_x, flips.right_y),
        CameraRole::Face => return,
    };

    for (axis, flip) in [("x", flip_x), ("y", flip_y)] {
        let key = AxisKey::new("gaze", side, axis);

        if flip && let Some(value) = frame.get(&key) {
            frame.set("gaze", side, axis, -value);
        }
    }
}
