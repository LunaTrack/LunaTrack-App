<script lang="ts">
    import RotateCcw from '@lucide/svelte/icons/rotate-ccw'
    import { untrack } from 'svelte'
    import ConfigActions from '$lib/components/settings/ConfigActions.svelte'
    import { CP, paramBlock, turboOptions } from '$lib/components/settings/params'
    import ParamRows from '$lib/components/settings/ParamRows.svelte'
    import RawRegForm from '$lib/components/settings/RawRegForm.svelte'
    import UnsavedDialog from '$lib/components/settings/UnsavedDialog.svelte'
    import { m } from '$lib/paraglide/messages'
    import { client } from '$lib/state/client.svelte'
    import { captureOf, TARGET_GLOBAL } from '$lib/state/config'
    import { config, ConfigDraft, paramSpecs } from '$lib/state/config.svelte'
    import { place } from '$lib/state/place.svelte'
    import { profile } from '$lib/state/profile.svelte'
    import { settings } from '$lib/state/settings.svelte'
    import { tutorial } from '$lib/state/tutorial.svelte'
    import { tourTarget } from '$lib/tutorial/targets'
    import { Button, ConfirmButton, Collapsible, Segmented, Separator } from '$lib/ui'
    import {
        CAMERA_DEV_APPLIED,
        CAMERA_DEV_LIVE,
        CAMERA_DEV_READ_ONLY,
        CAMERA_IMMEDIATE_PARAMS,
        captureLiveParams,
        captureParams,
        EXPOSURE_PARAMS,
        IMAGE_PARAMS,
        resetItems
    } from './panelParams'
    import FrameRateGroup from './FrameRateGroup.svelte'
    import ProfileBar from './ProfileBar.svelte'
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

    const heading = $derived(
        selected === null ? m.config_capture_title() : m.tracking_settings_title({ camera: titles[selected] })
    )

    const targets = $derived([
        { value: 'all', label: m.tracking_target_all() },
        { value: 'left', label: m.tracking_target_left() },
        { value: 'right', label: m.tracking_target_right() },
        { value: 'lower', label: m.tracking_target_lower() }
    ])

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

    // The tutorial shows what can be tuned for each camera, starting with the first
    const toured = $derived(tutorial.instruction?.target === 'cameraSettings')

    $effect(() => {
        if (toured) untrack(() => choose(0))
    })

    /** What Reset writes for the shown target: what the panel shows and the device takes right now. */
    const resets = $derived(
        resetItems(
            selected === null
                ? [...captureLiveParams(developer), ...captureParams(developer)]
                : [...CAMERA_IMMEDIATE_PARAMS, ...(developer ? [...CAMERA_DEV_LIVE, ...CAMERA_DEV_APPLIED] : [])],
            selected ?? TARGET_GLOBAL,
            param => paramSpecs.of('capture', param),
            spec =>
                paramBlock('capture', spec, capture, {
                    aecOn,
                    ...turboOptions(store.numeric.bind(store), selected ?? TARGET_GLOBAL)
                }) !== null
        )
    )

    // The default becomes what is in effect and this PC's setting; Save to device makes it the device's own.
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

<aside class="panel" aria-label={m.tracking_panel_label()} {@attach tourTarget('cameraSettings')}>
    <div class="head">
        <div class="target">
            <Segmented
                bind:value={() => targetKeyOf(selected), key => choose(selectionOf(key))}
                aria-label={m.tracking_target_label()}
                options={targets}
            />
        </div>

        {#key heading}
            <h2>{heading}</h2>
        {/key}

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
                    params={captureLiveParams(developer)}
                    target={() => TARGET_GLOBAL}
                    read={(param, target) => store.value(param, target)}
                    write={(param, target, value) => store.setLive(target, [{ param, target, value }])}
                    {capture}
                />

                <!-- The camera clock sets the sensors' timing, so it waits for Apply -->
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
            <Collapsible chevron="end" bind:open={place.cameraSections.frameRate}>
                {#snippet title()}{m.tracking_section_frame_rate()}{/snippet}

                <!-- Keyed: the choice in progress belongs to the camera it was made for -->
                {#key camera}
                    <FrameRateGroup {camera} {capture} />
                {/key}
            </Collapsible>

            <Separator />

            <Collapsible chevron="end" bind:open={place.cameraSections.exposure}>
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

            <Collapsible chevron="end" bind:open={place.cameraSections.image}>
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

            {#if developer}
                <Separator />

                <Collapsible chevron="end" bind:open={place.cameraSections.sensor}>
                    {#snippet title()}{m.tracking_section_sensor()}{/snippet}

                    <div class="rows">
                        <ParamRows
                            domain="capture"
                            {store}
                            params={CAMERA_DEV_LIVE}
                            target={() => camera}
                            read={(param, target) => store.value(param, target)}
                            write={(param, target, value) => store.setLive(target, [{ param, target, value }])}
                            {capture}
                        />

                        <!-- The blanking sets the sensor's timing, so it waits for Apply -->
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
                    </div>
                </Collapsible>

                <Separator />
            {/if}
        {/if}
    </div>

    {#if capture !== null}
        <Separator />

        <div class="foot">
            <!-- Every change is this PC's setting at once; only the sensor timing of developer mode waits for Apply -->
            {#key selected}
                <ConfigActions {store} {draft} fill showApply={developer}>
                    {#snippet extra()}
                        <Button busy={profile.saving} disabled={!profile.canSave} onclick={() => profile.save()}>
                            {m.profile_save()}
                        </Button>

                        <ConfirmButton
                            compact
                            size="md"
                            label={m.tracking_reset()}
                            confirmLabel={m.tracking_reset_confirm()}
                            disabled={draft.pending || resets.length === 0}
                            onConfirm={resetTarget}
                        >
                            {#snippet icon()}<RotateCcw size="1em" aria-hidden="true" />{/snippet}
                        </ConfirmButton>
                    {/snippet}
                </ConfigActions>
            {/key}

            <ProfileBar />
        </div>
    {/if}
</aside>

<UnsavedDialog bind:this={guard} {draft} />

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
        animation: lt-fade var(--t-mid) var(--ease);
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
        display: flex;
        flex-direction: column;
        gap: var(--s-3);
        padding-bottom: var(--s-1);
        animation: lt-fade var(--t-mid) var(--ease);
    }

    .foot {
        flex: none;
        display: grid;
        gap: var(--s-3);
        padding: var(--s-3) var(--s-4) var(--s-4);
    }

    .note {
        color: var(--ink-faint);
        font-size: var(--fs-sm);
    }
</style>
