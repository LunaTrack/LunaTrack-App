<script lang="ts">
    import type { CaptureView, ConfigItem } from '$lib/api/types'
    import { CP, frameRateLabel, paramBlockLabel } from '$lib/components/settings/params'
    import SettingRow from '$lib/components/settings/SettingRow.svelte'
    import { debounce } from '$lib/debounce'
    import { reveal } from '$lib/motion'
    import { m } from '$lib/paraglide/messages'
    import { TARGET_GLOBAL } from '$lib/state/config'
    import { config } from '$lib/state/config.svelte'
    import {
        customFpsRange,
        customFpsSeed,
        FPS_CUSTOM,
        FPS_LOCKED_MAX,
        fpsSegment,
        lastCustomFps,
        rememberCustomFps
    } from '$lib/state/turbo'
    import { Collapsible, NumberStepper, Segmented, Switch } from '$lib/ui'
    import { frameRateKeys } from './panelParams'
    import RiskDialog from './RiskDialog.svelte'

    interface Props {
        /** Camera 0 to 2. */
        camera: number
        capture: CaptureView | null
    }

    let { camera, capture }: Props = $props()

    /** A stepper that is still being pressed sends once it rests this long, since every send restarts capture. */
    const CUSTOM_SETTLE_MS = 600

    const store = config.capture

    const read = (param: number) => store.numeric(param, camera)

    const turbo = $derived(store.numeric(CP.TURBO_ENABLE, TARGET_GLOBAL) !== 0)
    const target = $derived(read(CP.FPS_TARGET))
    const unlocked = $derived(read(CP.FPS_UNLOCK) !== 0)
    const rate = $derived(read(CP.FRAME_RATE))
    const rateMax = $derived(read(CP.FRAME_RATE_MAX))
    const readout = $derived(read(CP.READOUT_MODE))
    const range = $derived(customFpsRange(unlocked, rateMax))

    // The change stops capture and starts it again, which the device only does from these two states.
    const captureOk = $derived(capture === 'stopped' || capture === 'running')

    let busy = $state(false)
    let failure = $state<string | null>(null)

    // Custom is also what the user picked while the target still equals a preset, so the stepper stays on screen.
    let customPicked = $state(false)

    // The stepper's value while its presses wait to be sent.
    let typed = $state<number | null>(null)

    let dangerOpen = $state(false)
    let asking = $state(false)

    const off = $derived(!turbo || !captureOk || busy)
    const segment = $derived(customPicked ? FPS_CUSTOM : fpsSegment(target))

    // A Standard camera has no ceiling to name; a turbo camera says how far this field of view goes.
    const status = $derived.by(() => {
        if (rate <= 0) return null

        const running = frameRateLabel(rate)

        if (!turbo || target === 0 || readout === 0 || rateMax <= 0) return m.tracking_fps_running({ fps: running })

        const view = read(CP.ROI_SCALE) === 1 ? m.config_roi_scale_zoom() : m.config_roi_scale_wide()

        return m.tracking_fps_running_max({ fps: running, max: Math.floor(rateMax / 100), view })
    })

    const options = $derived([
        { value: '0', label: m.tracking_fps_standard() },
        { value: '30', label: '30' },
        { value: '45', label: '45' },
        { value: '60', label: '60' },
        { value: FPS_CUSTOM, label: m.tracking_fps_custom() }
    ])

    /** Send values that need capture stopped, then read what they did to the frame rate. */
    async function send(items: ConfigItem[]) {
        busy = true
        failure = null

        const error = await store.setRestarting(items)
        failure = error?.text ?? null

        // A refused Custom leaves the target where it was, and the control with it.
        if (error !== null) customPicked = false

        await store.refresh(frameRateKeys([camera]))

        busy = false
    }

    function setTarget(fps: number) {
        return send([{ param: CP.FPS_TARGET, target: camera, value: fps }])
    }

    const sendCustom = debounce((fps: number) => {
        void setTarget(fps).then(() => (typed = null))
    }, CUSTOM_SETTLE_MS)

    // A press still waiting when the camera tab goes away is not lost.
    $effect(() => () => sendCustom.flush())

    function pick(key: string) {
        sendCustom.cancel()
        typed = null

        if (key === FPS_CUSTOM) {
            const seed = customFpsSeed(lastCustomFps(camera), target, range)

            // Shown at once, since the request restarts capture and takes a while
            customPicked = true
            typed = seed

            void setTarget(seed).then(() => (typed = null))
        } else {
            customPicked = false
            void setTarget(Number(key))
        }
    }

    function commitCustom(fps: number) {
        typed = fps

        rememberCustomFps(camera, fps)
        sendCustom(fps)
    }

    /** Turning the unlock on asks first; turning it off takes a target above 60 down with it, in the same request. */
    function requestUnlock(next: boolean) {
        if (next) {
            asking = true

            return
        }

        const items: ConfigItem[] = [{ param: CP.FPS_UNLOCK, target: camera, value: 0 }]
        if (target > FPS_LOCKED_MAX) items.push({ param: CP.FPS_TARGET, target: camera, value: FPS_LOCKED_MAX })

        void send(items)
    }
