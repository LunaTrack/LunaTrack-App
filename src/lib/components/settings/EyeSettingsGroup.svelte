<script lang="ts">
    import type { DivergenceClamp, EyeSettings, EyeSide, GazeMode } from '$lib/api/types'
    import { m } from '$lib/paraglide/messages'
    import { WIDEN_DEAD_ZONE_RANGE } from '$lib/state/calibration'
    import { calibration } from '$lib/state/calibration.svelte'
    import { Segmented, Switch, ValueSlider } from '$lib/ui'
    import SettingBlock from './SettingBlock.svelte'
    import SettingGroup from './SettingGroup.svelte'
    import SettingRow from './SettingRow.svelte'

    let error = $state<string | null>(null)

    const eye = $derived(calibration.calibration?.eye)

    // The clamp only has an effect in independent mode, so its limits are shown only there
    const independent = $derived(eye?.gazeMode === 'independent')
    const clampOn = $derived(independent && eye?.divergenceClamp.enabled === true)

    /** Send the whole eye settings with some fields replaced. */
    async function change(patch: Partial<EyeSettings>) {
        if (!eye) return

        error = await calibration.edit({ kind: 'eye', eye: { ...eye, ...patch } })
    }

    /** Send the clamp with some fields replaced, the rest as they are now. */
    async function changeClamp(patch: Partial<DivergenceClamp>) {
        if (!eye) return

        error = await calibration.edit({ kind: 'eye', eye: { ...eye, divergenceClamp: { ...eye.divergenceClamp, ...patch } } })
    }

    /** Show one step of a clamp drag at once, without saving it. */
    function previewClamp(patch: Partial<DivergenceClamp>) {
        if (!eye) return

        calibration.preview(
            { kind: 'eye', eye: { ...eye, divergenceClamp: { ...eye.divergenceClamp, ...patch } } },
            message => (error = message)
        )
    }

    function setGazeMode(mode: string) {
        void change({ gazeMode: mode as GazeMode })
    }

    function setDominantEye(side: string) {
        void change({ dominantEye: side as EyeSide })
    }

    /** Show one step of a dead zone drag at once, without saving it; the slider works in percent. */
    function previewDeadZone(percent: number) {
        if (!eye) return

        calibration.preview({ kind: 'eye', eye: { ...eye, widenDeadZone: percent / 100 } }, message => (error = message))
    }
</script>

{#if eye}
    <SettingGroup title={m.settings_group_eyes()}>
        <SettingBlock>
            <SettingRow label={m.settings_eye_gaze()} hint={m.settings_eye_gaze_hint()}>
                {#snippet children()}
                    <Segmented
                        bind:value={() => eye.gazeMode, setGazeMode}
                        aria-label={m.settings_eye_gaze()}
                        options={[
                            { value: 'independent', label: m.settings_eye_mode_independent() },
                            { value: 'fused', label: m.settings_eye_mode_fused() },
                            { value: 'dominant', label: m.settings_eye_mode_dominant() }
                        ]}
                    />
                {/snippet}
            </SettingRow>

            {#if eye.gazeMode === 'dominant'}
                <SettingRow label={m.settings_eye_dominant()}>
                    {#snippet children()}
                        <Segmented
                            bind:value={() => eye.dominantEye, setDominantEye}
                            aria-label={m.settings_eye_dominant()}
                            options={[
                                { value: 'left', label: m.calib_side_plain_left() },
                                { value: 'right', label: m.calib_side_plain_right() }
                            ]}
                        />
                    {/snippet}
                </SettingRow>
            {/if}
        </SettingBlock>

        {#if independent}
            <SettingBlock>
                <SettingRow label={m.settings_eye_clamp()} hint={m.settings_eye_clamp_hint()}>
                    {#snippet children({ labelId })}
                        <Switch
                            checked={eye.divergenceClamp.enabled}
                            aria-labelledby={labelId}
                            onCheckedChange={enabled => changeClamp({ enabled })}
                        />
                    {/snippet}
                </SettingRow>

                {#if clampOn}
                    <SettingRow label={m.settings_eye_convergence()}>
                        {#snippet children()}
                            <ValueSlider
                                value={eye.divergenceClamp.maxConvergeX}
                                min={0}
                                max={2}
                                step={0.05}
                                decimals={2}
                                aria-label={m.settings_eye_convergence()}
                                onInput={maxConvergeX => previewClamp({ maxConvergeX })}
                                onCommit={maxConvergeX => changeClamp({ maxConvergeX })}
                            />
                        {/snippet}
                    </SettingRow>

                    <SettingRow label={m.settings_eye_gap()}>
                        {#snippet children()}
                            <ValueSlider
                                value={eye.divergenceClamp.maxGapY}
                                min={0}
                                max={2}
                                step={0.05}
                                decimals={2}
                                aria-label={m.settings_eye_gap()}
                                onInput={maxGapY => previewClamp({ maxGapY })}
                                onCommit={maxGapY => changeClamp({ maxGapY })}
                            />
                        {/snippet}
                    </SettingRow>
                {/if}
            </SettingBlock>
        {/if}

        <SettingBlock>
            <SettingRow label={m.settings_eye_full_scale()} hint={m.settings_eye_full_scale_hint()}>
                {#snippet children()}
                    <ValueSlider
                        value={eye.gazeFullScaleDeg}
                        min={10}
                        max={60}
                        step={1}
                        suffix="°"
                        aria-label={m.settings_eye_full_scale()}
                        onCommit={gazeFullScaleDeg => change({ gazeFullScaleDeg })}
                    />
                {/snippet}
            </SettingRow>
        </SettingBlock>

        <SettingBlock>
            <SettingRow label={m.settings_eye_widen()} hint={m.settings_eye_widen_hint()}>
                {#snippet children({ labelId })}
                    <Switch checked={eye.widen} aria-labelledby={labelId} onCheckedChange={widen => change({ widen })} />
                {/snippet}
            </SettingRow>

            {#if eye.widen}
                <SettingRow label={m.settings_eye_widen_dead_zone()} hint={m.settings_eye_widen_dead_zone_hint()}>
                    {#snippet children()}
                        <ValueSlider
                            value={Math.round(eye.widenDeadZone * 100)}
                            min={WIDEN_DEAD_ZONE_RANGE[0] * 100}
                            max={WIDEN_DEAD_ZONE_RANGE[1] * 100}
                            step={5}
                            suffix="%"
                            aria-label={m.settings_eye_widen_dead_zone()}
                            onInput={previewDeadZone}
                            onCommit={percent => change({ widenDeadZone: percent / 100 })}
                        />
                    {/snippet}
                </SettingRow>
            {/if}
        </SettingBlock>

        <SettingBlock>
            <p class="note">{m.settings_eye_note()}</p>
        </SettingBlock>
    </SettingGroup>

    {#if error}
        <p class="error" role="alert">{error}</p>
    {/if}
{/if}

<style>
    .note {
        color: var(--ink-dim);
        font-size: var(--fs-sm);
    }

    .error {
        color: var(--warn);
        font-size: var(--fs-sm);
    }
</style>
