import { Channel, invoke } from '@tauri-apps/api/core'
import type {
    BuildInfo,
    Calibration,
    CalibrationEdit,
    CalibrationStats,
    ConfigDomain,
    ConfigError,
    ConfigItem,
    ConfigKey,
    ConfigParamSpecs,
    DeviceInfoView,
    DeviceView,
    Domain,
    FilterMode,
    FilterParamSpecs,
    FilterTuning,
    FirmwareFile,
    InputSource,
    JobKind,
    LayoutInfo,
    LiveSnapshot,
    ModelKind,
    NetworkInfo,
    OutputSettings,
    Point,
    PolicyOutcome,
    Preset,
    PreviewFrame,
    Processor,
    RecordingState,
    ProfileView,
    RestartResult,
    SessionEntryView,
    SessionView,
    SimFaults,
    SimStarted,
    StatsView,
    StatusView,
    TrackingSlot,
    TrackingState,
    TrackingStats,
    UiSettings,
    UpdatePhase,
    VrCalibration,
    VrGuideText,
    VrStatus,
    VrTest,
    VrText,
    VrcftModule
} from './types'

/**
 * Convert a rejection into an `Error`. Tauri rejects with a bare string (the Rust error's Display text).
 *
 * @param reason The rejection value.
 */
export function toError(reason: unknown): Error {
    if (reason instanceof Error) return reason
    if (typeof reason === 'string') return new Error(reason)

    return new Error(String(reason))
}

/**
 * Whether a command error is the device's `IN_USE` refusal, the one failure that offers a takeover. Commands reject
 * with text only, so this matches the start of `ClientError::InUse`'s message (crates/client/src/error.rs); keep the
 * two in sync.
 *
 * @param message The error text, as `Action.error` holds it.
 */
export function isInUseError(message: string | null): boolean {
    return message?.startsWith('device in use by ') ?? false
}

/**
 * Whether a command error says the device answered plaintext to a PC that requires encryption. Matches the start of
 * `ClientError::EncryptionNotEnabled`'s message (crates/client/src/error.rs); keep the two in sync.
 *
 * @param message The error text, as `Action.error` holds it.
 */
export function isEncryptionRefusedError(message: string | null): boolean {
    return message?.startsWith('the device did not enable data encryption') ?? false
}

/**
 * Whether a command error says that LunaTrack-LEAP has no release. Matches `ReleaseError::NoRelease`'s message
 * (src-tauri/src/leap_release.rs); keep the two in sync.
 */
export function isNoReleaseError(message: string): boolean {
    return message === 'there is no release yet'
}

/**
 * Whether a command error says that a download got no answer. Matches the start of `ReleaseError::Unreachable`'s message
 * (src-tauri/src/leap_release.rs); keep the two in sync.
 */
export function isUnreachableError(message: string): boolean {
    return message.startsWith("GitHub can't be reached")
}

/** `invoke` with the rejection normalized to `Error`. */
async function call<T>(command: string, args?: Record<string, unknown>): Promise<T> {
    try {
        return await invoke<T>(command, args)
    } catch (reason) {
        throw toError(reason)
    }
}

/** Build info; the only command that works when the client failed to start. */
export const getBuildInfo = () => call<BuildInfo>('get_build_info')

/** All known devices. */
export const listDevices = () => call<DeviceView[]>('list_devices')

/** Current session snapshot. */
export const getSession = () => call<SessionView>('get_session')

/** Current statistics snapshot. */
export const getStats = () => call<StatsView>('get_stats')

/** Broadcast a PROBE. */
export const probe = () => call<void>('probe')

/**
 * Pair with a discovered device using its key (16 to 63 bytes). `takeover` ends another PC's connection to the
 * device; send it only after the user has confirmed.
 */
export const pair = (deviceId: string, key: string, takeover = false, allowPlaintext = false) =>
    call<void>('pair', { deviceId, key, takeover, allowPlaintext })

/**
 * Connect to a paired device. `takeover` ends another PC's connection to the device; send it only after the user
 * has confirmed. Without it, a device held by another PC is refused.
 */
export const connect = (deviceId: string, takeover = false) => call<void>('connect', { deviceId, takeover })

/** Connect to a device that answered plaintext without requiring encryption. Send it only after the user confirms. */
export const connectWithoutEncryption = (deviceId: string, takeover = false) =>
    call<void>('connect_without_encryption', { deviceId, takeover })

/**
 * Set and save the encryption policy of the connected device, and what this PC requires from it.
 *
 * @param policy The new policy.
 * @param loweringConfirmed The user agreed to lowering it; without this the device refuses a lowering.
 */
