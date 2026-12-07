import layoutJson from '../../../crates/calib/schema/default_layout.json'
import type {
    AxisOutput,
    AxisParams,
    Calibration,
    CalibrationEdit,
    CalibrationStats,
    Domain,
    FilterMode,
    FilterParamSpecs,
    FilterTuning,
    InputSource,
    Item,
    JobKind,
    JobPhase,
    JobResultView,
    JobStatus,
    Layout,
    LayoutInfo,
    LiveSnapshot,
    ParamSpec,
    Point,
    Preset,
    PreviewFrame
} from '../api/types'
import { applyEdit, defaultCalibration, domainRange, findItem } from '../state/calibration'

type Args = Record<string, unknown>

/** What the page gives `watch_calibration`: the Channel itself, since a mock never serializes it. */
interface SnapshotChannel {
    onmessage: (snapshot: LiveSnapshot) => void
}

const SNAPSHOT_INTERVAL_MS = 1000 / 30

/** What the page gives `subscribe_preview`. */
interface PreviewChannel {
    onmessage: (frame: PreviewFrame) => void
}

// A sample of the names the backend sends: every eye value and enough of the face to see it move
const PREVIEW_NAMES = [
    ...['Left', 'Right'].flatMap(side => ['X', 'Y', 'Lid', 'Brow', 'Squint'].map(axis => `${side}Eye${axis}`)),
    'jawOpen',
    'jawLeft',
    'jawRight',
    'cheekPuffLeft',
    'cheekPuffRight',
    'mouthSmileLeft',
    'mouthSmileRight',
    'mouthFunnel',
    'mouthPucker',
    'tongueOut'
]

/** Slow made-up motion: gaze and brow swing both ways, the lids blink, the face values rise and fall. */
function previewValue(name: string, index: number, seconds: number): number {
    if (name.endsWith('EyeX')) return 0.6 * Math.sin(seconds * 0.9)
    if (name.endsWith('EyeY')) return 0.4 * Math.sin(seconds * 0.6)
    if (name.endsWith('EyeBrow')) return Math.sin(seconds * 0.5)
    if (name.endsWith('EyeLid')) return seconds % 4 < 0.2 ? 0 : 1
    if (name.endsWith('EyeSquint')) return 0

    // Each face value has its own phase, and rests most of the time
    return Math.max(0, Math.sin(seconds * 0.8 + index * 1.7) * 1.4 - 0.4)
}

/** How long a finished job stays in the snapshots, like RESULT_HOLD_SEC in src-tauri. */
const RESULT_HOLD_MS = 1000

// The default layout of the backend, imported from the Rust crate so the two cannot drift apart.
const LAYOUT = layoutJson as Layout

/** A phase of a fake job and the time it ends. */
interface MockPhase {
    phase: JobPhase
    endsAt: number
}

/** A running or just-finished fake job. */
interface MockJob {
    item: string
    kind: JobKind
    /** In order; the last one ends the job. */
    phases: MockPhase[]
    /** When the whole job ends. */
    endsAt: number
    /** Set once the job is over; the result is shown until `holdUntil`. */
    holdUntil: number | null
    /** Started from the VR buttons. */
    vr: boolean
}

/** Parameter descriptions, copied from `param_specs` in crates/calib/src/filter/mod.rs (defaults are strength 0.5). */
const SMOOTH_SPECS: ParamSpec[] = [
    { id: 'minCutoff', labelKey: 'filter_param_min_cutoff', unit: 'Hz', min: 0.05, max: 20, step: 0.05, default: 1.7320508 },
    { id: 'beta', labelKey: 'filter_param_beta', unit: '', min: 0, max: 4, step: 0.01, default: 0.65 },
    { id: 'dCutoff', labelKey: 'filter_param_d_cutoff', unit: 'Hz', min: 0.1, max: 10, step: 0.1, default: 1 }
]

const PREDICT_SPECS: ParamSpec[] = [
    ...SMOOTH_SPECS,
    { id: 'leadMs', labelKey: 'filter_param_lead_ms', unit: 'ms', min: 0, max: 100, step: 1, default: 25 },
    { id: 'maxStep', labelKey: 'filter_param_max_step', unit: '', min: 0, max: 1, step: 0.01, default: 0.15 }
]

/**
 * Curve points through a single S-curve (smoothstep) preset.
 * Mirrors the shapes of `presets` in crates/calib/src/curve.rs, signed ones mirrored through the origin.
 */
