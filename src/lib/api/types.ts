// TypeScript mirrors of the Rust serde types. Keep in sync with crates/client/src/events.rs and src-tauri/src/{commands,sim}.rs.

/** The part of one camera's frame the Tracking page shows and the models read, in frame pixels (`CameraCrop` in src-tauri/src/settings.rs). */
export interface CameraCrop {
    /** Center of the rectangle, x right, 0 to 224. */
    centerX: number
    /** Center of the rectangle, y down, 0 to 224. */
    centerY: number
    /** Width of the rectangle before its turn, 16 to 448. */
    width: number
    /** Height of the rectangle before its turn, 16 to 448. */
    height: number
    /** Clockwise turn of the rectangle, -180 to 180 degrees. */
    angleDeg: number
}

/** Where the user is with the tutorial; `new` never started it (`settings::TUTORIAL_STATES`). */
export type TutorialState = 'new' | 'running' | 'skipped' | 'done'

/** How a tutorial step the user left behind ended (`settings::TUTORIAL_MARKS`). */
export type TutorialMark = 'done' | 'skipped'

export interface UiSettings {
    /** Multiplier of the base font size, 0.85 to 1.3. */
    fontScale: number
    /** Language tag; "en" or "ko". */
    locale: string
    /** Colour palette, one of the ids in $lib/palettes. */
    palette: string
    /** Disable animations and transitions. */
    reduceMotion: boolean
    /** Show the tools and parameters meant for development. */
    developerMode: boolean
    /** Keep what each VR gaze calibration and recenter measured as files; only counts in developer mode. */
    saveGazeRuns: boolean
    /** The part of each camera's frame that the Tracking page shows and the models read. */
    cameraCrops: CameraCrop[]
    /** Draw the points the eye model placed over the camera pictures. */
    showLandmarks: boolean
    /** Remembered size of each resizable pane in pixels, by pane id. */
    paneSizes: Record<string, number>
    /** Calibration items whose Simple/Advanced switch was left on Advanced. */
    advancedItems: string[]
    /** What Advanced held for each item now on Simple, by item id. */
    advancedSnapshots: Record<string, AdvancedSnapshot>
    /** Groups of the calibration list that were left collapsed, by group id. */
    collapsedGroups: string[]
    /** Where the user is with the tutorial. */
    tutorial: TutorialState
    /** The tutorial step to show, by its id in $lib/tutorial/steps; empty before the first start. */
    tutorialStep: string
    /** How each tutorial step left behind ended, by step id. */
    tutorialMarks: Record<string, TutorialMark>
    /** Version of the safety notice the user confirmed; 0 before the first time. */
    safetyNotice: number
    /** Ask GitHub for newer versions of the app, the firmware and LunaTrack-LEAP at the start and once a day. */
    checkUpdates: boolean
    /** Show a popup at the start when there is a newer version. */
    updatePopup: boolean
}

/** One device as seen by the client (`DeviceView`). */
export interface DeviceView {
    /** 16 lower-case hex digits. */
    deviceId: string
    name: string
    /** "ip:port" or null. */
    addr: string | null
    discovered: boolean
    /** Serving a PC (this one or another). */
    active: boolean
    /** Stored in devices.json. */
    paired: boolean
    /** This client is connected (Connected or Recovering). */
    connected: boolean
    needsPairing: boolean
    autoConnect: boolean
    /** This PC asks the device for encryption and refuses a plaintext connection. */
    encryptData: boolean
    /** The device last answered plaintext although this PC requires encryption. */
    encryptionRefused: boolean
    lastSeenUnixMs: number | null
    /**
     * Name of the PC that holds the device, from the last refusal of a connect or pair. Unverified, so only
     * show it as a hint. Non-null only while the device is active and not connected to this client.
     */
    inUseBy: string | null
}

/** How a change of the encryption policy ended. */
export interface PolicyOutcome {
    /** The connection was replaced, so it follows the new policy. */
    reconnected: boolean
    /** Capture is running, so the new policy waits for the next connection. */
    nextConnection: boolean
    /** Why the connection did not come back after the change. */
    reconnectError: string | null
}