export const setEncryptionPolicy = (policy: number, loweringConfirmed: boolean) =>
    call<PolicyOutcome>('set_encryption_policy', { policy, loweringConfirmed })

/** The sessions stored on the connected device. */
export const listSessions = () => call<SessionEntryView[]>('list_sessions')

/** Remove one session from the connected device, or all but the current one for null. */
export const revokeSession = (sessionId: string | null) => call<void>('revoke_session', { sessionId })

/** Disconnect from the active device. */
export const disconnect = () => call<void>('disconnect')

/** Forget a device (disconnects first if active). */
export const forget = (deviceId: string) => call<void>('forget', { deviceId })

/** Enable or disable auto-connect for a device. */
export const setAutoConnect = (deviceId: string, enabled: boolean) => call<void>('set_auto_connect', { deviceId, enabled })

/** Start capture; resolves with the new epoch. */
export const startCapture = () => call<number>('start_capture')

/** Stop capture. */
export const stopCapture = () => call<void>('stop_capture')

/** Restart capture; resolves with the new epoch. */
export const restartCapture = () => call<number>('restart_capture')

/** The device's decoded status. */
export const getStatus = () => call<StatusView>('get_status')

/**
 * A configure command's rejection as its typed error. Other failures, such as a command that does not exist, become a
 * local error.
 *
 * @param reason The rejection value.
 */
export function toConfigError(reason: unknown): ConfigError {
    if (typeof reason === 'object' && reason !== null && 'reason' in reason && 'text' in reason) {
        return reason as ConfigError
    }

    return { reason: 'LOCAL', detail: null, text: toError(reason).message }
}

/** `invoke` that keeps a configure command's typed error, which `call` would flatten. */
const configCall = <T>(command: string, args?: Record<string, unknown>) => invoke<T>(command, args)

/** The parameter table of both domains. */
export const configParamSpecs = () => call<ConfigParamSpecs>('config_param_specs')

/** Every current value of a domain. Rejects with a {@link ConfigError}. */
export const getConfig = (domain: ConfigDomain) => configCall<ConfigItem[]>('get_config', { domain })

/** The current values of the named entries. Rejects with a {@link ConfigError}. */
export const readConfig = (domain: ConfigDomain, items: ConfigItem[]) =>
    configCall<ConfigItem[]>('read_config', { domain, items })

/** Applies values, all or none, and returns those now in effect. Rejects with a {@link ConfigError}. */
export const setConfig = (domain: ConfigDomain, items: ConfigItem[]) => configCall<ConfigItem[]>('set_config', { domain, items })

/** Persists the named values, or the whole domain when `keys` is empty. Rejects with a {@link ConfigError}. */
export const saveConfig = (domain: ConfigDomain, keys: ConfigKey[]) => configCall<void>('save_config', { domain, keys })

/**
 * Applies capture values that need capture stopped (crop scale, turbo mode, frame rate): stops capture, sends the values and
 * starts capture again if it ran. Rejects with a {@link ConfigError} only when the request never got that far.
 */
export const setCaptureRestarting = (items: ConfigItem[]) => configCall<RestartResult>('set_capture_restarting', { items })

/** The capture profile of the connected device. */
export const getCaptureProfile = () => call<ProfileView>('get_capture_profile')

/** Saves the settings in effect on the device as its boot defaults. Writes the device's flash. */
export const saveCaptureProfile = () => call<ProfileView>('save_capture_profile')

/** Turns saving on the device by itself on or off. */
export const setCaptureAutoSave = (enabled: boolean) => call<ProfileView>('set_capture_auto_save', { enabled })

/** Sends this PC's capture settings to the device again, after a failed push. */
export const syncCaptureProfile = () => call<ProfileView>('sync_capture_profile')

/** Restarts the device into setup mode, which ends the connection. */
export const enterSetup = () => call<void>('enter_setup')

/** Reads the device's identity, uptime, faults and flags. */
export const getDeviceInfo = () => call<DeviceInfoView>('get_device_info')

/** Lets the user pick a firmware file and checks it. Resolves to null when the dialog was closed. */
export const chooseFirmware = () => call<FirmwareFile | null>('choose_firmware')

/**
 * Updates the device to the chosen file. The backend does the work on a task of its own.
 *
 * @param onPhase Gets each phase, the last of them final.
 */
export function startUpdate(onPhase: (phase: UpdatePhase) => void): Promise<void> {
    const channel = new Channel<UpdatePhase>()

    channel.onmessage = onPhase

    return call<void>('start_update', { channel })
}

/** Asks the running update to cancel. */
export const cancelUpdate = () => call<void>('cancel_update')

