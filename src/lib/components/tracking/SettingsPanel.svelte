<script lang="ts">
    import { untrack } from 'svelte'
    import ConfigActions from '$lib/components/settings/ConfigActions.svelte'
    import { CP, paramBlock, turboOptions } from '$lib/components/settings/params'
    import ParamRows from '$lib/components/settings/ParamRows.svelte'
    import RawRegForm from '$lib/components/settings/RawRegForm.svelte'
    import SettingRow from '$lib/components/settings/SettingRow.svelte'
    import UnsavedDialog from '$lib/components/settings/UnsavedDialog.svelte'
    import { m } from '$lib/paraglide/messages'
    import { client } from '$lib/state/client.svelte'
    import { captureOf, PARAM_WILDCARD, TARGET_GLOBAL } from '$lib/state/config'
    import { config, ConfigDraft, paramSpecs } from '$lib/state/config.svelte'
    import { ROTATION_RANGE, ZOOM_RANGE } from '$lib/state/settings'
    import { settings } from '$lib/state/settings.svelte'
    import { Collapsible, ConfirmButton, NumberStepper, Segmented, Separator } from '$lib/ui'
    import {
        CAMERA_DEV_APPLIED,
        CAMERA_DEV_READ_ONLY,
        CAMERA_IMMEDIATE_PARAMS,
        captureParams,
        EXPOSURE_PARAMS,
        IMAGE_PARAMS,
        resetItems,
        SENSOR_PARAMS
    } from './panelParams'
    import FrameRateGroup from './FrameRateGroup.svelte'
    import { selectionOf, targetKeyOf } from './targets'
    import TurboRow from './TurboRow.svelte'

    interface Props {
        /** The camera the panel shows (0 to 2), or null for the settings every camera shares. */
        selected: number | null
        /** Names of cameras 0 to 2. */
        titles: string[]
    }

    let { selected = $bindable(), titles }: Props = $props()

    /** How often the figures the automatic exposure changes are read again. */
    const ACTUAL_POLL_MS = 1000

    const store = config.capture

    let guard = $state<UnsavedDialog>()

    // Changing target asks about any edits first, so one draft only ever holds the shown target's.
    const draft = new ConfigDraft(store)

    const capture = $derived(captureOf(client.session))

    // What the effects below ask: a start or stop of capture must not reload the form and drop its error.
    const connected = $derived(capture !== null)
    const developer = $derived(settings.value.developerMode)

    // Only read where a camera is selected; the fallback keeps the types simple for the All target.
    const camera = $derived(selected ?? 0)
    const aecOn = $derived(store.numeric(CP.AEC_ENABLE, camera, 1) !== 0)
    const view = $derived(settings.value.cameraViews[camera])

    const heading = $derived(
        selected === null ? m.config_capture_title() : m.tracking_settings_title({ camera: titles[selected] })
    )

    const targets = $derived([
        { value: 'all', label: m.tracking_target_all() },
        { value: 'left', label: m.tracking_target_left() },
        { value: 'right', label: m.tracking_target_right() },
        { value: 'lower', label: m.tracking_target_lower() }
    ])

    // The frame rate, exposure and the view are what is worth a look first; the rest opens on demand.
    let frameRateOpen = $state(true)
    let exposureOpen = $state(true)
    let imageOpen = $state(false)
    let sensorOpen = $state(false)
    let viewOpen = $state(true)

    // The edits outlast a dropped connection, but they belong to one device. Untracked: only a new device counts.
    let draftDevice: string | null = null

    $effect(() => {
        const next = client.session?.deviceId ?? null

        untrack(() => {
            if (next === null) return

            if (draftDevice !== null && draftDevice !== next) draft.discard()

            draftDevice = next
        })
    })

    // Nothing to read while no device is connected, and a failure of an earlier page means nothing here.
    $effect(() => {
        if (!connected) return

        return store.acquire()
    })

    // Only the shown camera's figures are read: the others are not on screen.
    $effect(() => {
        if (selected === null || !connected) return

        const target = selected
        const read = () =>
            void store.refresh([
                { param: CP.ACTUAL_EXPOSURE_US, target },
                { param: CP.ACTUAL_GAIN, target }
            ])

        untrack(read)

        const timer = setInterval(read, ACTUAL_POLL_MS)

        return () => clearInterval(timer)
    })

    /** What Reset writes for the shown target: what the panel shows and the device takes right now. */
    const resets = $derived(
        resetItems(
            selected === null ? captureParams(developer) : [...CAMERA_IMMEDIATE_PARAMS, ...(developer ? CAMERA_DEV_APPLIED : [])],
            selected ?? TARGET_GLOBAL,
            param => paramSpecs.of('capture', param),
            spec =>
                paramBlock('capture', spec, capture, {
                    aecOn,
                    ...turboOptions(store.numeric.bind(store), selected ?? TARGET_GLOBAL)
                }) !== null
        )
    )

    // The default becomes what is in effect, and Save on device is what makes it last.
    async function resetTarget() {
        draft.discard()

        await store.apply(resets)
    }

    /**
     * Show another target, once any edits of this one are dealt with. The tiles change it through here too.
     *
     * @param next The camera, or null for the settings every camera shares.
     */
    export function choose(next: number | null): void {
        if (next === selected) return

        guard?.leave(() => (selected = next))
    }