function sCurve(domain: Domain): Point[] {
    const f = (x: number) => x * x * (3 - 2 * x)

    if (domain === 'unit') return [0, 0.25, 0.5, 0.75, 1].map(x => ({ x, y: f(x) }))

    const halves = [1, 2 / 3, 1 / 3]

    return [...halves.map(x => ({ x: -x, y: -f(x) })), { x: 0, y: 0 }, ...[...halves].reverse().map(x => ({ x, y: f(x) }))]
}

/**
 * Approximation of the monotone cubic of the backend: plain linear interpolation between sorted points.
 *
 * @param points Curve points.
 * @param domain Value range; the samples span it evenly.
 * @param n Number of samples.
 */
function sampleLinear(points: Point[], domain: Domain, n: number): Point[] {
    const sorted = [...points].sort((a, b) => a.x - b.x)
    const [lo, hi] = domainRange(domain)
    const count = Math.min(1024, Math.max(2, Math.round(n)))

    return Array.from({ length: count }, (_, i) => {
        const x = lo + ((hi - lo) * i) / (count - 1)
        if (sorted.length === 0) return { x, y: x }

        const after = sorted.findIndex(p => p.x >= x)
        if (after === -1) return { x, y: sorted[sorted.length - 1].y }
        if (after === 0) return { x, y: sorted[0].y }

        const a = sorted[after - 1]
        const b = sorted[after]
        const t = b.x === a.x ? 0 : (x - a.x) / (b.x - a.x)

        return { x, y: a.y + (b.y - a.y) * t }
    })
}

/**
 * The parameter values of a tuning. Strength follows the formulas of `strength_params` in the filter module
 * (an approximation if those change); custom values are passed through with defaults filled in.
 *
 * @param mode Filter mode.
 * @param tuning How the parameters are chosen.
 */
function resolveParams(mode: FilterMode, tuning: FilterTuning, fast = false): Record<string, number> {
    const specs = mode === 'smooth' ? SMOOTH_SPECS : mode === 'predict' ? PREDICT_SPECS : []

    const s = tuning.kind === 'strength' ? Math.min(1, Math.max(0, tuning.value)) : 0.5
    const strength: Record<string, number> = {
        minCutoff: 10 * Math.pow(0.3 / 10, s),
        beta: (fast ? 2 : 1) * (1 - 0.7 * s),
        dCutoff: fast ? 3 : 1,
        leadMs: s * 50,
        maxStep: 0.15
    }

    return Object.fromEntries(
        specs.map(spec => [spec.id, tuning.kind === 'custom' ? (tuning.params[spec.id] ?? spec.default) : strength[spec.id]])
    )
}

const clamp = (value: number, [lo, hi]: [number, number]) => Math.min(hi, Math.max(lo, value))

/**
 * One axis through a simplified pipeline: no filter, linear map through the range, clamp. Left/right sync is ignored.
 *
 * @param raw The simulated raw value.
 * @param domain Value range of the axis.
 * @param params Calibration of the axis.
 * @param centerable Whether the center offset applies.
 * @param id Axis id.
 */
function runAxis(raw: number, domain: Domain, params: AxisParams, centerable: boolean, id: string): AxisOutput {
    const centered = centerable ? raw - params.center : raw
    const [lo, hi] = params.range

    const value =
        domain === 'unit' ? (centered - lo) / (hi - lo) : centered >= 0 ? centered / Math.abs(hi) : centered / Math.abs(lo)

    return {
        axis: id,
        raw,
        corrected: raw,
        centered,
        mapped: value,
        value: clamp(value, domainRange(domain)),
        final: clamp(value, params.clamp),
        active: true
    }
}

/**
 * A derived axis' output: the engine's value at every stage, since it has no map of its own.
 *
 * @param value The value, 0 to 1.
 * @param id The axis id.
 */
function derivedAxis(value: number, id: string): AxisOutput {
    return { axis: id, raw: value, corrected: value, centered: value, mapped: value, value, final: value, active: true }
}

/**
 * Handlers for every calibration command of the fake backend. Each call makes an independent mock state.
 * Live snapshots are only pushed while an item is watched.
 */