/** One session stored on the device. */
export interface SessionEntryView {
    /** 16 hex digits. */
    sessionId: string
    /** Seconds since its last handshake. */
    idleS: number
    /** It is the session of this connection. */
    current: boolean
    /** The name in its last handshake; empty when that is not known. */
    pcName: string
}

/** Capture state reported by the device. */
export type CaptureView = 'stopped' | 'starting' | 'running' | 'stopping' | 'fault'

/** Session state, internally tagged by `kind`. */
export type SessionState =
    | { kind: 'idle' }
    | { kind: 'discovered' }
    | { kind: 'pairing' }
    | { kind: 'connecting' }
    | { kind: 'connected'; capture: CaptureView; epoch: number | null }
    | { kind: 'recovering'; reason: string }
    | { kind: 'offline' }
    /**
     * Another PC took the device over, or (when `by` is null) this device's session was connected from another
     * app instance or computer. The client does not reconnect by itself; calling connect leaves this state.
     */
    | { kind: 'takenOver'; by: string | null }

/** Session with the single active device. */
export interface SessionView {
    state: SessionState
    deviceId: string | null
    deviceName: string | null
    /** The data records of the current connection are encrypted; false while offline. */
    encrypted: boolean
}

/** Per-camera receive and decode statistics. */
export interface StreamStatsView {
    /** Camera 0 to 2. */
    stream: number
    recordsPerS: number
    chunksLost: number
    duplicates: number
    stale: number
    framesDecoded: number
    framesDiscarded: number
    windowDecoded: number
    windowDiscarded: number
    decodeFps: number
    framesForwarded: number
    framesSuperseded: number
    /** The device left this camera out of capture (fault or failed bring-up), so it sends nothing. */
    excluded: boolean
    /** Why the camera is left out, while `excluded` is set. */
    excludedReason: LeftOutReason | null
}

/** Why the device leaves a camera out of capture. STATUS only tells the first three; an event tells the rest. */
export type LeftOutReason =
    'reconnecting' | 'absent' | 'notSetUp' | 'faulted' | 'sccbTimeout' | 'muxFailed' | 'verifyFailed' | 'noFrames'

/** What STATUS says about one camera. */
export type CameraStatusView = 'unknown' | 'working' | 'absent' | 'notSetUp' | 'reconnecting' | 'faulted'

/** The decoded STATUS result. */
export interface StatusView {
    capture: CaptureView
    epoch: number
    encrypted: boolean
    cameras: CameraStatusView[]
    rssiDbm: number
    channel: number
    phy: string
    minFreeHeap: number
    counters: StatusCountersView
}

/** The counters of STATUS. */
export interface StatusCountersView {
    forwarded: number
    dropped: number
    sendRetries: number
    readyLow: number
    uartErrors: number
    ag32RecordsSent: number
    ag32SpiErrors: number
    ag32SourceOverruns: number
    ag32QueueOverruns: number
    ag32CrcErrors: number
    ag32DmaErrors: number
    ag32ControlErrors: number
}

/** Control-plane statistics. */
export interface ControlStatsView {
    pingRttMs: number | null
    restarts: number
    /** Debug text of a RestartReason, not a stable format. */
    lastRestartReason: string | null
}

/** All statistics; `streams` always has three entries. */
export interface StatsView {
    streams: StreamStatsView[]
    control: ControlStatsView
    badDatagrams: number
    foreignDatagrams: number
}

/** Severity of a log line. */
export type LogLevel = 'info' | 'warn' | 'error'

/** One line for the log view. */
export interface LogLine {
    tsUnixMs: number
    level: LogLevel
    /** Human text, not a stable code. */
    message: string
}

/** Event payload of `client-event`, adjacently tagged. */
export type ClientEvent =
    | { type: 'devices'; data: DeviceView[] }
    | { type: 'session'; data: SessionView }
    | { type: 'stats'; data: StatsView }
    | { type: 'log'; data: LogLine }
    | { type: 'device'; data: DeviceEvent }

