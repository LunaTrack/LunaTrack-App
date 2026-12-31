import { emit } from '@tauri-apps/api/event'
import { mockIPC, mockWindows } from '@tauri-apps/api/mocks'
import { version } from '../../../package.json'
import { FRAME_HEADER_BYTES, FRAME_MESSAGE_BYTES, FRAME_SIDE } from '../api/frames'
import { CLIENT_EVENT } from '../api/events'
import type { LandmarksChange } from '../api/landmarks'
import type {
    CaptureView,
    ClientEvent,
    DeviceInfoView,
    DeviceView,
    LogLevel,
    SessionState,
    SessionView,
    StatsView,
    UiSettings
} from '../api/types'
import { SAFETY_NOTICE_VERSION } from '../guides'
import { latestReleaseApi, PRODUCTS } from '../state/releases'
import { DEFAULT_SETTINGS } from '../state/settings'
import { CP } from '../components/settings/params'
import { createCalibrationHandlers } from './calibration'
import { createMockConfig } from './config'
import { createRecordingHandlers } from './recording'
import { createTrackingHandlers } from './tracking'
import { createVrHandlers } from './vr'

type Args = Record<string, unknown>

/** What the page gives `subscribe_frames`: the Channel itself, since a mock never serializes it. */
interface FrameChannel {
    onmessage: (buffer: ArrayBuffer) => void
}

/** What the page gives `subscribe_landmarks`. */
interface LandmarkChannel {
    onmessage: (changes: LandmarksChange[]) => void
}

const FRAME_INTERVAL_MS = 1000 / 30

let profileSaved = false
let profileAuto = false

/** The capture profile the mock reports. */
function mockProfile() {
    return {
        deviceId: LUNA_ID,
        sync: 'synced',
        error: null,
        deviceCopy: profileSaved ? 'same' : 'unknown',
        autoSave: profileAuto,
        saving: false
    }
}

/** What the tracker says about itself, with the first release of its firmware. */
function mockDeviceInfo(): DeviceInfoView {
    return {
        c5Identity: '0.1.0+g1a2b3c4.3fa81c02',
        ag32Identity: '0.1.0+g5d6e7f8',
        bitstreamPrefix: '5a5a5a5a5a5a5a5a',
        ag32BootId: 7,
        uartVersion: 2,
        uptimeS: 4210,
        resetReason: 1,
        lastFault: 0,
        faultCount: 0,
        bootNumber: 12,
        trial: false,
        rolledBack: false,
        ag32Programmed: false,
        probeActive: false,
        logArmed: false,
        logRecording: false,
        logStored: false,
        logFull: false,
        logErasing: false
    }
}

const STATS_INTERVAL_MS = 100

const LUNA_ID = 'a1b2c3d4e5f60718'
const DESK_ID = '0f1e2d3c4b5a6978'
const SPARE_ID = '5566778899aabbcc'

const device = (patch: Partial<DeviceView> & Pick<DeviceView, 'deviceId' | 'name'>): DeviceView => ({
    addr: null,
    discovered: true,
    active: false,
    paired: false,
    connected: false,
    needsPairing: false,
    autoConnect: false,
    encryptData: true,
    encryptionRefused: false,
    lastSeenUnixMs: Date.now(),
    inUseBy: null,
    ...patch
})

/**
 * Install a fake Tauri backend with a few canned devices. Scenarios, chosen by `?mock=`:
 * `empty` has no devices, `first` neither until a search finds a new tracker with its LEDs off, `fail` is a client that
 * did not start, `slow` delays every command, `notice` has a paired device but nobody confirmed the safety notice yet.
 * SteamVR is missing in `novr` and `first-novr`. In `update` GitHub has newer versions of the app, the firmware and the
 * eye model, which shows once one is imported, and in `offline` it does not answer.
 *
 * @param scenario The query value, if any.
 */
