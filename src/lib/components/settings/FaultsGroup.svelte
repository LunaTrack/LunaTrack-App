<script lang="ts">
    import { m } from '$lib/paraglide/messages'
    import { toError } from '$lib/api/commands'
    import type { SimFaults } from '$lib/api/types'
    import { debounce } from '$lib/debounce'
    import { sim } from '$lib/state/sim.svelte'
    import { Collapsible, NumberStepper, Select, Slider, Switch } from '$lib/ui'
    import {
        FAULT_PRESET_IDS,
        FAULT_PRESETS,
        FAULT_RATE_FIELDS,
        matchPreset,
        rateToSlider,
        sameRate,
        SLIDER_MAX,
        sliderToRate,
        type FaultPresetId,
        type FaultRateField
    } from './faults'
    import SettingBlock from './SettingBlock.svelte'
    import SettingGroup from './SettingGroup.svelte'
    import SettingRow from './SettingRow.svelte'

    /** Quiet time while dragging before the faults are sent. */
    const SEND_DELAY_MS = 200

    let error = $state<string | null>(null)

    // The simulator has to be running to take faults
    const disabled = $derived(sim.started === null)

    // Null means a custom mix: no preset segment is lit.
    const preset = $derived(matchPreset(sim.faults))

    // Not an Action: that refuses overlapping runs, and a dropped send would leave the simulator on stale faults.
    const send = debounce(async (faults: Required<SimFaults>) => {
        try {
            await sim.applyFaults(faults)
            error = null
        } catch (reason) {
            error = toError(reason).message
        }
    }, SEND_DELAY_MS)

    // Leaving the page mid-drag must not lose the last value.
    $effect(() => () => send.flush())

    const presetLabels: Record<FaultPresetId, () => string> = {
        clean: () => m.faults_preset_clean(),
        lossy: () => m.faults_preset_lossy(),
        corrupting: () => m.faults_preset_corrupting(),
        flaky: () => m.faults_preset_flaky()
    }

    const rateLabels: Record<FaultRateField, () => string> = {
        dropRate: () => m.faults_drop(),
        duplicateRate: () => m.faults_duplicate(),
        reorderRate: () => m.faults_reorder(),
        crcCorruptRate: () => m.faults_crc_corrupt(),
        bitFlipRate: () => m.faults_bit_flip(),
        dropControlReplyRate: () => m.faults_drop_control_reply()
    }

    function choosePreset(id: string) {
        // The silent switch is not part of a preset, so it keeps its place.
        const faults = { ...FAULT_PRESETS[id as FaultPresetId], silent: sim.faults.silent }

        // Showing the preset at once; the send follows right away since this was a deliberate click.
        sim.faults = faults
        send(faults)
        send.flush()
    }

    function setRate(field: FaultRateField, rate: number) {
        // The slider echoes its position back when it is set from outside; that is not an edit.
        if (sameRate(rate, sim.faults[field])) return

        const faults = { ...sim.faults, [field]: rate }

        sim.faults = faults
        send(faults)
    }

    function setFromSlider(field: FaultRateField, position: number) {
        // The slider snaps a rate set from outside (a preset, a typed value) to its nearest step and writes that back;
        // anything within one step of the current rate is that echo, not a drag.
        if (Math.abs(position - rateToSlider(sim.faults[field])) < 1) return

        setRate(field, sliderToRate(position))
    }

    // Typed or stepped values are deliberate, so they go out at once.
    function commitPercent(field: FaultRateField, percent: number) {
        setRate(field, percent / 100)
        send.flush()
    }

    function setSilent(silent: boolean) {
        const faults = { ...sim.faults, silent }

        sim.faults = faults
        send(faults)
        send.flush()
    }
</script>

<SettingGroup title={m.faults_heading()}>
    <SettingRow label={m.faults_preset()} hint={disabled ? m.faults_needs_sim() : undefined}>
        {#snippet children()}
            <Select
                value={preset ?? ''}
                {disabled}
                aria-label={m.faults_preset()}
                placeholder={m.faults_preset_custom()}
                options={FAULT_PRESET_IDS.map(id => ({ value: id, label: presetLabels[id]() }))}
                onValueChange={choosePreset}
            />
        {/snippet}
    </SettingRow>

    <SettingRow label={m.faults_silent()} hint={m.faults_silent_hint()}>
        {#snippet children({ labelId })}
            <Switch checked={sim.faults.silent} {disabled} aria-labelledby={labelId} onCheckedChange={setSilent} />
        {/snippet}
    </SettingRow>

    <SettingBlock>
        <Collapsible>
            {#snippet title()}{m.faults_fine_tune()}{/snippet}

            <div class="rates">
                {#each FAULT_RATE_FIELDS as field (field)}
                    <div class="rate">
                        <span class="name">{rateLabels[field]()}</span>

                        <!-- The stepper is the exact value here: the slider's cubic travel cannot land on every rate -->
                        <NumberStepper
                            value={sim.faults[field] * 100}
                            min={0}
                            max={100}
                            step={0.05}
                            decimals={2}
                            suffix="%"
                            {disabled}
                            aria-label={rateLabels[field]()}
                            decreaseLabel={m.faults_rate_decrease()}
                            increaseLabel={m.faults_rate_increase()}
                            onCommit={percent => commitPercent(field, percent)}
                        />

                        <!-- Cubic travel: fine steps below 1 %, still able to reach 100 % -->
                        <div class="slider">
                            <Slider
                                bind:value={
                                    () => rateToSlider(sim.faults[field]), v => setFromSlider(field, Array.isArray(v) ? v[0] : v)
                                }
                                {disabled}
                                min={0}
                                max={SLIDER_MAX}
                                format={position => `${(sliderToRate(position) * 100).toFixed(2)}%`}
                                aria-label={rateLabels[field]()}
                            />
                        </div>
                    </div>
                {/each}
            </div>
        </Collapsible>
    </SettingBlock>

    {#if error}
        <p class="error" role="alert">{error}</p>
    {/if}
</SettingGroup>

<style>
    .rates {
        display: grid;
        gap: var(--s-3);
        padding-top: var(--s-2);
    }

    .rate {
        display: grid;
        grid-template-columns: 1fr auto;
        align-items: center;
        column-gap: var(--s-4);
        font-size: var(--fs-sm);
    }

    .slider {
        grid-column: 1 / -1;
    }

    .name {
        color: var(--ink-dim);
    }

    .error {
        color: var(--bad);
        font-size: var(--fs-sm);
    }
</style>