/** A device notice that makes shown settings stale, or that says a camera's timing changed. */
export type DeviceEvent =
    | { kind: 'configChanged'; domain: number }
    | { kind: 'ag32Rebooted' }
    // The drift watchdog lengthened a camera's rows because its image started to drift, so its frame rate may be lower.
    | { kind: 'cameraTimingMargin'; camera: number; hblank: number; steps: number }

/** The two configure requests. */
export type ConfigDomain = 'capture' | 'device'

/** A parameter value: a number, or text for the one string parameter. */
export type ConfigScalar = number | string

/** One parameter value of one target: a camera, 0xFF for global or 0xFE for a string. */
export interface ConfigItem {
    param: number
    target: number
    value: ConfigScalar
}

/** A parameter and target to save; `param` 0xFF means every saved parameter of the target. */
export interface ConfigKey {
    param: number
    target: number
}

/** A failed configure request. */
export interface ConfigError {
    /** The spec's reason name; `TIMEOUT` without an answer; `LOCAL` when it never reached the device. */
    reason: string
    /** Index of the offending entry, when the device named one. */
    detail: number | null
    text: string
}

/** One row of the parameter table. */
export interface ConfigParamSpec {
    id: number
    name: string
    kind: 'global' | 'camera' | 'text'
    min: number
    max: number
    default: number
    /** Default of the face camera, where this app has its own; else the same as `default`. */
    faceDefault: number
    /** A change needs capture stopped. */
    stopped: boolean
    readOnly: boolean
}

/** The parameter table of both domains. */
export interface ConfigParamSpecs {
    capture: ConfigParamSpec[]
    device: ConfigParamSpec[]
}

/** Result of `set_capture_restarting`: the change and the restart can fail separately. */
export interface RestartResult {
    values: ConfigItem[] | null
    setError: ConfigError | null
    restartError: ConfigError | null
}

/** Where the push of this PC's capture settings to the connected device stands. */
export type ProfileSync = 'idle' | 'syncing' | 'synced' | 'failed'

/** How the device's saved copy compares with this PC's settings; `unknown` until this PC saved there. */
export type DeviceCopy = 'unknown' | 'same' | 'older'

/** The capture profile of the connected device, as `get_capture_profile` and the `capture-profile` event give it. */
export interface ProfileView {
    deviceId: string | null
    sync: ProfileSync
    error: string | null
    deviceCopy: DeviceCopy
    autoSave: boolean
    saving: boolean
}

/** Result of `get_device_info`. */
export interface DeviceInfoView {
    c5Identity: string
    ag32Identity: string
    bitstreamPrefix: string
    ag32BootId: number
    uartVersion: number
    uptimeS: number
    resetReason: number
    lastFault: number
    faultCount: number
    bootNumber: number
    trial: boolean
    rolledBack: boolean
    ag32Programmed: boolean
    probeActive: boolean
    logArmed: boolean
    logRecording: boolean
    logStored: boolean
    logFull: boolean
    logErasing: boolean
}

/** A firmware file that passed the local checks. */
export interface FirmwareFile {
    name: string
    bytes: number
    identity: string
}

/** Where a firmware update stands, internally tagged by `kind`. */
export type UpdatePhase =
    | { kind: 'sending' }
    | { kind: 'receiving'; received: number; total: number }
    | { kind: 'verifying' }
    | { kind: 'restarting' }
    | { kind: 'selfTest' }
    | { kind: 'confirmed'; before: string; after: string }
    | { kind: 'rolledBack'; error: number; detail: number }
    | { kind: 'failed'; error: number | null; reason: string | null; text: string }
    | { kind: 'cancelled' }
    | { kind: 'held' }
    | { kind: 'noOutcome' }

/** Result of `get_build_info`. */
export interface BuildInfo {
    embeddedSim: boolean
    version: string
    startupError: string | null
}

/** Result of `get_network_info`. */
export interface NetworkInfo {
    discoveryAddr: string
    controlAddr: string
    dataPort: number
}

/** Result of `start_embedded_sim`. */
export interface SimStarted {
    key: string
    controlAddr: string
}

/** Argument of `set_sim_faults`; Rust defaults every missing field to zero or false. */
export interface SimFaults {
    dropRate?: number
    duplicateRate?: number
    reorderRate?: number
    crcCorruptRate?: number
    bitFlipRate?: number
    dropControlReplyRate?: number
    silent?: boolean
}

