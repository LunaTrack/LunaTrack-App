<script lang="ts">
    import ConfigActions from '$lib/components/settings/ConfigActions.svelte'
    import { CP, paramsOf } from '$lib/components/settings/params'
    import ParamRows from '$lib/components/settings/ParamRows.svelte'
    import RawRegForm from '$lib/components/settings/RawRegForm.svelte'
    import SettingRow from '$lib/components/settings/SettingRow.svelte'
    import { m } from '$lib/paraglide/messages'
    import { client } from '$lib/state/client.svelte'
    import { captureOf, PARAM_WILDCARD } from '$lib/state/config'
    import { config, ConfigDraft } from '$lib/state/config.svelte'
    import { viewHold } from '$lib/state/frames.svelte'
    import { OwnCapture } from '$lib/state/ownCapture.svelte'
    import { ROTATION_RANGE, ZOOM_RANGE } from '$lib/state/settings'
    import { settings } from '$lib/state/settings.svelte'
    import { Button, Dialog, NumberStepper } from '$lib/ui'
    import CameraView from './CameraView.svelte'

    let { camera, title, open = $bindable() }: { camera: number; title: string; open: boolean } = $props()

    /** How often the figures the automatic exposure changes are read again. */
    const ACTUAL_POLL_MS = 1000

    const store = config.capture
    const draft = new ConfigDraft(store)
    const own = new OwnCapture()

    const capture = $derived(captureOf(client.session))
    const developer = $derived(settings.value.developerMode)
    const aecOn = $derived(store.numeric(CP.AEC_ENABLE, camera, 1) !== 0)
    const view = $derived(settings.value.cameraViews[camera])

    const immediate = paramsOf('capture', 'camera', 'immediate', false)
    const devApplied = paramsOf('capture', 'camera', 'apply', true)
    const devReadOnly = paramsOf('capture', 'camera', 'readOnly', true)

    $effect(() => store.acquire())
    $effect(() => viewHold.hold())

    $effect(() => {
        const timer = setInterval(() => {
            void store.refresh([
                { param: CP.ACTUAL_EXPOSURE_US, target: camera },
                { param: CP.ACTUAL_GAIN, target: camera }
            ])
        }, ACTUAL_POLL_MS)

        return () => clearInterval(timer)
    })

    // Capture started for this preview ends with it.
    $effect(() => () => void own.stop())
</script>

<Dialog extraWide bind:open title={m.config_camera_title({ camera: title })}>
    <div class="layout">
        <div class="preview">
            <CameraView stream={camera} label={title} solo />

            {#if capture === 'stopped'}
                <Button variant="secondary" size="sm" disabled={own.pending} onclick={() => own.start()}>
                    {m.config_preview_start()}
                </Button>
            {:else if own.started}
                <Button variant="secondary" size="sm" disabled={own.pending} onclick={() => own.stop()}>
                    {m.config_preview_stop()}
                </Button>
            {/if}

            {#if own.error !== null}
                <p class="error" role="alert">{own.error}</p>
            {/if}
        </div>

        <div class="form">
            <section>
                <ParamRows
                    domain="capture"
                    {store}
                    params={immediate}
                    target={() => camera}
                    read={(param, target) => store.value(param, target)}
                    write={(param, target, value) => store.setLive(target, [{ param, target, value }])}
                    {capture}
                    {aecOn}
                />
            </section>

            <section>
                <h3>{m.config_group_view()}</h3>
                <p class="hint">{m.config_group_view_hint()}</p>

                <SettingRow label={m.config_view_rotation()}>
                    {#snippet children()}
                        <NumberStepper
                            value={view.rotationDeg}
                            min={ROTATION_RANGE.min}
                            max={ROTATION_RANGE.max}
                            step={1}
                            suffix="°"
                            aria-label={m.config_view_rotation()}
                            decreaseLabel={m.config_decrease({ name: m.config_view_rotation() })}
                            increaseLabel={m.config_increase({ name: m.config_view_rotation() })}
                            onCommit={rotationDeg => void settings.setCameraView(camera, { rotationDeg })}
                        />
                    {/snippet}
                </SettingRow>

                <SettingRow label={m.config_view_zoom()}>
                    {#snippet children()}
                        <NumberStepper
                            value={view.zoomPercent}
                            min={ZOOM_RANGE.min}
                            max={ZOOM_RANGE.max}
                            step={5}
                            suffix="%"
                            aria-label={m.config_view_zoom()}
                            decreaseLabel={m.config_decrease({ name: m.config_view_zoom() })}
                            increaseLabel={m.config_increase({ name: m.config_view_zoom() })}
                            onCommit={zoomPercent => void settings.setCameraView(camera, { zoomPercent })}
                        />
                    {/snippet}
                </SettingRow>

                <SettingRow label={m.config_view_pad()} hint={m.config_view_pad_hint()}>
                    {#snippet children({ labelId })}
                        <input
                            type="color"
                            class="color"
                            value={view.padColor}
                            aria-labelledby={labelId}
                            onchange={event => void settings.setCameraView(camera, { padColor: event.currentTarget.value })}
                        />
                    {/snippet}
                </SettingRow>
            </section>

            {#if developer}
                <section>
                    <ParamRows
                        domain="capture"
                        {store}
                        params={devApplied}
                        target={() => camera}
                        read={(param, target) => draft.value(param, target)}
                        write={(param, target, value) => draft.edit(param, target, value)}
                        disabled={draft.pending}
                        {capture}
                    />
                    <ParamRows
                        domain="capture"
                        {store}
                        params={devReadOnly}
                        target={() => camera}
                        read={(param, target) => store.value(param, target)}
                        write={() => {}}
                        {capture}
                    />
                    <RawRegForm {camera} />
                </section>
            {/if}

            <ConfigActions
                {store}
                {draft}
                showApply={developer}
                saveKeys={[{ param: PARAM_WILDCARD, target: camera }]}
                saveHint={m.config_save_camera_hint({ camera: title })}
            />
        </div>
    </div>
</Dialog>

<style>
    .layout {
        display: grid;
        grid-template-columns: minmax(0, 1fr) minmax(24rem, 1fr);
        gap: var(--s-6);
        align-items: start;
        color: var(--ink);
    }

    /* The picture stays in view while the settings beside it scroll, and its height leaves room for the dialog around it */
    .preview {
        position: sticky;
        top: 0;
        justify-self: center;
        width: min(100%, calc(100vh - 14rem));
        display: grid;
        justify-items: start;
        gap: var(--s-2);
    }

    .form {
        display: grid;
        gap: var(--s-6);
    }

    section {
        display: grid;
        gap: var(--s-3);
    }

    h3 {
        color: var(--ink-dim);
        font-family: var(--font-body);
        font-size: var(--fs-sm);
        font-weight: 500;
        letter-spacing: 0;
    }

    .hint {
        color: var(--ink-faint);
        font-size: var(--fs-sm);
    }

    .color {
        width: 2.5rem;
        height: 1.75rem;
        padding: 0;
        border: 0;
        border-radius: var(--r-control);
        background: none;
    }

    .error {
        color: var(--bad);
        font-size: var(--fs-sm);
    }
</style>