/** Bound discovery and control addresses plus the data port. */
export const getNetworkInfo = () => call<NetworkInfo>('get_network_info')

/** Stored display preferences. */
export const getUiSettings = () => call<UiSettings>('get_ui_settings')

/** Store display preferences; resolves with the normalized value (clamped scale, supported locale). */
export const setUiSettings = (settings: UiSettings) => call<UiSettings>('set_ui_settings', { settings })

/** Start the embedded simulator (embedded-sim builds only); an empty key generates one. */
export const startEmbeddedSim = (key: string | null) => call<SimStarted>('start_embedded_sim', { key })

/** Stop the embedded simulator. */
export const stopEmbeddedSim = () => call<void>('stop_embedded_sim')

/** Apply fault injection to the running embedded simulator. */
export const setSimFaults = (faults: SimFaults) => call<void>('set_sim_faults', { faults })

/** Layout plus load warnings and unavailable actions. */
export const getCalibrationLayout = () => call<LayoutInfo>('get_calibration_layout')

/** The current calibration, complete for the layout. */
export const getCalibration = () => call<Calibration>('get_calibration')

/**
 * Apply one edit; resolves with the whole normalized calibration.
 * `persist = false` changes the running calibration without writing the file, for the frames of a drag.
 */
export const editCalibration = (edit: CalibrationEdit, persist = true) => call<Calibration>('edit_calibration', { edit, persist })

/** Descriptions of the tunable filter parameters. */
export const filterParamSpecs = () => call<FilterParamSpecs>('filter_param_specs')

/** The concrete parameter values a tuning means for a mode; `fast` is the eyelid curve. */
export const resolveFilterParams = (mode: FilterMode, tuning: FilterTuning, fast = false) =>
    call<Record<string, number>>('resolve_filter_params', { mode, tuning, fast })

/** Sample the monotone curve through points at n evenly spaced inputs (2 to 1024). */
export const sampleCurve = (points: Point[], domain: Domain, n: number) => call<Point[]>('sample_curve', { points, domain, n })

/** The preset curves offered for a domain. */
export const curvePresets = (domain: Domain) => call<Preset[]>('curve_presets', { domain })

/** Stop the live snapshots; succeeds when nobody watches. */
export const unwatchCalibration = () => call<void>('unwatch_calibration')

/** Start a job on an item; only one job runs at a time. */
export const startCalibrationJob = (item: string, kind: JobKind) => call<void>('start_calibration_job', { item, kind })

/**
 * Start a calibration guided in the headset; SteamVR must be connected.
 *
 * @param kind The calibration.
 * @param text What it says before each step; `auto` and `eyelid` need it.
 */
export const startVrCalibration = (kind: VrCalibration, text: VrGuideText | null = null) =>
    call<void>('start_vr_calibration', { kind, text })

/** Begin the step the running job waits with; nothing happens when none waits. */
export const confirmCalibrationStep = () => call<void>('confirm_calibration_step')

/** Abandon the running job without changing the calibration. */
export const cancelCalibrationJob = () => call<void>('cancel_calibration_job')

/** Restore an item to its calibration before the last job; resolves with the whole calibration. */
export const undoCalibrationJob = (item: string) => call<Calibration>('undo_calibration_job', { item })

/** Set how fast the simulated tracker produces samples (5 to 120 Hz). */
export const setSimTrackerRate = (hz: number) => call<void>('set_sim_tracker_rate', { hz })

/** Choose where the calibration engine's samples come from. Lasts until the app restarts. */
export const setInputSource = (source: InputSource) => call<void>('set_input_source', { source })

/** Engine timing figures. */
export const getCalibrationStats = () => call<CalibrationStats>('get_calibration_stats')

/**
 * Receive a live snapshot of an item on every engine tick. A new watch replaces the previous one on the Rust side.
 *
 * @param item Item id.
 * @param onSnapshot Called for each snapshot.
 * @returns A function that stops the watch.
 */
export async function watchCalibration(item: string, onSnapshot: (snapshot: LiveSnapshot) => void): Promise<() => Promise<void>> {
    const channel = new Channel<LiveSnapshot>()
    channel.onmessage = onSnapshot

    await call<void>('watch_calibration', { item, channel })

    return async () => {
        // Silence the channel first so a late message cannot reach a caller that already left.
        channel.onmessage = () => {}
        await unwatchCalibration()
    }
}

/**
 * Receive the values of the avatar preview. A new subscription replaces the previous one on the Rust side; stop with
 * {@link unsubscribePreview}.
 *
 * @param onFrame Called for each frame.
 * @returns The names of the values in each frame: the OSC addresses without the leading slash. Frames may arrive before
 *   the names do.
 */
