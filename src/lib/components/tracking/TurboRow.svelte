<script lang="ts">
    import type { CaptureView } from '$lib/api/types'
    import { CP, paramBlockLabel } from '$lib/components/settings/params'
    import SettingRow from '$lib/components/settings/SettingRow.svelte'
    import { reveal } from '$lib/motion'
    import { m } from '$lib/paraglide/messages'
    import { TARGET_GLOBAL } from '$lib/state/config'
    import { config } from '$lib/state/config.svelte'
    import { STREAM_COUNT } from '$lib/state/frames.svelte'
    import { acknowledgeTurbo, turboAcknowledged } from '$lib/state/turbo'
    import { Switch } from '$lib/ui'
    import { turboKeys } from './panelParams'
    import RiskDialog from './RiskDialog.svelte'

    interface Props {
        capture: CaptureView | null
        /** Whether an Apply of the form is running. */
        disabled?: boolean
    }

    let { capture, disabled = false }: Props = $props()

    const store = config.capture

    const cameras = Array.from({ length: STREAM_COUNT }, (_, camera) => camera)

    let asking = $state(false)
    let busy = $state(false)
    let failure = $state<string | null>(null)

    const on = $derived(store.numeric(CP.TURBO_ENABLE, TARGET_GLOBAL) !== 0)

    // The change stops capture and starts it again, which the device only does from these two states.
    const allowed = $derived(capture === 'stopped' || capture === 'running')
    const off = $derived(disabled || busy || !allowed || store.value(CP.TURBO_ENABLE, TARGET_GLOBAL) === undefined)

    /** Turn turbo mode on or off, then read what it changed: the frame rates of every camera and the camera clock. */
    async function set(next: boolean) {
        busy = true
        failure = null

        const error = await store.setRestarting([{ param: CP.TURBO_ENABLE, target: TARGET_GLOBAL, value: next ? 1 : 0 }])
        failure = error?.text ?? null

        await store.refresh(turboKeys(cameras))

        busy = false
    }

    /** The first time on this PC, turning it on asks first: it has costs the user may not expect. */
    function request(next: boolean) {
        if (next && !turboAcknowledged()) asking = true
        else void set(next)
    }

    function confirm() {
        acknowledgeTurbo()
        void set(true)
    }
</script>

<SettingRow label={m.config_turbo()} hint={allowed ? m.config_turbo_hint() : paramBlockLabel('stopCapture')}>
    {#snippet children({ labelId })}
        <Switch bind:checked={() => on, next => request(next)} disabled={off} aria-labelledby={labelId} />
    {/snippet}
</SettingRow>

{#if failure !== null}
    <p class="error" role="alert" transition:reveal>{failure}</p>
{/if}

<RiskDialog
    bind:open={asking}
    title={m.config_turbo_warning_title()}
    intro={m.config_turbo_warning_intro()}
    risks={[m.config_turbo_warning_power(), m.config_turbo_warning_load(), m.config_turbo_warning_wifi()]}
    confirmLabel={m.config_turbo_confirm()}
    onconfirm={confirm}
/>

<style>
    .error {
        color: var(--bad);
        font-size: var(--fs-sm);
    }
</style>
