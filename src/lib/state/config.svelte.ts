import { untrack } from 'svelte'
import {
    configParamSpecs,
    getConfig,
    readConfig,
    saveConfig,
    setCaptureRestarting,
    setConfig,
    toConfigError
} from '../api/commands'
import type {
    ConfigDomain,
    ConfigError,
    ConfigItem,
    ConfigKey,
    ConfigParamSpec,
    ConfigParamSpecs,
    ConfigScalar,
    DeviceEvent
} from '../api/types'
import { cameraTiming } from './cameraTiming.svelte'
import { configKey, failureAction, LatestSender, mergeItems, offendingKey, PARAM_WILDCARD, type ConfigValues } from './config'

/** The parameter table, fetched once from the backend. */
class ParamSpecs {
    private table = $state.raw<ConfigParamSpecs | null>(null)

    /** Fetch the table if that has not happened; a failure leaves the next form to try again. */
    async load(): Promise<void> {
        if (this.table !== null) return

        try {
            this.table = await configParamSpecs()
        } catch {
            this.table = null
        }
    }

    /** The row of a parameter, once the table is here. */
    of(domain: ConfigDomain, param: number): ConfigParamSpec | undefined {
        return this.table?.[domain].find(spec => spec.id === param)
    }
}

/** The parameter table. */
export const paramSpecs = new ParamSpecs()

/** The values of one domain as the device last confirmed them, with the immediate changes on their way. */
export class ConfigStore {
    /** Values the device confirmed. */
    confirmed = $state.raw<ConfigValues>(new Map())

    /** Immediate values not answered yet; shown over the confirmed ones so a dragged control does not jump. */
    private inFlight = $state.raw<ConfigValues>(new Map())

    /** The last failure. */
    error = $state.raw<ConfigError | null>(null)

    /** The entry the last failure named. */
    errorKey = $state<number | null>(null)

    /** Whether a save on the device is running. */
    saving = $state(false)

    // What changed since the values were last known to match the boot defaults, and the value it changed from: a change
    // back, or a read that finds that value again after a restart, ends it.
    private unsaved = $state.raw<ReadonlyMap<number, ConfigKey & { was: ConfigScalar }>>(new Map())

    private users = 0

    // One full read at a time. A read asked for while one runs makes one more run after it, since it may follow a change
    // the running one missed; `known` says whether a read of this connection has succeeded, so later forms need none.
    // A read that began before the values went stale does not count: `staleness` counts those moments.
    private loading: Promise<void> | null = null
    private again = false
    private known = false
    private staleness = 0
    private readStaleness = 0

    // Which values changed when: a read that began before a change must not bring the older value back.
    private writes = 0
    private readonly lastWrite = new Map<number, number>()

    // The error shown came from a load, so the next good load ends it. Other failures wait for the user's next action.
    private errorFromLoad = false
    private readonly senders = new Map<number, LatestSender<ConfigItem>>()

    constructor(private readonly domain: ConfigDomain) {}

    /**
     * Mark a form as showing this domain, and load it unless a read of this connection already did. Every widget of a page
     * acquires the domain, so loading on each would send the same reads many times over. A notice reloads the domain
     * only while a form shows it.
     *
     * @returns A function that ends the use.
     */
    acquire(): () => void {
        this.users++

        // Forms call this from an effect, which must not come to depend on what loading reads.
        untrack(() => {
            // A failure of an earlier form means nothing to this one.
            this.clearError()

            void paramSpecs.load()
            if (!this.known && (this.loading === null || this.readStaleness !== this.staleness)) void this.load()
        })

        return () => {
            this.users--
        }
    }

    /** The value to show. */
    value(param: number, target: number): ConfigScalar | undefined {
        const key = configKey(param, target)

        return this.inFlight.get(key) ?? this.confirmed.get(key)
    }

    /** The value to show, as a number; `fallback` until it is known. */
    numeric(param: number, target: number, fallback = 0): number {
        const value = this.value(param, target)

        return typeof value === 'number' ? value : fallback
    }

    /** The failure text of one entry, if the last failure named it. */
    errorOf(param: number, target: number): string | null {
        return this.errorKey === configKey(param, target) ? (this.error?.text ?? null) : null
    }

    /**
     * Whether values in effect differ from the boot defaults, as far as this app has seen.
     *
     * @param keys What to ask about, as a save names it; empty for the whole domain.
     */
    hasUnsaved(keys: readonly ConfigKey[] = []): boolean {
        return [...this.unsaved.values()].some(entry => keys.length === 0 || keys.some(key => covers(key, entry)))
    }

    /** Forget what was unsaved, since it was another device's. */
    forgetUnsaved(): void {
        this.unsaved = new Map()
    }

    /** Forget the last failure. */
    clearError(): void {
        this.error = null
        this.errorKey = null
        this.errorFromLoad = false
    }

    /**
     * Read every value of the domain. A failure stays in `error`; the old values remain. Calls during a read share it and
     * make one more read after it.
     */
    load(): Promise<void> {
        if (this.loading !== null) {
            this.again = true

            return this.loading
        }

        this.loading = (async () => {
            do {
                this.again = false
                await this.readAll()
            } while (this.again)

            this.loading = null
        })()

        return this.loading
    }