export function createCalibrationHandlers(): Record<string, (args: Args) => unknown> {
    let calibration: Calibration = defaultCalibration(LAYOUT)
    let simRateHz = 30
    let inputSource: InputSource = 'simulated'
    let channel: SnapshotChannel | null = null
    let watched: string | null = null
    let timer: ReturnType<typeof setInterval> | null = null
    let job: MockJob | null = null
    let previewTimer: ReturnType<typeof setInterval> | null = null

    const stopPreview = () => {
        if (previewTimer !== null) clearInterval(previewTimer)
        previewTimer = null
    }

    const info: LayoutInfo = { layout: LAYOUT, warning: null, unavailableActions: [] }

    /** The phases a job of this kind runs through, each with the time it ends, counted from `start`. */
    const phasesOf = (kind: JobKind, start: number): MockPhase[] => {
        // Durations as the backend runs them; the auto ones of the other kinds last as long as the global setting
        let plan: { phase: JobPhase; ms: number }[] = [{ phase: 'recording', ms: calibration.global.autoCalibrateSec * 1000 }]

        if (kind === 'recenter') plan = [{ phase: 'countdown', ms: calibration.global.recenterDelaySec * 1000 }]
        if (kind === 'eyelid') {
            plan = [
                { phase: 'countdown', ms: 10000 },
                { phase: 'keepOpen', ms: 5000 },
                { phase: 'closeEyes', ms: 5000 },
                { phase: 'openWide', ms: 5000 }
            ]
        }
        if (kind === 'expression') plan = [{ phase: 'recording', ms: 8000 }]
        // The 17 dots of 2.5 s each after a 1 s lead-in, as src-tauri/src/vr_calibration.rs plays them
        if (kind === 'gazeDots') plan = [{ phase: 'recording', ms: 1000 + 17 * 2500 }]
        // The precise recenter's five dots of 2.5 s
        if (kind === 'preciseRecenter') plan = [{ phase: 'recording', ms: 5 * 2500 }]
        // A 10 s countdown, then recenter 2 s, look-around, 17 dots of 2.5 s and 5 check dots, as
        // src-tauri/src/vr_calibration.rs plays them
        if (kind === 'gazeAuto')
            plan = [
                { phase: 'countdown', ms: 10000 },
                { phase: 'recording', ms: 2000 + calibration.global.autoCalibrateSec * 1000 + 22 * 2500 }
            ]

        let end = start

        return plan.map(({ phase, ms }) => {
            end += ms

            return { phase, endsAt: end }
        })
    }

    /** The job and result the snapshot shows at time `now`; ends the job when its time is up. */
    const jobView = (now: number): { status: JobStatus | null; result: JobResultView | null } => {
        if (!job) return { status: null, result: null }

        if (job.holdUntil === null && now >= job.endsAt) job.holdUntil = now + RESULT_HOLD_MS
        if (job.holdUntil !== null) {
            if (now >= job.holdUntil) {
                job = null

                return { status: null, result: null }
            }

            return { status: null, result: job.item === watched ? { kind: job.kind, ok: true, message: null } : null }
        }

        // The phase running now; the last phase holds if nothing else matches
        const current = job.phases.find(phase => now < phase.endsAt) ?? job.phases[job.phases.length - 1]

        return {
            status: {
                kind: job.kind,
                item: job.item,
                phase: current.phase,
                phaseRemainingMs: Math.max(0, Math.round(current.endsAt - now)),
                remainingMs: Math.max(0, Math.round(job.endsAt - now)),
                vr: job.vr,
                // The sequence reports no stage before its first step; after that the mock stays on the first one
                ...(job.kind === 'gazeAuto' && current.phase !== 'countdown'
                    ? { stage: { kind: 'recenter' as const, index: 0, count: 4 } }
                    : {})
            },
            result: null
        }
    }

    /** One snapshot of an item with a sine wave per axis, each with its own frequency and phase. */
    const snapshot = (item: Item, now: number): LiveSnapshot => {
        const t = now / 1000
        const view = jobView(now)

        return {
            item: item.id,
            sides: item.sides.map((side, s) => ({
                side: side.id,
                axes: item.axes.map((axis, a) => {
                    const wave = Math.sin(t * (0.6 + 0.35 * a) + s * 0.8 + a * 1.3)
                    const raw = axis.domain === 'unit' ? 0.5 + 0.5 * wave : wave
                    const params = calibration.items[item.id].sides[side.id].axes[axis.id]

                    // A derived axis (the widen) has no calibration; it rises only near the top of its wave
                    if (axis.derived || !params) return derivedAxis(Math.max(0, wave * 2 - 1), axis.id)

                    return runAxis(raw, axis.domain, params, axis.centerable, axis.id)
                })
            })),
            job: view.status,
            jobResult: view.result,
            inputSource
        }
    }

    const stop = () => {
        if (timer) clearInterval(timer)
        timer = null
        channel = null
        watched = null
    }

    return {
        get_calibration_layout: () => info,
        get_calibration: () => calibration,

        edit_calibration: args => {
            const edit = args.edit as CalibrationEdit

            // The mock keeps everything in memory, so `persist` (default true) changes nothing here; a preview
            // and a committed edit are applied alike, and only the real backend skips writing the file.

            // Whole-side and whole-item resets need the defaults, which applyEdit leaves to the backend.
            if (edit.kind === 'resetItem' || edit.kind === 'resetSide') {
                const defaults = defaultCalibration(LAYOUT).items[edit.item]
                const current = calibration.items[edit.item]
                if (!defaults || !current) throw `unknown item ${edit.item}`

                const item =
                    edit.kind === 'resetItem'
                        ? defaults
                        : { ...current, sides: { ...current.sides, [edit.side]: defaults.sides[edit.side] } }

                calibration = { ...calibration, items: { ...calibration.items, [edit.item]: item } }
            } else {
                // resetAxis and resetCenter are covered by applyEdit, given the layout
                calibration = applyEdit(calibration, edit, LAYOUT)
            }

            return calibration
        },

        filter_param_specs: (): FilterParamSpecs => ({ smooth: SMOOTH_SPECS, predict: PREDICT_SPECS }),
        resolve_filter_params: args => resolveParams(args.mode as FilterMode, args.tuning as FilterTuning, args.fast === true),
        sample_curve: args => sampleLinear(args.points as Point[], args.domain as Domain, args.n as number),
        curve_presets: (args): Preset[] => {
            const domain = args.domain as Domain
            const [lo, hi] = domainRange(domain)

            return [
                {
                    id: 'linear',
                    labelKey: 'curve_preset_linear',
                    points: [
                        { x: lo, y: lo },
                        { x: hi, y: hi }
                    ]
                },
                { id: 'easeInOut', labelKey: 'curve_preset_ease_in_out', points: sCurve(domain) }
            ]
        },

        watch_calibration: args => {
            const item = findItem(LAYOUT, args.item as string)
            if (!item) throw `unknown item ${String(args.item)}`

            stop()
            channel = args.channel as SnapshotChannel
            watched = item.id
            timer = setInterval(() => channel?.onmessage(snapshot(item, Date.now())), SNAPSHOT_INTERVAL_MS)
        },
        unwatch_calibration: stop,

        subscribe_preview: args => {
            const preview = args.channel as PreviewChannel

            stopPreview()
            previewTimer = setInterval(() => {
                const seconds = Date.now() / 1000

                preview.onmessage({ values: PREVIEW_NAMES.map((name, index) => previewValue(name, index, seconds)) })
            }, SNAPSHOT_INTERVAL_MS)

            return PREVIEW_NAMES
        },
        unsubscribe_preview: stopPreview,

        start_calibration_job: args => {
            // A finished job in its hold time no longer blocks a new one.
            if (jobView(Date.now()).status) throw 'a calibration job is already running'

            const item = findItem(LAYOUT, args.item as string)
            const kind = args.kind as JobKind
            if (!item) throw `unknown item ${String(args.item)}`

            const phases = phasesOf(kind, Date.now())

            job = { item: item.id, kind, phases, endsAt: phases[phases.length - 1].endsAt, holdUntil: null, vr: false }
        },
        // Connection isn't checked here: the VR mock keeps that state, and the page only offers this when connected.
        start_vr_calibration: args => {
            if (jobView(Date.now()).status) throw 'a calibration job is already running'

            const kinds: Record<string, JobKind> = {
                recenter: 'recenter',
                preciseRecenter: 'preciseRecenter',
                auto: 'gazeAuto',
                eyelid: 'eyelid'
            }
            const kind = kinds[args.kind as string]
            if (!kind) throw `unknown VR calibration ${String(args.kind)}`

            // The headset's fast recenter takes 2 s
            const phases =
                kind === 'recenter' ? [{ phase: 'recording' as const, endsAt: Date.now() + 2000 }] : phasesOf(kind, Date.now())

            const item = kind === 'eyelid' ? 'eyelid' : 'gaze'
            job = { item, kind, phases, endsAt: phases[phases.length - 1].endsAt, holdUntil: null, vr: true }
        },
        cancel_calibration_job: () => {
            job = null
        },
        // The fake jobs never change the calibration, so there is nothing to restore.
        undo_calibration_job: () => calibration,

        set_sim_tracker_rate: args => {
            simRateHz = args.hz as number
        },
        set_input_source: args => {
            inputSource = args.source as InputSource
        },
        get_calibration_stats: (): CalibrationStats => ({
            tickMeanUs: 38 + Math.random() * 6,
            tickMaxUs: 120,
            engineRateHz: calibration.global.engineRateHz,
            simRateHz,
            inputSource
        })
    }
}
