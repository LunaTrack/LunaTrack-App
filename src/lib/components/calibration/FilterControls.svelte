<script lang="ts" module>
    /** Whether "Fine tune" was open, per control id, so it stays open when the user comes back during a session. */
    const openState = new Map<string, boolean>()
</script>

<script lang="ts">
    import SlidersHorizontal from '@lucide/svelte/icons/sliders-horizontal'
    import { resolveFilterParams } from '$lib/api/commands'
    import type { FilterMode, FilterSettings, ParamSpec } from '$lib/api/types'
    import { layoutLabel } from '$lib/calibration/labels'
    import { reveal } from '$lib/motion'
    import { m } from '$lib/paraglide/messages'
    import { calibration } from '$lib/state/calibration.svelte'
    import { Button, NumberStepper, Select, ValueSlider } from '$lib/ui'

    interface Props {
        /** Identifies this control for remembering whether "Fine tune" is open. */
        id: string
        /** The filter to show and edit. */
        value: FilterSettings
        /** Offer "Inherit" (axes do, the global defaults themselves cannot). */
        allowInherit: boolean
        /** The global defaults, shown while the value inherits them. */
        inherited?: FilterSettings
        /** The axis uses the eyelid strength curve, which follows fast moves sooner. */
        fast?: boolean
        /** Called with the whole new settings after each committed change. */
        onChange: (next: FilterSettings) => void
        /** Called with the whole new settings on every step of a drag, before it is committed. */
        onPreview?: (next: FilterSettings) => void
    }

    let { id, value, allowInherit, inherited, fast = false, onChange, onPreview }: Props = $props()

    /** Strength shown for a custom tuning that does not remember one (older files). */
    const DEFAULT_STRENGTH = 0.5

    /** Quiet time before the parameters of a strength are asked for. */
    const RESOLVE_DELAY_MS = 150

    // The id of a control never changes during its life, so reading it once is right.
    // svelte-ignore state_referenced_locally
    let open = $state(openState.get(id) ?? false)

    /** Parameter values of the effective mode, for the steppers. */
    let resolved = $state.raw<Record<string, number>>({})

    // Inherit shows the global default, but edits nothing of it here.
    const shown = $derived(value.mode === 'inherit' ? (inherited ?? value) : value)
    const mode = $derived(shown.mode)
    const custom = $derived(shown.tuning.kind === 'custom')
    // A custom tuning remembers the strength it started from, so the disabled slider still shows it.
    const strengthValue = $derived(
        shown.tuning.kind === 'strength' ? shown.tuning.value : (shown.tuning.strength ?? DEFAULT_STRENGTH)
    )
    const strength = $derived(Math.round(strengthValue * 100))
    const specs = $derived<ParamSpec[]>(mode === 'smooth' || mode === 'predict' ? (calibration.specs?.[mode] ?? []) : [])

    const modeOptions = $derived([
        ...(allowInherit ? [{ value: 'inherit', label: m.calib_filter_inherit() }] : []),
        { value: 'none', label: m.calib_filter_none() },
        { value: 'smooth', label: m.calib_filter_smooth() },
        { value: 'predict', label: m.calib_filter_predict() }
    ])

    function toggleOpen() {
        open = !open
        openState.set(id, open)
    }

    // The stepper values of a strength come from the backend, because the mapping lives there.
    $effect(() => {
        const current = value
        const tuning = shown.tuning

        if (!open || value.mode === 'inherit' || (current.mode !== 'smooth' && current.mode !== 'predict')) return

        if (tuning.kind === 'custom') {
            // A custom tuning may omit parameters; those run at their defaults.
            resolved = Object.fromEntries(specs.map(spec => [spec.id, tuning.params[spec.id] ?? spec.default]))

            return
        }

        let stale = false
        const timer = setTimeout(async () => {
            try {
                const params = await resolveFilterParams(current.mode, tuning, fast)
                if (!stale) resolved = params
            } catch {
                // The steppers keep their last values.
            }
        }, RESOLVE_DELAY_MS)

        return () => {
            stale = true
            clearTimeout(timer)
        }
    })

    function setMode(next: string) {
        onChange({ mode: next as FilterMode, tuning: value.tuning })
    }

    function dragStrength(percent: number) {
        onPreview?.({ mode: value.mode, tuning: { kind: 'strength', value: percent / 100 } })
    }

    function commitStrength(percent: number) {
        onChange({ mode: value.mode, tuning: { kind: 'strength', value: percent / 100 } })
    }

    function useStrength() {
        onChange({ mode: value.mode, tuning: { kind: 'strength', value: strengthValue } })
    }

    function setParam(spec: ParamSpec, next: number) {
        onChange({
            mode: value.mode,
            tuning: { kind: 'custom', params: { ...resolved, [spec.id]: next }, strength: strengthValue }
        })
    }

    /** Digits after the decimal point that a step needs. */
    function decimalsOf(step: number): number {
        const text = String(step)
        const dot = text.indexOf('.')

        return dot < 0 ? 0 : text.length - dot - 1
    }