    /** The device's values changed, or are another connection's: the next form to show the domain reads it again. */
    markStale(): void {
        this.known = false
        this.staleness++
    }

    private async readAll(): Promise<void> {
        const since = this.writes
        const staleness = this.staleness

        this.readStaleness = staleness

        try {
            this.adoptRead(await getConfig(this.domain), since)
            this.known = staleness === this.staleness

            if (this.errorFromLoad) this.clearError()
        } catch (error) {
            this.error = toConfigError(error)
            this.errorFromLoad = true
        }
    }

    /**
     * Refresh the given entries. A failure shows nowhere: the callers poll or try again.
     *
     * @returns Whether the values are the device's.
     */
    async refresh(keys: readonly ConfigKey[]): Promise<boolean> {
        const since = this.writes

        try {
            const items = keys.map(key => ({ ...key, value: 0 }))

            this.adoptRead(await readConfig(this.domain, items), since)

            return true
        } catch {
            return false
        }
    }

    /** Reload after a notice from the device, if a form shows this domain. */
    reloadIfShown(): void {
        if (this.users > 0) void this.load()
    }

    /**
     * Send values right away, without waiting for a button. Newer values replace unsent ones for the same parameter.
     *
     * @param target Requests of one target go one at a time.
     * @param items The values.
     */
    setLive(target: number, items: readonly ConfigItem[]): void {
        this.clearError()

        const inFlight = new Map(this.inFlight)
        const batch = new Map<number, ConfigItem>()

        for (const item of items) {
            const key = configKey(item.param, item.target)

            inFlight.set(key, item.value)
            batch.set(key, item)
        }
        this.inFlight = inFlight

        this.senderOf(target).send(batch)
    }

    /**
     * Apply values at once, all or none, and show what the device made of them.
     *
     * @returns The failure, or null.
     */
    async apply(items: readonly ConfigItem[]): Promise<ConfigError | null> {
        this.clearError()

        try {
            this.adoptWrite(await setConfig(this.domain, [...items]))

            return null
        } catch (error) {
            return this.fail(items, toConfigError(error))
        }
    }

    /**
     * Persist values in effect as boot defaults, once the immediate ones have gone out.
     *
     * @param keys What to persist; empty for the whole domain.
     * @returns The failure, or null.
     */
    async save(keys: readonly ConfigKey[]): Promise<ConfigError | null> {
        this.clearError()
        this.saving = true

        try {
            await this.settled()
            await saveConfig(this.domain, [...keys])

            this.unsaved = new Map(
                [...this.unsaved].filter(([, entry]) => keys.length > 0 && !keys.some(key => covers(key, entry)))
            )

            return null
        } catch (error) {
            const failure = toConfigError(error)
            this.error = failure

            return failure
        } finally {
            this.saving = false
        }
    }

    /**
     * Apply values that need capture stopped, such as the crop scale, turbo mode and the frame rate. Capture stops around
     * the change and starts again if it ran.
     *
     * @param items The values, all or none.
     * @returns The failure of the change or of the restart, or null.
     */
    async setRestarting(items: readonly ConfigItem[]): Promise<ConfigError | null> {
        this.clearError()
        await this.settled()

        try {
            const result = await setCaptureRestarting([...items])

            if (result.values !== null) this.adoptWrite(result.values)

            if (result.setError !== null) return await this.fail(items, result.setError)

            this.error = result.restartError

            return result.restartError
        } catch (error) {
            const failure = toConfigError(error)
            this.error = failure

            return failure
        }
    }

    /** Resolves once every immediate value has gone out. */
    async settled(): Promise<void> {
        await Promise.all([...this.senders.values()].map(sender => sender.settled()))
    }

    private senderOf(target: number): LatestSender<ConfigItem> {
        let sender = this.senders.get(target)

        if (sender === undefined) {
            sender = new LatestSender(batch => this.deliver(target, batch))
            this.senders.set(target, sender)
        }

        return sender
    }

    private async deliver(target: number, batch: ConfigItem[]): Promise<void> {
        try {
            this.adoptWrite(await setConfig(this.domain, batch))
        } catch (error) {
            await this.fail(batch, toConfigError(error))
        }

        // Whatever the device answered is now the truth, unless a newer value is waiting to go out.
        const sender = this.senderOf(target)
        const inFlight = new Map(this.inFlight)

        for (const item of batch) {
            const key = configKey(item.param, item.target)

            if (!sender.isQueued(key)) inFlight.delete(key)
        }
        this.inFlight = inFlight
    }

    /** Take values a change answered with. */
    private adoptWrite(items: readonly ConfigItem[]): void {
        this.writes++

        const unsaved = new Map(this.unsaved)

        for (const item of items) {
            const key = configKey(item.param, item.target)
            const was = this.confirmed.get(key)

            this.lastWrite.set(key, this.writes)

            if (unsaved.get(key)?.was === item.value) unsaved.delete(key)
            else if (!unsaved.has(key) && was !== undefined && was !== item.value) {
                unsaved.set(key, { param: item.param, target: item.target, was })
            }
        }

        this.unsaved = unsaved
        this.confirmed = mergeItems(this.confirmed, items)
    }