/** All faults off, with every field spelled out so the form inputs have values. */
export const NO_FAULTS: Required<SimFaults> = {
    dropRate: 0,
    duplicateRate: 0,
    reorderRate: 0,
    crcCorruptRate: 0,
    bitFlipRate: 0,
    dropControlReplyRate: 0,
    silent: false
}

// Calibration. Hand-written mirrors of crates/calib (layout, params, filter, curve, jobs, engine) and
// src-tauri/src/calibration.rs; keep in sync with them. Field names are camelCase and tagged enums use `kind`.

/** Value range of an axis: unit is [0, 1], signed is [-1, 1]. */
export type Domain = 'unit' | 'signed'

/** How an item can be calibrated automatically. */
export type AutoMethod = 'lookAround' | 'eyelid' | 'expression'

/** A button of an item, internally tagged by `kind`. */
export type Action = { kind: 'recenter' } | { kind: 'autoCalibrate'; method: AutoMethod }

/** One side of an item (left eye, a single center, ...). */
export interface Side {
    id: string
    /** An i18n key or plain text; see `layoutLabel`. */
    label: string
}

/** One calibrated value of an item. */
export interface Axis {
    id: string
    /** An i18n key or plain text. */
    label: string
    domain: Domain
    /** Has a center offset. */
    centerable: boolean
    /** The filter follows fast moves sooner (eyelids). */
    fastFilter?: boolean
    /** The engine works it out from the item's other axes (the eyelid's widen); it has no calibration of its own. */
    derived?: boolean
}

/** A calibratable thing: sides that each carry the same axes. */
export interface Item {
    /** Unique in the whole layout; routes use it. */
    id: string
    /** Lucide icon name for the tile, such as `eye`; unknown or missing names get a fallback icon. */
    icon?: string
    label: string
    sides: Side[]
    axes: Axis[]
    /** Both sides can be blended toward their mean. */
    lrSync: boolean
    /** The UI shows a 2-D gaze view. */
    gazeView: boolean
    actions: Action[]
    /** Shown only in the advanced view. */
    advanced: boolean
}

/** A titled collection of items. */
export interface Group {
    id: string
    label: string
    items: Item[]
}

/** The whole calibration layout. */
export interface Layout {
    version: number
    groups: Group[]
}

/** Which filter an axis uses; `inherit` takes the global default. */
export type FilterMode = 'inherit' | 'none' | 'smooth' | 'predict'

/** How filter parameters are chosen, internally tagged by `kind`. */
export type FilterTuning =
    | { kind: 'strength'; value: number }
    /** `strength` is the strength the parameters were tuned from, if any. */
    | { kind: 'custom'; params: Record<string, number>; strength?: number | null }

/** Filter choice and tuning of one axis (or the global default). */
export interface FilterSettings {
    mode: FilterMode
    tuning: FilterTuning
}

/** Description of one tunable filter parameter. */
export interface ParamSpec {
    /** Key in a custom tuning. */
    id: string
    /** i18n key of the display name. */
    labelKey: string
    /** Short unit text such as `Hz`; empty if unitless. */
    unit: string
    min: number
    max: number
    step: number
    /** Value used when a custom tuning omits the parameter. */
    default: number
}

/** Result of `filter_param_specs`. */
export interface FilterParamSpecs {
    smooth: ParamSpec[]
    predict: ParamSpec[]
}

/** A curve point. */
export interface Point {
    x: number
    y: number
}

/** A preset curve. */
export interface Preset {
    id: string
    /** i18n key of the display name. */
    labelKey: string
    points: Point[]
}

/** How the centered value becomes the output value. */
export type MapMode = 'simple' | 'graph'

/** Calibration of one axis of one side. */
export interface AxisParams {
    filter: FilterSettings
    /** Raw value that counts as neutral (centerable axes only). */
    center: number
    /** Simple mode: centered [lo, hi] that maps to the whole output domain. */
    range: [number, number]
    /** Graph mode: the curve points. */
    curve: Point[]
    /** Output bounds [lo, hi]. */
    clamp: [number, number]
    /** Graph mode on a signed axis: the curve stays point-symmetric through the origin. */
    symmetric: boolean
}

