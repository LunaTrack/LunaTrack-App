import layoutJson from '../../../crates/calib/schema/default_layout.json'
import type {
    AxisAvailability,
    AxisAvailabilityView,
    CalibrationSwap,
    Layout,
    ModelInfo,
    ModelKind,
    OutputSettings,
    OutputStatus,
    Processor,
    SlotView,
    TrackingSlot,
    TrackingState,
    TrackingStats,
    VrcftModule
} from '../api/types'
import { kindsOfSlot, slotOfKind } from '../state/tracking'

type Args = Record<string, unknown>

// The default layout of the backend, so the mock's rows match the calibration items
const LAYOUT = layoutJson as Layout

/** How long a fake model takes to load, so the page shows the loading state for a moment. */
const LOAD_MS = 400

/** How long the fake download of LunaTrack-LEAP takes, so the button shows that it is busy. */
const DOWNLOAD_MS = 1500

/**
 * Which model kinds give each calibration item, the mock's own small table. An item not listed here is given by no
 * model, so its axes read as not provided. LEAP has no brow, which matches the contract's example.
 */
const PROVIDERS: Record<string, ModelKind[]> = {
    gaze: ['etvrLeap', 'etvrNext'],
    eyelid: ['etvrLeap', 'etvrNext'],
    brow: ['etvrNext', 'babbleFace'],
    squeeze: ['babbleFace'],
    jaw_x: ['babbleFace'],
    jaw_z: ['babbleFace'],
    jaw_open: ['babbleFace'],
    mouth_funnel: ['babbleFace'],
    mouth_pucker: ['babbleFace'],
    mouth_x: ['babbleFace']
}

/** The LunaTrack-LEAP that the fake download brings. */
const LEAP_VERSION = '0.1.0'

/** Name of a model kind as the mock shows it in file names. */
const STEMS: Record<ModelKind, string> = {
    babbleFace: 'babble-face',
    etvrLeap: 'leap',
    etvrNext: 'next'
}

const freshSlot = (): SlotView => ({
    modelId: null,
    processor: 'auto',
    cpuThreads: 4,
    state: 'off',
    error: null,
    provider: null,
    gpuError: null
})

/**
 * The fake tracking backend: models that can be imported, selected and removed, with slots that take a moment to load.
 * Stats are fixed numbers, since nothing runs.
 */
