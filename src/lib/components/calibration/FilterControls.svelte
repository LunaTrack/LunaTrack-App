<script lang="ts" module>
    /** Whether "Fine tune" was open, per control id, so it stays open when the user comes back during a session. */
    const openState = new Map<string, boolean>()
</script>

<script lang="ts">
    import SlidersHorizontal from '@lucide/svelte/icons/sliders-horizontal'
    import { resolveFilterParams } from '$lib/api/commands'
    import type { FilterMode, FilterSettings, ParamSpec } from '$lib/api/types'
    import { layoutLabel } from '$lib/calibration/labels'
    import { m } from '$lib/paraglide/messages'
    import { calibration } from '$lib/state/calibration.svelte'
    import { Button, Collapsible, NumberStepper, Segmented, Slider } from '$lib/ui'

    interface Props {
        /** Identifies this control for remembering whether "Fine tune" is open. */
        id: string
        /** The filter to show and edit. */
        value: FilterSettings
        /** Offer "Inherit" (axes do, the global defaults themselves cannot). */
        allowInherit: boolean
        /** The global defaults, shown while the value inherits them. */
        inherited?: FilterSettings
        /** Called with the whole new settings after each committed change. */
        onChange: (next: FilterSettings) => void
        /** Called with the whole new settings on every step of a drag, before it is committed. */
        onPreview?: (next: FilterSettings) => void
    }

    let { id, value, allowInherit, inherited, onChange, onPreview }: Props = $props()

    /** Strength shown for a custom tuning that does not remember one (older files). */
    const DEFAULT_STRENGTH = 0.5

    /** Quiet time before the parameters of a strength are asked for. */
    const RESOLVE_DELAY_MS = 150

    // What the user is dragging; the parent only hears about the final value.
    let dragged = $state<number | null>(null)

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

    function rememberOpen(next: boolean) {
        openState.set(id, next)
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
                const params = await resolveFilterParams(current.mode, tuning)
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
        dragged = percent
        onPreview?.({ mode: value.mode, tuning: { kind: 'strength', value: percent / 100 } })
    }

    function commitStrength(percent: number) {
        dragged = null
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
    <Segmented bind:value={() => value.mode, setMode} aria-label={m.calib_filtering()} options={modeOptions} />

    {#if mode !== 'none'}
        <!-- A custom tuning keeps the slider in place, disabled, so switching back does not move the layout -->
        <div class="tuning">
            <div class="strength">
                <span class="name">{m.calib_filter_strength()}</span>

                <div class="slider">
                    <Slider
                        bind:value={() => dragged ?? strength, v => dragStrength(Array.isArray(v) ? v[0] : v)}
                        min={0}
                        max={100}
                        step={1}
                        disabled={custom || value.mode === 'inherit'}
                        format={v => `${v}%`}
                        onValueCommit={v => commitStrength(Array.isArray(v) ? v[0] : v)}
                        aria-label={m.calib_filter_strength()}
                    />
                </div>

                <span class="percent num" class:off={custom || value.mode === 'inherit'}>{dragged ?? strength}%</span>
            </div>

            {#if custom}
                <div class="custom">
                    <p>{m.calib_filter_custom()}</p>

                    {#if value.mode !== 'inherit'}
                        <Button size="sm" variant="secondary" onclick={useStrength}>
                            {#snippet icon()}<SlidersHorizontal size="1em" aria-hidden="true" />{/snippet}
                            {m.calib_filter_simple_mode()}
                        </Button>
                    {/if}
                </div>
            {/if}
        </div>
    {/if}

    {#if value.mode === 'inherit'}
        <a class="defaults" href="/settings/calibration">{m.calib_edit_defaults()}</a>
    {:else if value.mode !== 'none' && specs.length > 0}
        <Collapsible bind:open={() => open, v => ((open = v), rememberOpen(v))}>
            {#snippet title()}{m.calib_filter_fine_tune()}{/snippet}

            <div class="params">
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
        </Collapsible>
    {/if}
</div>

<style>
    .filter {
        display: grid;
        justify-items: start;
        gap: var(--s-3);
    }

    /* The strength slider and, when tuning is custom, the way back to it sit in one row */
    .tuning {
        display: flex;
        flex-wrap: wrap;
        align-items: center;
        gap: var(--s-2) var(--s-6);
        width: 100%;
    }

    .strength {
        display: grid;
        grid-template-columns: auto minmax(8rem, 1fr) 3.5ch;
        align-items: center;
        gap: var(--s-3);
        flex: 1 1 18rem;
        max-width: 28rem;
        font-size: var(--fs-sm);
    }

    .name {
        color: var(--ink-dim);
    }

    .percent {
        color: var(--ink-dim);
        text-align: right;

        /* Matches the disabled slider beside it */
        &.off {
            opacity: 0.5;
        }
    }

    .custom {
        display: flex;
        align-items: center;
        gap: var(--s-3);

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
        grid-template-columns: max-content 11rem;
        align-items: center;
        gap: var(--s-2) var(--s-6);
        font-size: var(--fs-sm);
    }
</style>