    /** Take values a read begun at `since` answered with, except those changed meanwhile. */
    private adoptRead(items: readonly ConfigItem[], since: number): void {
        const current = items.filter(item => (this.lastWrite.get(configKey(item.param, item.target)) ?? 0) <= since)

        const unsaved = new Map(this.unsaved)

        for (const item of current) {
            const key = configKey(item.param, item.target)

            if (unsaved.get(key)?.was === item.value) unsaved.delete(key)
        }

        this.unsaved = unsaved
        this.confirmed = mergeItems(this.confirmed, current)
    }

    private async fail(items: readonly ConfigItem[], failure: ConfigError): Promise<ConfigError> {
        this.error = failure
        this.errorKey = offendingKey(items, failure)

        if (failureAction(failure.reason) === 'reload') {
            // Keep the failure on screen; a failed reload must not replace it.
            await this.load()
            this.error = failure
            this.errorFromLoad = false
        }

        return failure
    }
}

/** Edits a form holds back until its Apply button. */
export class ConfigDraft {
    private edits = $state.raw<ReadonlyMap<number, ConfigItem>>(new Map())

    /** Whether an Apply is running. */
    pending = $state(false)

    constructor(private readonly store: ConfigStore) {}

    /** Whether anything waits for Apply. */
    get dirty(): boolean {
        return this.waiting().length > 0
    }

    /** The edited value, or the store's. */
    value(param: number, target: number): ConfigScalar | undefined {
        return this.edits.get(configKey(param, target))?.value ?? this.store.value(param, target)
    }

    /** The edited value, or the store's, as a number. */
    numeric(param: number, target: number, fallback = 0): number {
        const value = this.value(param, target)

        return typeof value === 'number' ? value : fallback
    }

    /** Whether `param` of `target` has an edit. */
    edited(param: number, target: number): boolean {
        const item = this.edits.get(configKey(param, target))

        return item !== undefined && this.store.value(param, target) !== item.value
    }

    /** Record an edit; going back to the confirmed value removes it. */
    edit(param: number, target: number, value: ConfigScalar): void {
        const key = configKey(param, target)
        const edits = new Map(this.edits)

        if (this.store.value(param, target) === value) edits.delete(key)
        else edits.set(key, { param, target, value })

        this.edits = edits
    }

    /** Drop every edit. */
    discard(): void {
        this.edits = new Map()
    }

    /** The edits that still differ: a reconnect may find the device already holds an edited value. */
    private waiting(): ConfigItem[] {
        return [...this.edits.values()].filter(item => this.store.value(item.param, item.target) !== item.value)
    }

    /**
     * Send the edits. They end either way: on success the store has the device's values, on failure the last confirmed
     * ones show again and the store names the field.
     *
     * @param which The edits to send; the others keep waiting. All of them when left out.
     * @returns The failure, or null.
     */
    async apply(which: (item: ConfigItem) => boolean = () => true): Promise<ConfigError | null> {
        const items = this.waiting().filter(which)
        if (this.pending || items.length === 0) return null

        this.pending = true

        try {
            const failure = await this.store.apply(items)
            this.edits = new Map([...this.edits].filter(([, item]) => !which(item)))

            return failure
        } finally {
            this.pending = false
        }
    }
}

/** Whether a save of `key` persists `entry`. */
function covers(key: ConfigKey, entry: ConfigKey): boolean {
    return key.target === entry.target && (key.param === PARAM_WILDCARD || key.param === entry.param)
}

/** The two configure domains. */
export const config = {
    capture: new ConfigStore('capture'),
    device: new ConfigStore('device')
}

/**
 * Reload what a device notice made stale, now if a form shows it, else when the next one does.
 *
 * @param event The notice.
 */
export function onDeviceEvent(event: DeviceEvent): void {
    const store = event.kind === 'configChanged' && event.domain !== 0 ? config.device : config.capture

    // The reboot reset the drift watchdog's margin along with the rest of the timing.
    if (event.kind === 'ag32Rebooted') cameraTiming.clear()

    // The rows got longer, so FRAME_RATE changed too.
    if (event.kind === 'cameraTimingMargin') cameraTiming.add(event.camera)

    store.markStale()
    store.reloadIfShown()
}

/** The device of the last connection, whose unsaved values the stores track. */
let lastDevice: string | null = null

/**
 * Reload both domains after a reconnect: the device may have restarted meanwhile.
 *
 * @param device The device connected to.
 */
export function onReconnected(device: string | null): void {
    if (device !== lastDevice) {
        config.capture.forgetUnsaved()
        config.device.forgetUnsaved()
    }

    cameraTiming.clear()

    lastDevice = device

    // Forms that come back with the connection read again; those still shown reload below.
    config.capture.markStale()
    config.device.markStale()

    config.capture.reloadIfShown()
    config.device.reloadIfShown()
}
