<script lang="ts">
    import { untrack } from 'svelte'
    import type { OutputSettings } from '$lib/api/types'
    import GuideButton from '$lib/components/shell/GuideButton.svelte'
    import { reveal } from '$lib/motion'
    import { m } from '$lib/paraglide/messages'
    import { settings } from '$lib/state/settings.svelte'
    import { tracking } from '$lib/state/tracking.svelte'
    import { tourTarget } from '$lib/tutorial/targets'
    import { NumberStepper, Switch, TextInput } from '$lib/ui'
    import ModuleEyesRow from './ModuleEyesRow.svelte'
    import SettingBlock from './SettingBlock.svelte'
    import SettingGroup from './SettingGroup.svelte'
    import SettingRow from './SettingRow.svelte'
    import { outputStatusText } from './outputStatus'

    const storedHost = $derived(tracking.state?.output.host)
    const storedPrefix = $derived(tracking.state?.output.prefix)

    // What is typed in the text fields; it is sent on blur or Enter, and follows the stored value while not focused
    let hostDraft = $state('')
    let prefixDraft = $state('')
    let hostFocused = $state(false)
    let prefixFocused = $state(false)

    // Read with untrack, so leaving a field does not reset it before the new value comes back
    $effect(() => {
        const host = storedHost

        if (host !== undefined && !untrack(() => hostFocused)) hostDraft = host
    })

    $effect(() => {
        const prefix = storedPrefix

        if (prefix !== undefined && !untrack(() => prefixFocused)) prefixDraft = prefix
    })

    /** Send the stored output with some fields changed. */
    async function change(patch: Partial<OutputSettings>): Promise<void> {
        if (tracking.state) await tracking.setOutput({ ...tracking.state.output, ...patch })
    }

    function setEnabled(enabled: boolean) {
        void change({ enabled })
    }

    function setPort(port: number) {
        void change({ port })
    }

    // Leaving a field sends it when it changed; a rejected value then goes back to the stored one
    async function commitHost() {
        hostFocused = false
        if (!tracking.state || hostDraft === tracking.state.output.host) return

        await change({ host: hostDraft })
        hostDraft = tracking.state?.output.host ?? hostDraft
    }

    async function commitPrefix() {
        prefixFocused = false
        if (!tracking.state || prefixDraft === tracking.state.output.prefix) return

        await change({ prefix: prefixDraft })
        prefixDraft = tracking.state?.output.prefix ?? prefixDraft
    }

    // Enter ends the edit the same way leaving the field does
    function blurOnEnter(event: KeyboardEvent) {
        if (event.key === 'Enter') (event.currentTarget as HTMLInputElement).blur()
    }
</script>

<SettingGroup title={m.track_output_heading()}>
    {#if tracking.state}
        {@const output = tracking.state.output}
        {@const status = tracking.state.outputStatus}

        <SettingRow label={m.track_output_enable()} hint={m.track_output_enable_hint()}>
            {#snippet children({ labelId })}
                <GuideButton id="vrcft" />

                <Switch
                    checked={output.enabled}
                    aria-labelledby={labelId}
                    onCheckedChange={setEnabled}
                    {@attach tourTarget('output', '.setting')}
                />
            {/snippet}
        </SettingRow>

        <!-- Without an eye model nothing goes to the eyes, and another module may be tracking them -->
        <ModuleEyesRow needed={output.enabled && tracking.state.eye.modelId !== null} />

        <SettingRow label={m.track_output_host()} hint={m.track_output_host_hint()}>
            {#snippet children({ labelId })}
                <div class="text">
                    <TextInput
                        bind:value={hostDraft}
                        aria-labelledby={labelId}
                        autocomplete="off"
                        spellcheck="false"
                        onfocus={() => (hostFocused = true)}
                        onblur={commitHost}
                        onkeydown={blurOnEnter}
                    />
                </div>
            {/snippet}
        </SettingRow>

        <SettingRow label={m.track_output_port()} hint={m.track_output_port_hint()}>
            {#snippet children({ labelId })}
                <NumberStepper
                    value={output.port}
                    min={1}
                    max={65535}
                    step={1}
                    aria-label={m.track_output_port()}
                    decreaseLabel={m.calib_step_decrease()}
                    increaseLabel={m.calib_step_increase()}
                    onCommit={setPort}
                />
            {/snippet}
        </SettingRow>

        {#if settings.value.developerMode}
            <div class="setting" transition:reveal>
                <SettingRow label={m.track_output_prefix()} hint={m.track_output_prefix_hint()} developer>
                    {#snippet children({ labelId })}
                        <div class="text">
                            <TextInput
                                bind:value={prefixDraft}
                                aria-labelledby={labelId}
                                autocomplete="off"
                                spellcheck="false"
                                onfocus={() => (prefixFocused = true)}
                                onblur={commitPrefix}
                                onkeydown={blurOnEnter}
                            />
                        </div>
                    {/snippet}
                </SettingRow>
            </div>
        {/if}

        {#if output.enabled}
            <div class="setting" transition:reveal>
                <SettingBlock>
                    <p class="status" role="status">{outputStatusText(output, status)}</p>
                </SettingBlock>
            </div>
        {/if}

        {#if tracking.error && tracking.errorSlot === 'output'}
            <p class="error" role="alert" transition:reveal>{tracking.error}</p>
        {/if}
    {:else}
        <p class="note">{m.track_status_loading()}</p>
    {/if}
</SettingGroup>

<style>
    .note {
        color: var(--ink-dim);
    }

    .text {
        width: 14rem;
    }

    .status {
        margin: 0;
        color: var(--ink-dim);
        font-size: var(--fs-sm);
    }

    .error {
        color: var(--bad);
        font-size: var(--fs-sm);
    }
</style>
