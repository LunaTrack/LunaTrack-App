<script lang="ts">
    import type { CaptureView, ConfigDomain, ConfigParamSpec, ConfigScalar } from '$lib/api/types'
    import { reveal } from '$lib/motion'
    import { m } from '$lib/paraglide/messages'
    import { TARGET_GLOBAL } from '$lib/state/config'
    import { paramSpecs, type ConfigStore } from '$lib/state/config.svelte'
    import { scaledParser } from '$lib/ui/numeric'
    import { NumberStepper, Segmented, Switch, TextInput, ValueSlider } from '$lib/ui'
    import { isReading, paramBlock, paramBlockLabel, turboOptions, uiOf, type ParamBlock, type ParamUi } from './params'
    import SettingRow from './SettingRow.svelte'

    interface Props {
        domain: ConfigDomain
        store: ConfigStore
        /** Parameters to show, in order. */
        params: number[]
        target: (param: number) => number
        /** The value to show. */
        read: (param: number, target: number) => ConfigScalar | undefined
        /** A changed value. */
        write: (param: number, target: number, value: ConfigScalar) => void
        capture: CaptureView | null
        aecOn?: boolean
        disabled?: boolean
    }

    let { domain, store, params, target, read, write, capture, aecOn = false, disabled = false }: Props = $props()

    const ui = $derived(uiOf(domain))

    // Steppers of one list line up, so the widest value decides for all of them. Six characters fit the base grid.
    const stepperWidth = $derived.by(() => {
        const longest = params.reduce((widest, param) => {
            const row = ui[param]
            const spec = paramSpecs.of(domain, param)

            if (row.control.type !== 'stepper' || !spec) return widest

            return Math.max(widest, `${spec.max}${row.suffix ?? ''}`.length)
        }, 0)

        return `calc(144px + ${Math.max(0, longest - 6)}ch)`
    })

    /** A value as the row shows it. */
    function shown(row: ParamUi, value: ConfigScalar | undefined): string {
        if (value === undefined) return '-'

        const text = row.format && typeof value === 'number' ? row.format(value) : String(value)

        return row.suffix ? `${text} ${row.suffix}` : text
    }

    /**
     * How a slider's field reads typed text back into a value, or null when its format cannot be reversed. A row without
     * a format needs none.
     */
    function parserOf(row: ParamUi, spec: ConfigParamSpec) {
        return row.format ? scaledParser(row.format, spec.min, spec.max, 1) : null
    }

    /** What a row says under its label: why it is blocked, and its hint. */
    function hintOf(
        row: ParamUi,
        spec: ConfigParamSpec | undefined,
        block: ParamBlock | null,
        value: ConfigScalar | undefined
    ): string | undefined {
        const parts = [block !== null ? paramBlockLabel(block) : row.hint?.()]

        // A format that cannot be typed back leaves the field showing the raw number, so the formatted text moves here
        if (row.control.type === 'slider' && row.format && spec && !parserOf(row, spec)) parts.push(shown(row, value))

        return parts.filter(part => part !== undefined).join(' · ') || undefined
    }

    /** What is really in effect for a row, once the device has something to report. */
    function noteOf(row: ParamUi, camera: number): string | undefined {
        if (row.actual === undefined) return undefined

        const reading = ui[row.actual]
        const value = store.value(row.actual, camera)

        return isReading(reading, value) ? m.config_actual({ value: shown(reading, value) }) : undefined
    }
</script>

{#each params as param (param)}
    {@const row = ui[param]}
    {@const spec = paramSpecs.of(domain, param)}
    {@const camera = target(param)}
    {@const value = read(param, camera)}
    {@const block = spec
        ? paramBlock(domain, spec, capture, { aecOn, ...turboOptions(store.numeric.bind(store), camera) })
        : null}
    {@const off = disabled || block !== null || value === undefined}
    {@const error = store.errorOf(param, camera)}

    <SettingRow label={row.label()} hint={hintOf(row, spec, block, value)} note={noteOf(row, camera)} developer={row.developer}>
        {#snippet children({ labelId })}
            {#if row.control.type === 'switch'}
                <Switch
                    checked={value !== 0}
                    disabled={off}
                    aria-labelledby={labelId}
                    onCheckedChange={checked => write(param, camera, checked ? 1 : 0)}
                />
            {:else if row.control.type === 'options'}
                <Segmented
                    bind:value={() => String(value), next => write(param, camera, Number(next))}
                    disabled={off}
                    aria-label={row.label()}
                    options={row.control.options().map(option => ({ value: String(option.value), label: option.label }))}
                />
            {:else if row.control.type === 'slider' && spec}
                {@const parse = parserOf(row, spec)}

                <!-- Every step of a drag is written, which the immediate sender thins out; the end of it is written again so the last value is sure to go -->
                <ValueSlider
                    value={Number(value ?? spec.min)}
                    min={spec.min}
                    max={spec.max}
                    suffix={row.suffix}
                    format={parse ? row.format : undefined}
                    parse={parse ?? undefined}
                    disabled={off}
                    aria-label={row.label()}
                    onInput={next => write(param, camera, next)}
                    onCommit={next => write(param, camera, next)}
                />
            {:else if row.control.type === 'stepper' && spec}
                <NumberStepper
                    value={Number(value ?? spec.min)}
                    min={spec.min}
                    max={row.limit?.(other => read(other, TARGET_GLOBAL)) ?? spec.max}
                    step={row.control.step}
                    suffix={row.suffix}
                    width={stepperWidth}
                    disabled={off}
                    aria-label={row.label()}
                    decreaseLabel={m.config_decrease({ name: row.label() })}
                    increaseLabel={m.config_increase({ name: row.label() })}
                    onCommit={next => write(param, camera, next)}
                />
            {:else if row.control.type === 'text'}
                <span class="text">
                    <TextInput
                        bind:value={() => String(value ?? ''), next => write(param, camera, next)}
                        disabled={off}
                        maxlength={32}
                        aria-labelledby={labelId}
                    />
                </span>
            {:else if row.control.type === 'readout'}
                <span class="num reading">{shown(row, value)}</span>
            {/if}
        {/snippet}
    </SettingRow>

    {#if error !== null}
        <p class="error" role="alert" transition:reveal>{error}</p>
    {/if}
{/each}

<style>
    .reading {
        min-width: 4.5rem;
        color: var(--ink-dim);
        font-size: var(--fs-sm);
        text-align: right;
    }

    .text {
        width: 14rem;
    }

    .error {
        color: var(--bad);
        font-size: var(--fs-sm);
    }
</style>