export function installBackend(scenario: string | null): void {
    const first = scenario === 'first' || scenario === 'first-novr'
    const bare = scenario === 'empty' || first
    const config = createMockConfig()

    let devices: DeviceView[] = bare
        ? []
        : [
              device({
                  deviceId: LUNA_ID,
                  name: 'LunaTrack C5',
                  addr: '192.168.4.21:4210',
                  paired: true,
                  connected: true,
                  active: true
              }),
              device({ deviceId: DESK_ID, name: 'Desk C5', addr: '192.168.4.22:4210', paired: false }),
              device({ deviceId: SPARE_ID, name: 'Spare C5', addr: '192.168.4.23:4210', paired: true, active: true })
          ]

    let session: SessionView = bare
        ? { state: { kind: 'idle' }, deviceId: null, deviceName: null, encrypted: false }
        : {
              state: { kind: 'connected', capture: 'running', epoch: 7 },
              deviceId: LUNA_ID,
              deviceName: 'LunaTrack C5',
              encrypted: true
          }

    let settings: UiSettings = {
        ...DEFAULT_SETTINGS,
        safetyNotice: first || scenario === 'notice' ? 0 : SAFETY_NOTICE_VERSION
    }
    let maximized = false
    let channel: FrameChannel | null = null
    let landmarkChannel: LandmarkChannel | null = null
    let epoch = 7
    let frameIndex = 0
    let counter = 0

    const send = (event: ClientEvent) => emit(CLIENT_EVENT, event)

    const log = (level: LogLevel, message: string) => send({ type: 'log', data: { tsUnixMs: Date.now(), level, message } })

    const publishDevices = () => send({ type: 'devices', data: devices })

    const setSession = (state: SessionState, target: DeviceView | null = null) => {
        session = {
            state,
            deviceId: target?.deviceId ?? null,
            deviceName: target?.name ?? null,
            encrypted: state.kind === 'connected'
        }
        send({ type: 'session', data: session })
    }

    const patchDevice = (deviceId: string, patch: Partial<DeviceView>) => {
        devices = devices.map(d => (d.deviceId === deviceId ? { ...d, ...patch } : d))
        publishDevices()
    }

    const find = (args: Args): DeviceView => {
        const found = devices.find(d => d.deviceId === args.deviceId)
        if (!found) throw 'unknown device'

        return found
    }

    const setCapture = (capture: CaptureView) => {
        if (session.state.kind !== 'connected') throw 'not connected'

        setSession({ kind: 'connected', capture, epoch }, find({ deviceId: session.deviceId }))
    }

    /** Leave the active device; the device list keeps it as paired. */
    const drop = () => {
        for (const d of devices) if (d.connected) patchDevice(d.deviceId, { connected: false, active: false })
        setSession({ kind: 'idle' })
    }

    const statsView = (): StatsView => {
        counter += 1
        const jitter = () => Math.random() - 0.5

        return {
            streams: [0, 1, 2].map(stream => ({
                stream,
                recordsPerS: Math.round(1800 + jitter() * 120),
                chunksLost: Math.floor(counter / 400),
                duplicates: 0,
                stale: Math.floor(counter / 900),
                framesDecoded: counter * 3,
                framesDiscarded: Math.floor(counter / 300),
                windowDecoded: Math.round(30 + jitter() * 2),
                windowDiscarded: 0,
                decodeFps: 30 + jitter() * 2,
                framesForwarded: counter * 3,
                framesSuperseded: Math.floor(counter / 500),
                excluded: false,
                excludedReason: null
            })),
            control: { pingRttMs: 3 + Math.random() * 2, restarts: 1, lastRestartReason: 'EpochChange' },
            badDatagrams: 0,
            foreignDatagrams: 2
        }
    }

    const handlers: Record<string, (args: Args) => unknown> = {
        get_build_info: () => ({
            embeddedSim: true,
            version,
            startupError: scenario === 'fail' ? 'Could not bind the control socket (address already in use)' : null
        }),
        // Its firmware can be compared with the newest release
        ...(scenario === 'update' ? { get_device_info: mockDeviceInfo } : {}),
        list_devices: () => devices,
        get_session: () => session,
        get_stats: statsView,
        get_network_info: () => ({ discoveryAddr: '0.0.0.0:4200', controlAddr: '0.0.0.0:4210', dataPort: 4220 }),
        get_status: () => ({
            capture: session.state.kind === 'connected' ? session.state.capture : 'stopped',
            epoch,
            encrypted: false,
            cameras: ['working', 'working', 'working'],
            rssiDbm: -52,
            channel: 36,
            phy: 'HE20',
            minFreeHeap: 180224,
            counters: {
                forwarded: 0,
                dropped: 0,
                sendRetries: 0,
                readyLow: 0,
                uartErrors: 0,
                ag32RecordsSent: 0,
                ag32SpiErrors: 0,
                ag32SourceOverruns: 0,
                ag32QueueOverruns: 0,
                ag32CrcErrors: 0,
                ag32DmaErrors: 0,
                ag32ControlErrors: 0
            }
        }),
        get_ui_settings: () => settings,
        set_ui_settings: args => (settings = args.settings as UiSettings),

        probe: () => {
            log('info', 'Probe sent')

            if (first && devices.length === 0) {
                devices = [device({ deviceId: LUNA_ID, name: 'LunaTrack-1A2B', addr: '192.168.4.21:4210' })]
            }

            publishDevices()
        },
        pair: args => {
            const target = find(args)
            if (args.key === 'wrong') throw 'pairing failed: the device rejected the key'

            patchDevice(target.deviceId, { paired: true, needsPairing: false })
            log('info', `Paired with ${target.name}`)
        },
        connect: args => {
            const target = find(args)
            drop()
            setSession({ kind: 'connecting' }, target)

            setTimeout(() => {
                patchDevice(target.deviceId, { connected: true, active: true })
                setSession({ kind: 'connected', capture: 'stopped', epoch: null }, target)
                log('info', `Connected to ${target.name}`)
            }, 600)
        },
        disconnect: drop,
        forget: args => {
            const target = find(args)
            if (target.connected) drop()

            patchDevice(target.deviceId, { paired: false, needsPairing: false, autoConnect: false })
        },
        set_auto_connect: args => patchDevice(find(args).deviceId, { autoConnect: args.enabled === true }),

        start_capture: () => {
            setCapture('starting')
            epoch += 1
            setTimeout(() => setCapture('running'), 400)

            return epoch
        },
        stop_capture: () => setCapture('stopped'),
        restart_capture: () => {
            epoch += 1
            setCapture('running')

            return epoch
        },

        // The mock device always runs this PC's settings; a save only changes what the status line says.
        get_capture_profile: () => mockProfile(),
        save_capture_profile: () => {
            profileSaved = true

            return mockProfile()
        },
        set_capture_auto_save: args => {
            profileAuto = args.enabled === true

            return mockProfile()
        },
        sync_capture_profile: () => mockProfile(),

        start_embedded_sim: () => ({ key: 'mock-simulator-key-0123456789', controlAddr: '127.0.0.1:4210' }),
        stop_embedded_sim: () => null,
        set_sim_faults: () => null,

        subscribe_frames: args => {
            channel = args.channel as FrameChannel
        },
        unsubscribe_frames: () => {
            channel = null
        },
        subscribe_landmarks: args => {
            landmarkChannel = args.channel as LandmarkChannel
        },
        unsubscribe_landmarks: () => {
            landmarkChannel = null
        },

        ...createCalibrationHandlers(),
        ...createTrackingHandlers(),
        ...createRecordingHandlers(),
        ...createVrHandlers(scenario !== 'novr' && scenario !== 'first-novr'),
        ...(first ? config.handlers : {}),

        'plugin:opener|open_url': args => window.open(String(args.url), '_blank', 'noopener'),
        'plugin:window|is_maximized': () => maximized,
        'plugin:window|toggle_maximize': () => {
            maximized = !maximized
            emit('tauri://resize')
        }
    }

    mockIPC(
        async (cmd, args) => {
            // A slow backend, to review the splash screen
            if (scenario === 'slow' && !cmd.startsWith('plugin:')) await new Promise(resolve => setTimeout(resolve, 500))

            return handlers[cmd]?.((args ?? {}) as Args) ?? null
        },
        { shouldMockEvents: true }
    )
    mockWindows('main')

    // The check for a new version goes to GitHub and not through the backend, so it is answered here
    const realFetch = window.fetch.bind(window)

    window.fetch = async (input, init) => {
        if (!PRODUCTS.some(product => input === latestReleaseApi(product))) return realFetch(input, init)
        if (scenario === 'offline') throw new TypeError('Failed to fetch')

        return Response.json({ tag_name: scenario === 'update' ? 'v9.9.9' : `v${version}` })
    }

    // Live data: frames while capture runs, statistics at 10 Hz
    setInterval(() => {
        const running = session.state.kind === 'connected' && session.state.capture === 'running'
        if (!channel || !running) return

        frameIndex += 1
        for (let stream = 0; stream < 3; stream++) {
            // A new tracker's pictures are dark until its LED is on, and washed out with too much of it
            const light = first ? config.numeric(CP.LED_DUTY, stream) / 400 : 1

            channel.onmessage(renderFrame(stream, frameIndex, epoch, light))
        }

        // The eye cameras get an outline round their ellipse, as LEAP would place it on the picture new settings show
        // Now and then a frame shows what the quality gate refusing its gaze looks like.
        landmarkChannel?.onmessage(
            [0, 1].map(camera => ({ camera, points: mockLandmarks(camera, frameIndex), refused: frameIndex % 90 < 6 }))
        )
    }, FRAME_INTERVAL_MS)

    setInterval(() => {
        if (session.state.kind === 'connected') send({ type: 'stats', data: statsView() })
    }, STATS_INTERVAL_MS)
}