</script>

<div class="rows">
    {#if !turbo}
        <p class="hint" transition:reveal>{m.tracking_fps_needs_turbo()}</p>
    {:else if !captureOk}
        <p class="hint" transition:reveal>{paramBlockLabel('stopCapture')}</p>
    {/if}

    <div class="choice">
        <Segmented bind:value={() => segment, key => pick(key)} disabled={off} aria-label={m.config_fps_target()} {options} />
    </div>

    {#if segment === FPS_CUSTOM}
        <div transition:reveal>
            <SettingRow label={m.config_fps_target()}>
                {#snippet children()}
                    <NumberStepper
                        value={typed ?? target}
                        min={range.min}
                        max={range.max}
                        step={1}
                        suffix="fps"
                        disabled={off}
                        aria-label={m.config_fps_target()}
                        decreaseLabel={m.config_decrease({ name: m.config_fps_target() })}
                        increaseLabel={m.config_increase({ name: m.config_fps_target() })}
                        onCommit={commitCustom}
                    />
                {/snippet}
            </SettingRow>
        </div>
    {/if}

    {#if status !== null}
        <p class="status num" transition:reveal>{status}</p>
    {/if}

    {#if failure !== null}
        <p class="error" role="alert" transition:reveal>{failure}</p>
    {/if}

    <Collapsible chevron="end" bind:open={dangerOpen}>
        {#snippet title()}{m.tracking_fps_danger()}{/snippet}

        <div class="rows">
            <SettingRow label={m.config_fps_unlock()} hint={m.config_fps_unlock_hint()}>
                {#snippet children({ labelId })}
                    <Switch bind:checked={() => unlocked, next => requestUnlock(next)} disabled={off} aria-labelledby={labelId} />
                {/snippet}
            </SettingRow>
        </div>
    </Collapsible>
</div>

<RiskDialog
    bind:open={asking}
    title={m.config_fps_unlock_title()}
    intro={m.config_fps_unlock_intro()}
    risks={[m.config_fps_unlock_corrupt(), m.config_fps_unlock_fault(), m.config_fps_unlock_wifi(), m.config_fps_unlock_timing()]}
    confirmLabel={m.config_fps_unlock_confirm()}
    danger
    onconfirm={() => void send([{ param: CP.FPS_UNLOCK, target: camera, value: 1 }])}
/>

<style>
    .rows {
        display: flex;
        flex-direction: column;
        gap: var(--s-3);
        padding-bottom: var(--s-1);
    }

    /* The five choices share the panel's width, and give up their padding before their labels clip */
    .choice :global(.lt-segmented) {
        display: flex;
    }

    .choice :global(.lt-segment) {
        flex: 1 1 auto;
        padding-inline: var(--s-1);
    }

    .hint {
        color: var(--ink-faint);
        font-size: var(--fs-sm);
    }

    .status {
        color: var(--ink-dim);
        font-size: var(--fs-sm);
    }

    .error {
        color: var(--bad);
        font-size: var(--fs-sm);
    }
</style>