export function createTrackingHandlers(): Record<string, (args: Args) => unknown> {
    let models: ModelInfo[] = []
    let slots: Record<TrackingSlot, SlotView> = { eye: freshSlot(), face: freshSlot() }
    let cheekModelId: string | null = null
    let paused = false
    let counter = 0
    let swap: CalibrationSwap = { count: 0, slot: null, restored: false }
    let output: OutputSettings = { enabled: false, host: '127.0.0.1', port: 8888, prefix: '' }

    // Off at first, as in module 4.0.0, so the button that turns it on can be seen
    const vrcftModule: VrcftModule = { eyes: false }

    // Bumped on every change of a slot, so a load that was overtaken does not mark the slot running
    const loads: Record<TrackingSlot, number> = { eye: 0, face: 0 }

    // The model kinds each slot has held, so a swap back to one of them counts as restored
    const usedKinds: Record<TrackingSlot, Set<ModelKind>> = { eye: new Set(), face: new Set() }

    /** The model the slot has selected, if it still exists. */
    const modelOf = (slot: TrackingSlot): ModelInfo | undefined => models.find(model => model.id === slots[slot].modelId)

    /**
     * How an item's axes stand, by the mock's table: the slot that feeds the item decides. Without a model in a
     * feeding slot it is noModel; with one that does not give the item, notProvided.
     */
    const availability = (item: string): AxisAvailability => {
        const kinds = PROVIDERS[item] ?? []
        const providing = (['eye', 'face'] as TrackingSlot[]).filter(slot => kindsOfSlot(slot).some(kind => kinds.includes(kind)))

        if (providing.length === 0) return 'notProvided'

        const chosen = providing.find(slot => {
            const kind = modelOf(slot)?.kind

            return kind !== undefined && kinds.includes(kind)
        })

        if (chosen) return slots[chosen].state === 'running' ? 'provided' : 'notRunning'
        if (providing.some(slot => slots[slot].modelId === null)) return 'noModel'

        return 'notProvided'
    }

    /** One row per axis of the layout. */
    const axesRows = (): AxisAvailabilityView[] =>
        LAYOUT.groups.flatMap(group =>
            group.items.flatMap(item =>
                item.sides.flatMap(side =>
                    item.axes.map(axis => ({ item: item.id, side: side.id, axis: axis.id, availability: availability(item.id) }))
                )
            )
        )

    /** The output sends only while it is on and a model runs, not paused; the fake sends at a fixed rate. */
    const outputStatusOf = (): OutputStatus => {
        const running = (['eye', 'face'] as TrackingSlot[]).some(slot => slots[slot].state === 'running')

        return output.enabled && running && !paused
            ? { sending: true, rateHz: 60, error: null }
            : { sending: false, rateHz: 0, error: null }
    }

    const view = (): TrackingState => ({
        usable: true,
        paused,
        models: [...models],
        eye: { ...slots.eye },
        face: { ...slots.face },
        cheekModelId,
        cheekError: null,
        axes: axesRows(),
        calibrationSwap: { ...swap },
        eyelidReset: false,
        gazeReset: false,
        output: { ...output },
        outputStatus: outputStatusOf()
    })

    /** The same checks as the backend, with the messages the user sees. */
    const checkOutput = (next: OutputSettings) => {
        if (!/^[^\s/]+$/.test(next.host)) throw 'the host must be a name or an address, without spaces or slashes'
        if (!Number.isInteger(next.port) || next.port < 1 || next.port > 65535) throw 'the port must be from 1 to 65535'
        if (next.prefix !== '' && (!next.prefix.startsWith('/') || /\s/.test(next.prefix))) {
            throw 'the prefix must start with / and have no spaces'
        }
    }

    /** Where a running slot's model really runs: the GPU when asked for it, otherwise the CPU. */
    const providerOf = (processor: Processor) => (processor === 'gpu' ? 'directMl' : 'cpu')

    /** Put a slot into its loaded state after a short delay, unless its selection changed in the meantime. */
    const load = (slot: TrackingSlot) => {
        loads[slot] += 1
        const seq = loads[slot]

        slots[slot] = { ...slots[slot], state: 'loading', error: null, provider: null, gpuError: null }

        setTimeout(() => {
            if (loads[slot] !== seq || !modelOf(slot)) return

            slots[slot] = { ...slots[slot], state: 'running', provider: providerOf(slots[slot].processor) }
        }, LOAD_MS)
    }

    /** Change which model a slot uses; a model of the other slot's kinds is refused. */
    const select = (slot: TrackingSlot, id: string | null) => {
        if (id === null) {
            loads[slot] += 1
            slots[slot] = { ...freshSlot(), processor: slots[slot].processor, cpuThreads: slots[slot].cpuThreads }

            return
        }

        const model = models.find(candidate => candidate.id === id)
        if (!model) throw 'unknown model'
        if (!kindsOfSlot(slot).includes(model.kind)) throw `this model doesn't fit the ${slot} slot`

        // A change of type swaps the slot's calibration; the first model of a slot is no change
        const previous = modelOf(slot)
        if (previous && previous.kind !== model.kind) {
            swap = { count: swap.count + 1, slot, restored: usedKinds[slot].has(model.kind) }
        }
        usedKinds[slot].add(model.kind)

        // The face slot's own model can't be its cheek puff model too
        if (id === cheekModelId) cheekModelId = null

        slots[slot] = { ...slots[slot], modelId: id }
        load(slot)
    }

    return {
        get_tracking_state: () => view(),
        get_tracking_stats: (): TrackingStats => {
            const stage = { meanMs: 4.2, p95Ms: 6.8 }
            const slotStats = {
                prepare: stage,
                run: { meanMs: 1.6, p95Ms: 2.4 },
                adapter: { meanMs: 0.3, p95Ms: 0.5 },
                frameAge: { meanMs: 22, p95Ms: 41 },
                inputHz: 30,
                processedHz: 24.6,
                dropped: 3,
                gazeRefused: 0.04,
                cheekRuns: null
            }
            const cheekRuns = cheekModelId === null ? null : 0.02

            return { eye: slotStats, face: { ...slotStats, processedHz: 18.2, dropped: 0, gazeRefused: null, cheekRuns } }
        },
        import_model: args => {
            const kind = args.kind as ModelKind
            counter += 1

            const stem = `${STEMS[kind]}-mock-${counter}`
            const model: ModelInfo = {
                id: `model${counter}`,
                kind,
                name: stem,
                fileName: `${stem}.onnx`,
                sizeBytes: 1_250_000 + counter * 1000,
                importedAt: Math.floor(Date.now() / 1000),
                version: null
            }
            models = [...models, model]

            // Importing selects the model only when its slot has none
            const slot = slotOfKind(kind)
            if (slots[slot].modelId === null) select(slot, model.id)

            return view()
        },
        download_leap_model: async () => {
            await new Promise(resolve => setTimeout(resolve, DOWNLOAD_MS))

            const stored = models.find(model => model.version === LEAP_VERSION)
            if (stored) {
                select('eye', stored.id)

                return view()
            }

            counter += 1

            const name = `LunaTrack-LEAP-${LEAP_VERSION}`
            const model: ModelInfo = {
                id: `model${counter}`,
                kind: 'etvrLeap',
                name,
                fileName: `${name}.onnx`,
                sizeBytes: 8_421_138,
                importedAt: Math.floor(Date.now() / 1000),
                version: LEAP_VERSION
            }
            models = [...models, model]
            select('eye', model.id)

            return view()
        },
        remove_model: args => {
            const id = args.id as string
            models = models.filter(model => model.id !== id)

            for (const slot of ['eye', 'face'] as TrackingSlot[]) {
                if (slots[slot].modelId === id) select(slot, null)
            }
            if (cheekModelId === id) cheekModelId = null

            return view()
        },
        select_model: args => {
            select(args.slot as TrackingSlot, (args.id as string | null) ?? null)

            return view()
        },
        select_cheek_model: args => {
            const id = (args.id as string | null) ?? null
            const model = models.find(candidate => candidate.id === id)

            if (id !== null) {
                if (!model) throw 'this model no longer exists'
                if (slotOfKind(model.kind) !== 'face') throw "this model can't run in that slot"
                if (slots.face.modelId === id) throw "the cheek puff model can't be the face model itself"
            }

            cheekModelId = id
            if (slots.face.modelId !== null) load('face')

            return view()
        },
        set_slot_options: args => {
            const slot = args.slot as TrackingSlot
            const processor = args.processor as Processor
            const cpuThreads = args.cpuThreads as number

            // Running slots report where the new processor runs at once
            slots[slot] = {
                ...slots[slot],
                processor,
                cpuThreads,
                provider: slots[slot].state === 'running' ? providerOf(processor) : null
            }

            return view()
        },
        set_tracking_paused: args => {
            paused = args.paused as boolean

            return view()
        },
        set_output_settings: args => {
            const next = { ...(args.output as OutputSettings) }
            checkOutput(next)
            output = next

            return view()
        },
        get_vrcft_module: () => ({ ...vrcftModule }),
        enable_vrcft_eyes: () => {
            vrcftModule.eyes = true

            return { ...vrcftModule }
        }
    }
}