/** What Advanced mode held for one item, by side id: the part Simple mode has no place for. */
export type AdvancedSnapshot = Record<
    string,
    {
        mode: MapMode
        /** By axis id. */
        axes: Record<string, { filter: FilterSettings; clamp: [number, number] }>
    }
>

/** Calibration of one side, keyed by axis id. */
export interface SideCalib {
    mode: MapMode
    axes: Record<string, AxisParams>
    /** Gaze sides only: how that eye's lid open level follows its gaze, learned by the look-around. */
    lidByGaze?: LidByGaze | null
    /** Gaze sides only: the 2D correction the VR dot calibration learned, applied before the center. */
    gazeFit?: GazeFit | null
    /** Gaze sides only: how far the gaze landed from the check dots after the last VR calibration. */
    gazeCheck?: GazeCheck | null
    /** Eyelid sides only: the raw lid level when the eye is opened wide, from the eyelid job; absent uses a fallback. */
    wide?: number | null
    /** Eyelid sides only: the raw lid a relaxed open eye reached in the eyelid job; the widen never starts below it. */
    openCeiling?: number | null
}

/** How far one eye's gaze landed from the check dots, through the whole calibration (`calib::GazeCheck`). */
export interface GazeCheck {
    medianDeg: number
    maxDeg: number
    dots: CheckDot[]
}

/** One check dot: its target and where the gaze landed, in output units. */
export interface CheckDot {
    target: [number, number]
    got: [number, number]
}

/** One eye's gaze correction from the VR dot calibration (`calib::GazeFit`). */
export interface GazeFit {
    mean: [number, number]
    scale: [number, number]
    x: [number, number, number, number]
    y: [number, number, number, number]
    /** The second-order terms (x², y², x²·y) of x and y; absent or 0 in a four-term fit. */
    x2?: [number, number, number]
    y2?: [number, number, number]
    /** How far the fit's dots reached from `mean`, in `scale` units; the second-order terms hold past it. */
    reach?: [number, number]
    /** How far the dots kept are from their targets after the whole map, RMS, in degrees. */
    rmsDeg: number
    dotsUsed: number
    dotsTotal: number
}

/** How an eye's lid open level changes with its gaze, as shares of the level straight ahead. */
export interface LidByGaze {
    up: number
    /** Per unit of downward gaze; absent in a model saved before the split, where `up` serves both ways. */
    down?: number
    upSquared: number
    side: number
    /** The lowest vertical gaze the open level follows; below it, it stays as it is there. */
    downReach?: number
}

/**
 * Max divergence of one item: L/R sync lets go when the two sides differ by more than `value`, so a wink gets
 * through. Only items with L/R sync have one.
 */
export interface MaxDivergence {
    enabled: boolean
    /** 0.05 to 2. */
    value: number
}

/** Calibration of one item, keyed by side id. */
export interface ItemCalib {
    /** Left/right blend, 0 to 1. */
    lrSync: number
    /** Divergence limit of the L/R sync; off by default. */
    maxDivergence: MaxDivergence
    sides: Record<string, SideCalib>
}

/** How the two eyes follow the gaze: each on its own, both on the average, or both on one eye. */
export type GazeMode = 'independent' | 'fused' | 'dominant'

/** One eye of the avatar. */
export type EyeSide = 'left' | 'right'

/** Limits on how far the eyes may turn apart, used in independent mode only. */
export interface DivergenceClamp {
    enabled: boolean
    /** How far the eyes may turn in toward each other, 0 to 2. */
    maxConvergeX: number
    /** Largest vertical difference between the eyes, 0 to 2. */
    maxGapY: number
}

/** How the avatar's eyes follow the gaze. */
export interface EyeSettings {
    gazeMode: GazeMode
    /** The eye that both follow in `dominant` mode. */
    dominantEye: EyeSide
    divergenceClamp: DivergenceClamp
    /** How many degrees a gaze output of ±1 stands for, 10 to 60. The VR calibration aims its dots with it. */
    gazeFullScaleDeg: number
    /** Whether the eyelids' widen is worked out and sent. */
    widen: boolean
    /** Share of the open-to-wide span that gives no widen yet, 0 to 0.8. */
    widenDeadZone: number
}