/** Where the synthetic ellipse of a camera is in a frame, in pixels. */
function ellipseCentre(stream: number, index: number): { cx: number; cy: number } {
    const t = index / 30 + stream * 1.7

    return { cx: FRAME_SIDE / 2 + 50 * Math.sin(t), cy: FRAME_SIDE / 2 + 30 * Math.cos(t * 0.8) }
}

/**
 * LEAP-like points round a camera's ellipse: six round the edge, from the left corner over the top, then the pupil. They are
 * on the picture as the first crop turns it, a quarter turn one way or the other.
 *
 * @param stream Camera 0 or 1.
 * @param index Frame number.
 */
function mockLandmarks(stream: number, index: number): [number, number][] {
    const frame = ellipseCentre(stream, index)
    const [cx, cy] = stream === 0 ? [frame.cy, FRAME_SIDE - frame.cx] : [FRAME_SIDE - frame.cy, frame.cx]
    const edge = [180, 120, 60, 0, 300, 240].map(deg => {
        const angle = (deg * Math.PI) / 180

        return [(cx + 38 * Math.cos(angle)) / FRAME_SIDE, (cy - 30 * Math.sin(angle)) / FRAME_SIDE] as [number, number]
    })

    return [...edge, [cx / FRAME_SIDE, cy / FRAME_SIDE]]
}