export async function subscribePreview(onFrame: (frame: PreviewFrame) => void): Promise<string[]> {
    const channel = new Channel<PreviewFrame>()
    channel.onmessage = onFrame

    return call<string[]>('subscribe_preview', { channel })
}

/** Stop the preview frames. */
export const unsubscribePreview = () => call<void>('unsubscribe_preview')

/** The tracking state: models, slots, output settings and axis availability. */
export const getTrackingState = () => call<TrackingState>('get_tracking_state')

/** Timing and rates of both tracking slots. */
export const getTrackingStats = () => call<TrackingStats>('get_tracking_stats')

/** The last recording and replay, and where recordings go. */
export const getRecordingState = () => call<RecordingState>('get_recording_state')

/** What to record. */
export interface RecordOptions {
    /** The file name without folder or extension; the backend keeps letters, digits, - and _. */
    name: string
    /** Camera streams 0 to 2. */
    cameras: number[]
    maxSeconds: number
    /** The device's camera settings, kept in the file. */
    sensor: Record<string, Record<string, number>>
}

/** Start recording raw frames to a new file in the recordings folder. */
export const startRecording = (options: RecordOptions) => call<RecordingState>('start_recording', { ...options })

/** End the recording once its file is written out. */
export const stopRecording = () => call<RecordingState>('stop_recording')

/**
 * Pick a recording in the file dialog on the backend and play it to the models in place of the live frames.
 *
 * @param looping Start again at the end.
 * @returns The new state, or null when the user cancelled the dialog.
 */
export const startReplay = (looping: boolean) => call<RecordingState | null>('start_replay', { looping })

/** End the replay; live frames reach the models again. */
export const stopReplay = () => call<RecordingState>('stop_replay')

/** Whether SteamVR is there and connected. */
export const getVrStatus = () => call<VrStatus>('get_vr_status')

/** Connect to SteamVR as an overlay app, starting it if needed. A failure is in the status's `error`. */
export const connectVr = () => call<VrStatus>('connect_vr')

/** Let go of SteamVR and remove the overlays. */
export const disconnectVr = () => call<VrStatus>('disconnect_vr')

/** Turn the preview on or off: the dot grid with each eye's live gaze in the headset. */
export const setVrPreview = (on: boolean) => call<VrStatus>('set_vr_preview', { on })

/** Show the last check's result in the headset for a few seconds, with a text for each eye (left, right). */
export const showVrCheck = (texts: [VrText | null, VrText | null]) => call<void>('show_vr_check', { texts })

/** Switch the developer test overlay. */
export const setVrTest = (test: VrTest) => call<VrStatus>('set_vr_test', { test })

/**
 * Import a model file, chosen in the file dialog on the backend.
 *
 * @param kind The kind of model the file is.
 * @returns The new state, or null when the user cancelled the dialog.
 */
export const importModel = (kind: ModelKind) => call<TrackingState | null>('import_model', { kind })

/** Download the newest LunaTrack-LEAP and use it as the eye model. Takes as long as the download does. */
export const downloadLeapModel = () => call<TrackingState>('download_leap_model')

/** Remove an imported model; a slot that had it is left without a model. */
export const removeModel = (id: string) => call<TrackingState>('remove_model', { id })

/** Choose the model of a slot; null leaves it without one. Loading is asynchronous. */
export const selectModel = (slot: TrackingSlot, id: string | null) => call<TrackingState>('select_model', { slot, id })

/** Choose the second face model that reads puffs of one cheek; null does without. Loading is asynchronous. */
export const selectCheekModel = (id: string | null) => call<TrackingState>('select_cheek_model', { id })

/** Set how a slot's model is processed. */
export const setSlotOptions = (slot: TrackingSlot, processor: Processor, cpuThreads: number) =>
    call<TrackingState>('set_slot_options', { slot, processor, cpuThreads })

/** Pause the tracking models, or run them again; capture and everything else go on. */
export const setTrackingPaused = (paused: boolean) => call<TrackingState>('set_tracking_paused', { paused })

/** Set where the tracking values are sent. Rejects with a message for a bad host, port or prefix. */
export const setOutputSettings = (output: OutputSettings) => call<TrackingState>('set_output_settings', { output })

/** Read whether VRCFaceTracking's Babble module takes eye data. */
export const getVrcftModule = () => call<VrcftModule>('get_vrcft_module')

/** Turn eye data on in the Babble module's settings. VRCFaceTracking notices when it starts the next time. */
export const enableVrcftEyes = () => call<VrcftModule>('enable_vrcft_eyes')