/** Engine-wide settings. */
export interface Global {
    engineRateHz: number
    /** Filter of axes whose mode is `inherit`; never `inherit` itself. */
    filterDefaults: FilterSettings
    recenterDelaySec: number
    autoCalibrateSec: number
}

/** The whole persisted calibration, complete for the layout. */
export interface Calibration {
    version: number
    global: Global
    /** How the eyes follow the gaze. */
    eye: EyeSettings
    items: Record<string, ItemCalib>
}

/** One change to the calibration (argument of `edit_calibration`), internally tagged by `kind`. */
export type CalibrationEdit =
    | { kind: 'axis'; item: string; side: string; axis: string; params: AxisParams }
    | { kind: 'mode'; item: string; side: string; mode: MapMode }
    | { kind: 'lrSync'; item: string; value: number }
    | { kind: 'maxDivergence'; item: string; maxDivergence: MaxDivergence }
    | { kind: 'eye'; eye: EyeSettings }
    | { kind: 'global'; global: Global }
    | { kind: 'resetSide'; item: string; side: string }
    | { kind: 'resetItem'; item: string }
    | { kind: 'resetAxis'; item: string; side: string; axis: string }
    | { kind: 'resetCenter'; item: string }

/** An action the engine cannot run; `kind` holds the layout's action. */
export interface UnavailableAction {
    item: string
    kind: Action
}

/** Result of `get_calibration_layout`. */
export interface LayoutInfo {
    layout: Layout
    /** Why the override file was ignored, if it was. */
    warning: string | null
    unavailableActions: UnavailableAction[]
}

/** What a job does. */
export type JobKind =
    'recenter' | 'preciseRecenter' | 'lookAround' | 'eyelid' | 'expression' | 'gazeDots' | 'gazeCheck' | 'gazeAuto'

/**
 * A calibration guided in the headset (argument of `start_vr_calibration`): the gaze's fast recenter (one dot), its
 * precise recenter (five dots, the center only) or whole sequence, or the eyelid job with a dot straight ahead.
 */
export type VrCalibration = 'recenter' | 'preciseRecenter' | 'auto' | 'eyelid'

/** One line of text for the headset, drawn by the frontend (`src/lib/calibration/vr-text.ts`). */
export interface VrText {
    /** Size of the picture in pixels. */
    width: number
    height: number
    /** How wide it is in the headset, in degrees. */
    widthDeg: number
    /** The opacity of each pixel, one byte each, rows top to bottom, in base64. */
    mask: string
}

/** What a step of a guided calibration says in the headset before it begins. */
export interface VrCardText {
    title: VrText
    lines: VrText[]
}

/** Everything a guided calibration says in the headset: a card per step, and the line that says how to go on. */
export interface VrGuideText {
    cards: VrCardText[]
    prompt: VrText
}

/** Where a job of several steps is: its current step, counted from 0, of `count`. */
export interface JobStage {
    kind: JobKind
    index: number
    count: number
}

/** Which part of a job is running. */
export type JobPhase = 'countdown' | 'recording' | 'keepOpen' | 'closeEyes' | 'openWide'

/** Progress of the running job. */
export interface JobStatus {
    kind: JobKind
    item: string
    phase: JobPhase
    /** Time until this phase ends. */
    phaseRemainingMs: number
    /** Time until the whole job ends. */
    remainingMs: number
    /** Whether the job guides the user in the headset. */
    vr: boolean
    /**
     * Whether the job waits until the user has read what the step asks for (`confirm_calibration_step`). `phase` and
     * `stage` then name the step about to begin, and the times stand still.
     */
    waiting: boolean
    /** A job of several steps only (the eyelids, the gaze's sequence): its current step. */
    stage?: JobStage
}

/** Outcome of a finished job, present in snapshots for about a second. */
export interface JobResultView {
    kind: JobKind
    /** Whether the new calibration was applied. */
    ok: boolean
    /** Why it failed, or on success what went less than well (an eye that didn't open wide); null on a clean success. */
    message: string | null
}