</script>

<aside class="panel" aria-label={m.tracking_panel_label()}>
    <div class="head">
        <div class="target">
            <Segmented
                bind:value={() => targetKeyOf(selected), key => choose(selectionOf(key))}
                aria-label={m.tracking_target_label()}
                options={targets}
            />
        </div>

        <h2>{heading}</h2>

        <Separator />
    </div>

    <div class="body">
        {#if capture === null}
            <p class="note">{m.tracking_settings_unavailable()}</p>

            {#if selected !== null}
                <Separator />
            {/if}
        {:else if selected === null}
            <div class="rows">
                <TurboRow {capture} disabled={draft.pending} />

                <ParamRows
                    domain="capture"
                    {store}
                    params={captureParams(developer)}
                    target={() => TARGET_GLOBAL}
                    read={(param, target) => draft.value(param, target)}
                    write={(param, target, value) => draft.edit(param, target, value)}
                    disabled={draft.pending}
                    {capture}
                />
            </div>
        {:else}
            <Collapsible chevron="end" bind:open={frameRateOpen}>
                {#snippet title()}{m.tracking_section_frame_rate()}{/snippet}

                <!-- Keyed: the choice in progress belongs to the camera it was made for -->
                {#key camera}
                    <FrameRateGroup {camera} {capture} />
                {/key}
            </Collapsible>

            <Separator />

            <Collapsible chevron="end" bind:open={exposureOpen}>
                {#snippet title()}{m.tracking_section_exposure()}{/snippet}

                <div class="rows">
                    <ParamRows
                        domain="capture"
                        {store}
                        params={[...EXPOSURE_PARAMS]}
                        target={() => camera}
                        read={(param, target) => store.value(param, target)}
                        write={(param, target, value) => store.setLive(target, [{ param, target, value }])}
                        {capture}
                        {aecOn}
                    />
                </div>
            </Collapsible>

            <Separator />

            <Collapsible chevron="end" bind:open={imageOpen}>
                {#snippet title()}{m.tracking_section_image()}{/snippet}

                <div class="rows">
                    <ParamRows
                        domain="capture"
                        {store}
                        params={[...IMAGE_PARAMS]}
                        target={() => camera}
                        read={(param, target) => store.value(param, target)}
                        write={(param, target, value) => store.setLive(target, [{ param, target, value }])}
                        {capture}
                        {aecOn}
                    />
                </div>
            </Collapsible>

            <Separator />

            <Collapsible chevron="end" bind:open={sensorOpen}>
                {#snippet title()}{m.tracking_section_sensor()}{/snippet}

                <div class="rows">
                    <ParamRows
                        domain="capture"
                        {store}
                        params={[...SENSOR_PARAMS]}
                        target={() => camera}
                        read={(param, target) => store.value(param, target)}
                        write={(param, target, value) => store.setLive(target, [{ param, target, value }])}
                        {capture}
                        {aecOn}
                    />

                    {#if developer}
                        <ParamRows
                            domain="capture"
                            {store}
                            params={CAMERA_DEV_APPLIED}
                            target={() => camera}
                            read={(param, target) => draft.value(param, target)}
                            write={(param, target, value) => draft.edit(param, target, value)}
                            disabled={draft.pending}
                            {capture}
                        />

                        <ParamRows
                            domain="capture"
                            {store}
                            params={CAMERA_DEV_READ_ONLY}
                            target={() => camera}
                            read={(param, target) => store.value(param, target)}
                            write={() => {}}
                            {capture}
                        />

                        <!-- Keyed: a result or a half-typed register belongs to the camera it was typed for -->
                        {#key camera}
                            <RawRegForm {camera} />
                        {/key}
                    {/if}
                </div>
            </Collapsible>

            <Separator />
        {/if}

        <!-- Local to this PC: it needs no device -->
        {#if selected !== null}
            <Collapsible chevron="end" bind:open={viewOpen}>
                {#snippet title()}{m.config_group_view()}{/snippet}

                <div class="rows">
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

                    <!-- Intended: the tracking models read the camera as this view shows it -->
                    <p class="hint">{m.config_view_tracking_hint()}</p>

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
                </div>
            </Collapsible>
        {/if}
    </div>

    {#if capture !== null}
        <Separator />

        <div class="foot">
            <!-- Keyed: a "Saved" note belongs to the target it was saved for -->
            {#key selected}
                <ConfigActions
                    {store}
                    {draft}
                    fill
                    showApply={selected === null || developer}
                    saveKeys={[{ param: PARAM_WILDCARD, target: selected ?? TARGET_GLOBAL }]}
                >
                    {#snippet extra()}
                        <ConfirmButton
                            size="md"
                            label={m.tracking_reset()}
                            confirmLabel={m.tracking_reset_confirm()}
                            disabled={draft.pending || resets.length === 0}
                            onConfirm={resetTarget}
                        />
                    {/snippet}
                </ConfigActions>
            {/key}
        </div>
    {/if}
</aside>

<UnsavedDialog bind:this={guard} {store} {draft} saveKeys={[{ param: PARAM_WILDCARD, target: selected ?? TARGET_GLOBAL }]} />

<style>
    .panel {
        display: flex;
        flex-direction: column;
        height: 100%;
        background: var(--dusk);
        color: var(--ink);
    }

    .head {
        flex: none;
        display: grid;
        gap: var(--s-3);
        padding: var(--s-4) var(--s-4) 0;
    }

    /* The four choices share the panel's width, and give up their padding before their labels clip */
    .target :global(.lt-segmented) {
        display: flex;
    }

    .target :global(.lt-segment) {
        flex: 1 1 auto;
        padding-inline: var(--s-1);
    }

    h2 {
        margin-top: var(--s-3);
        font-size: var(--fs-xl);
    }

    /* The panel scrolls by itself, so Save and Reset stay in reach */
    .body {
        flex: 1;
        min-height: 0;
        display: grid;
        align-content: start;
        gap: var(--s-3);
        padding: var(--s-3) var(--s-4) var(--s-4);
        overflow-y: auto;
    }

    .body :global(.lt-collapsible-trigger) {
        color: var(--ink);
        font-weight: 500;
    }

    .rows {
        display: grid;
        gap: var(--s-3);
        padding-bottom: var(--s-1);
    }

    .foot {
        flex: none;
        padding: var(--s-3) var(--s-4) var(--s-4);
    }

    .note,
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
</style>