</script>

<div class="filter">
    <div class="line">
        <span class="name">{m.calib_filtering()}</span>

        <Select value={value.mode} aria-label={m.calib_filtering()} options={modeOptions} onValueChange={setMode} />

        <div class="end">
            {#if value.mode === 'inherit'}
                <a class="defaults" href="/settings/calibration">{m.calib_edit_defaults()}</a>
            {:else if value.mode !== 'none' && specs.length > 0}
                <Button size="sm" variant="secondary" aria-expanded={open} onclick={toggleOpen}>
                    {#snippet icon()}<SlidersHorizontal size="1em" aria-hidden="true" />{/snippet}
                    {m.calib_filter_fine_tune()}
                </Button>
            {/if}
        </div>
    </div>

    {#if mode !== 'none'}
        <!-- A custom tuning keeps the slider in place, disabled, so switching back does not move the layout -->
        <div class="line" transition:reveal>
            <span class="name">{m.calib_filter_strength()}</span>

            <div class="strength">
                <ValueSlider
                    value={strength}
                    min={0}
                    max={100}
                    suffix="%"
                    disabled={custom || value.mode === 'inherit'}
                    aria-label={m.calib_filter_strength()}
                    onInput={dragStrength}
                    onCommit={commitStrength}
                />
            </div>
        </div>
    {/if}

    {#if mode !== 'none' && custom}
        <div class="custom" transition:reveal>
            <p>{m.calib_filter_custom()}</p>

            {#if value.mode !== 'inherit'}
                <Button size="sm" variant="secondary" onclick={useStrength}>
                    {m.calib_filter_simple_mode()}
                </Button>
            {/if}
        </div>
    {/if}

    {#if open && value.mode !== 'inherit' && value.mode !== 'none' && specs.length > 0}
        <div class="params" transition:reveal>
            {#each specs as spec (spec.id)}
                <span class="name">{layoutLabel(spec.labelKey)}</span>

                <NumberStepper
                    value={resolved[spec.id] ?? spec.default}
                    min={spec.min}
                    max={spec.max}
                    step={spec.step}
                    decimals={decimalsOf(spec.step)}
                    suffix={spec.unit}
                    width="100%"
                    aria-label={layoutLabel(spec.labelKey)}
                    decreaseLabel={m.calib_step_decrease()}
                    increaseLabel={m.calib_step_increase()}
                    onCommit={next => setParam(spec, next)}
                />
            {/each}
        </div>
    {/if}
</div>

<style>
    .filter {
        display: flex;
        flex-direction: column;
        gap: var(--s-3);
        min-width: 0;
    }

    /* A label column, so the dropdown and the slider start at the same place */
    .line {
        display: flex;
        flex-wrap: wrap;
        align-items: center;
        gap: var(--s-2);
        min-width: 0;
    }

    .name {
        color: var(--ink-dim);
        font-size: var(--fs-sm);
    }

    .line > .name {
        flex: 0 0 5rem;
    }

    .end {
        margin-left: auto;
    }

    .strength {
        flex: 1;
        min-width: 0;
    }

    .custom {
        display: flex;
        flex-wrap: wrap;
        align-items: center;
        gap: var(--s-2) var(--s-3);
        color: var(--ink-dim);
        font-size: var(--fs-sm);
    }

    .defaults {
        color: var(--ink-dim);
        font-size: var(--fs-sm);

        &:hover {
            color: var(--ink);
        }
    }

    /* Label and stepper columns: every stepper has the same width, so the buttons line up in a column */
    .params {
        display: grid;
        grid-template-columns: minmax(0, 1fr) 11rem;
        align-items: center;
        gap: var(--s-2) var(--s-3);
    }
</style>