/** One axis in every stage of the pipeline. */
export interface AxisOutput {
    axis: string
    /** The newest raw sample. */
    raw: number
    /** After the VR gaze correction; equals `raw` everywhere else. */
    corrected: number
    centered: number
    /** After the map (sensitivity or curve), before the filter. */
    mapped: number
    /** After the filter, before the blend and the clamp. */
    value: number
    /** After the L/R blend and then the clamp, which comes last. Serialized as `final` (a reserved word in Rust). */
    final: number
    /** Whether the source provides this axis right now; otherwise the values above are old or never fed. */
    active: boolean
}

/** Where the calibration engine's samples come from. */
export type InputSource = 'tracking' | 'simulated'

/** The axes of one side. */
export interface SideSnapshot {
    side: string
    axes: AxisOutput[]
}

/** What the avatar preview receives (`PreviewFrame`), at most 30 times a second. */
export interface PreviewFrame {
    /** One value per name that subscribing returned, in their order; null while there is nothing to show. */
    values: (number | null)[]
}

/** Sent on every engine tick for the watched item. */
export interface LiveSnapshot {
    item: string
    sides: SideSnapshot[]
    /** The running job (of any item). */
    job: JobStatus | null
    /** The job that just ended, only in snapshots of its own item. */
    jobResult: JobResultView | null
    /** Where the values come from. */
    inputSource: InputSource
}

/** Engine timing figures for the Developer view. */
export interface CalibrationStats {
    tickMeanUs: number
    tickMaxUs: number
    engineRateHz: number
    simRateHz: number
    /** The source chosen for the engine. */
    inputSource: InputSource
}

// Real tracking (T4). Mirrors the contract in the T4 brief; keep in sync with the Rust side (src-tauri/src/tracking.rs).

/** What a tracking model is for, by its file type. */
export type ModelKind = 'babbleFace' | 'etvrLeap' | 'etvrNext'

/** Which tracker a model feeds: the eyes or the face. */
export type TrackingSlot = 'eye' | 'face'

/** Which processor the user asked for. `auto` runs on the CPU for now. */
export type Processor = 'auto' | 'cpu' | 'gpu'

/** Where a slot's model stands. */
export type SlotRunState = 'off' | 'loading' | 'running' | 'failed'

/** Where a running model really runs. */
export type TrackingProvider = 'cpu' | 'directMl'

/**
 * provided: the slot's model gives this axis.
 * notProvided: the slot's model doesn't give this axis, for example LEAP and brow.
 * noModel: the slot has no model selected.
 * notRunning: the slot's model gives it, but the model is loading or failed.
 */
export type AxisAvailability = 'provided' | 'notProvided' | 'noModel' | 'notRunning'

/** An imported model file. */
export interface ModelInfo {
    id: string
    kind: ModelKind
    /** File stem, unique in the list, shown to the user. */
    name: string
    /** The imported file's name. */
    fileName: string
    sizeBytes: number
    /** Unix seconds. */
    importedAt: number
    /** The version of LunaTrack-LEAP this is; null for every other model. */
    version: string | null
}

/** One tracking slot as the backend reports it. */
export interface SlotView {
    modelId: string | null
    processor: Processor
    /** 1 to 8. */
    cpuThreads: number
    state: SlotRunState
    /** Set while the state is `failed`. */
    error: string | null
    /** Where it really runs; null unless running. */
    provider: TrackingProvider | null
    /** Why the GPU isn't used although it was asked for. */
    gpuError: string | null
}

/** Availability of one axis of one side of one calibration item. */
export interface AxisAvailabilityView {
    item: string
    side: string
    axis: string
    availability: AxisAvailability
}

/** A model type change that swapped the calibration of a slot. */
export interface CalibrationSwap {
    /** Goes up by one on every swap. */
    count: number
    /** The slot that was swapped, or null before any swap. */
    slot: TrackingSlot | null
    /** Whether a saved calibration came back, rather than the defaults. */
    restored: boolean
}