/**
 * Draw one synthetic camera frame: a dim gradient with a bright ellipse that drifts, a different path per camera.
 *
 * @param stream Camera 0 to 2.
 * @param index Frame number; drives the motion.
 * @param epoch Capture epoch for the header.
 * @param light How bright the scene is; 1 is right.
 */
function renderFrame(stream: number, index: number, epoch: number, light: number): ArrayBuffer {
    const buffer = new ArrayBuffer(FRAME_MESSAGE_BYTES)

    const view = new DataView(buffer)
    view.setUint8(0, stream)
    view.setUint16(2, epoch, true)
    view.setBigUint64(4, BigInt(index), true)

    const pixels = new Uint8Array(buffer, FRAME_HEADER_BYTES)
    const { cx, cy } = ellipseCentre(stream, index)

    for (let y = 0; y < FRAME_SIDE; y++) {
        for (let x = 0; x < FRAME_SIDE; x++) {
            const distance = ((x - cx) / 38) ** 2 + ((y - cy) / 50) ** 2
            const face = distance < 1 ? 60 + 120 * (1 - distance) : 0

            pixels[y * FRAME_SIDE + x] = Math.min(255, (30 + ((x + y) / (2 * FRAME_SIDE)) * 50 + face) * light)
        }
    }

    return buffer
}
