<script lang="ts">
    import type { CaptureView, ConfigDomain, ConfigScalar } from '$lib/api/types'
    import { m } from '$lib/paraglide/messages'
    import { paramSpecs, type ConfigStore } from '$lib/state/config.svelte'
    import { NumberStepper, Segmented, Slider, Switch, TextInput } from '$lib/ui'
    import { paramBlock, paramBlockLabel, uiOf, type ParamBlock, type ParamUi } from './params'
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

    /** A value as the row shows it. */
    function shown(row: ParamUi, value: ConfigScalar | undefined): string {
        if (value === undefined) return '-'

        const text = row.format && typeof value === 'number' ? row.format(value) : String(value)

        return row.suffix ? `${text} ${row.suffix}` : text
    }

    /** What a row says under its label: why it is blocked, its hint, and what is in effect. */
    function hintOf(row: ParamUi, block: ParamBlock | null, camera: number): string | undefined {
        const parts = [block !== null ? paramBlockLabel(block) : row.hint?.()]

        if (row.actual !== undefined) {
            parts.push(m.config_in_effect({ value: shown(ui[row.actual], store.value(row.actual, camera)) }))
        }

        return parts.filter(part => part !== undefined).join(' · ') || undefined
    }
</script>

{#each params as param (param)}
    {@const row = ui[param]}
    {@const spec = paramSpecs.of(domain, param)}
    {@const camera = target(param)}
    {@const value = read(param, camera)}
    {@const block = spec ? paramBlock(domain, spec, capture, aecOn) : null}
    {@const off = disabled || block !== null || value === undefined}
    {@const error = store.errorOf(param, camera)}

    <SettingRow label={row.label()} hint={hintOf(row, block, camera)} developer={row.developer}>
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
                <span class="slider">
                    <!-- The setter runs on every step of a drag, which the immediate sender thins out -->
                    <Slider
                        bind:value={() => Number(value ?? spec.min), next => write(param, camera, next as number)}
                        min={spec.min}
                        max={spec.max}
                        disabled={off}
                        aria-label={row.label()}
                    />
                </span>
                <span class="num reading">{shown(row, value)}</span>
            {:else if row.control.type === 'stepper' && spec}
                <NumberStepper
                    value={Number(value ?? spec.min)}
                    min={spec.min}
                    max={spec.max}
                    step={row.control.step}
                    suffix={row.suffix}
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
        <p class="error" role="alert">{error}</p>
    {/if}
{/each}

<style>
    .slider {
        width: 10rem;
    }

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