/** Everything the tracking settings show. */
export interface TrackingState {
    /** False when the app has no state folder; import is refused then. */
    usable: boolean
    /** The user paused tracking: the models stay loaded but don't run. A slot's state says nothing about it. */
    paused: boolean
    models: ModelInfo[]
    eye: SlotView
    face: SlotView
    /** The second face model that reads puffs of one cheek, or null without one. */
    cheekModelId: string | null
    /** Why the cheek puff model isn't in use although one is chosen. */
    cheekError: string | null
    /** One row per axis of the registry. */
    axes: AxisAvailabilityView[]
    calibrationSwap: CalibrationSwap
    /** True when this app run cleared the NEXT eyelid calibration, because NEXT counts a squeeze as closing. */
    eyelidReset: boolean
    /**
     * True when this app run cleared the LEAP gaze calibration for the sign change.
     * The UI asks the user to set the camera flips and calibrate gaze again.
     */
    gazeReset: boolean
    output: OutputSettings
    outputStatus: OutputStatus
}

/** Where the tracking values are sent: an OSC receiver, such as the Babble module of VRCFaceTracking. */
export interface OutputSettings {
    enabled: boolean
    host: string
    port: number
    /** Added before every address; empty for most setups. */
    prefix: string
}

/** What the output does now. */
export interface OutputStatus {
    /** Values are going out now; false until a model runs or the simulated input is on. */
    sending: boolean
    rateHz: number
    /** Why the output stopped, or null. */
    error: string | null
}

/** VRCFaceTracking's Babble module, as its settings file describes it. */
export interface VrcftModule {
    /** Whether it takes eye data, or null without a settings file that can be read. */
    eyes: boolean | null
}

/** Timing of one stage, in milliseconds. */
export interface StageStats {
    meanMs: number
    p95Ms: number
}

/** Timing and rates of one slot. */
export interface SlotStats {
    prepare: StageStats
    run: StageStats
    adapter: StageStats
    frameAge: StageStats
    inputHz: number
    processedHz: number
    dropped: number
    /** Share of eye frames whose gaze the quality gate dropped, 0 to 1; null without a gate (models other than LEAP). */
    gazeRefused: number | null
    /** Share of face frames the cheek puff model ran on too, 0 to 1; null without that model. */
    cheekRuns: number | null
}

/** Statistics of both slots. */
export interface TrackingStats {
    eye: SlotStats
    face: SlotStats
}

/** A recording of raw frames, running or ended (`RecorderStatus`). */
export interface RecorderStatus {
    path: string
    /** Camera streams recorded, 0 to 2. */
    cameras: number[]
    elapsedMs: number
    maxMs: number
    /** Frames written per camera stream. */
    frames: [number, number, number]
    /** Frames the disk did not keep up with. */
    dropped: number
    bytes: number
    /** Stopped, at its time limit, or by an error. */
    done: boolean
    error: string | null
}

/** A replay of a recording, running or ended (`ReplayStatus`). */
export interface ReplayStatus {
    path: string
    positionMs: number
    durationMs: number
    looping: boolean
    /** Times it reached the end. */
    rounds: number
    done: boolean
    error: string | null
}

/** The last recording and replay, and where recordings go (`RecordingStateView`). */
export interface RecordingState {
    recording: RecorderStatus | null
    replay: ReplayStatus | null
    folder: string
}

/** Whether SteamVR can be used at all (`steamvr::VrRuntime`). */
export type VrRuntime = 'unsupported' | 'missing' | 'installed'

/** What the developer test overlay shows (`steamvr::VrTest`). */
export type VrTest = 'off' | 'center' | 'grid'

/** The SteamVR connection (`steamvr::VrStatus`). */
export interface VrStatus {
    runtime: VrRuntime
    /** OpenVR's guess that a headset is plugged in, made without connecting. */
    hmdPresent: boolean
    connected: boolean
    /** The distance between the eyes SteamVR reports, while connected. */
    ipdMm: number | null
    test: VrTest
    /** Whether the preview shows the dot grid and each eye's live gaze in the headset. */
    preview: boolean
    /** Why the last connect or overlay call failed, until the next one succeeds. */
    error: string | null
    /** Whether the app connects by itself whenever SteamVR runs; a disconnect turns it off until the next connect. */
    autoConnect: boolean
}
