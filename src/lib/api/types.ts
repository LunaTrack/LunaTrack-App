// TypeScript mirrors of the Rust serde types. Keep in sync with crates/client/src/events.rs and src-tauri/src/{commands,sim}.rs.

/** Display preferences, persisted by the backend (`UiSettings` in src-tauri/src/settings.rs). */
export interface UiSettings {
    /** Multiplier of the base font size, 0.85 to 1.3. */
    fontScale: number
    /** Language tag; "en" or "ko". */
    locale: string
    /** Disable animations and transitions. */
    reduceMotion: boolean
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
    lastSeenUnixMs: number | null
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

/** Session with the single active device. */
export interface SessionView {
    state: SessionState
    deviceId: string | null
    deviceName: string | null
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
