<script lang="ts">
    import type { ModelInfo, ModelKind, Processor, SlotStats, SlotView, TrackingSlot } from '$lib/api/types'
    import GuideButton from '$lib/components/shell/GuideButton.svelte'
    import { reveal } from '$lib/motion'
    import { m } from '$lib/paraglide/messages'
    import { releases } from '$lib/state/releases.svelte'
    import { kindsOfSlot } from '$lib/state/tracking'
    import { tracking } from '$lib/state/tracking.svelte'
    import { settings } from '$lib/state/settings.svelte'
    import { tourTarget } from '$lib/tutorial/targets'
    import { Button, ConfirmButton, Dialog, NumberStepper, Segmented, Select } from '$lib/ui'
    import ReleaseRow from './ReleaseRow.svelte'
    import SettingBlock from './SettingBlock.svelte'
    import SettingGroup from './SettingGroup.svelte'
    import SettingRow from './SettingRow.svelte'

    interface Props {
        slot: TrackingSlot
    }

    let { slot }: Props = $props()

    const title = $derived(slot === 'eye' ? m.track_eye_heading() : m.track_face_heading())

    // Nothing is known until the first read; the controls wait for it
    const view = $derived<SlotView | null>(tracking.state ? tracking.state[slot] : null)
    const models = $derived((tracking.state?.models ?? []).filter(model => kindsOfSlot(slot).includes(model.kind)))
    const selected = $derived<ModelInfo | null>(models.find(model => model.id === view?.modelId) ?? null)
    const stats = $derived<SlotStats | null>(tracking.stats ? tracking.stats[slot] : null)

    // Only a released LunaTrack-LEAP has a version. With one there, the list above offers it, and a newer one has its own row.
    const offerLeap = $derived(slot === 'eye' && models.every(model => model.version === null))

    // Frame time is the three stages the frame passes through, in the order they run
    const frameMs = $derived(stats ? stats.prepare.meanMs + stats.run.meanMs + stats.adapter.meanMs : 0)

    const modelOptions = $derived([
        { value: '', label: m.track_model_none() },
        ...models.map(model => ({
            value: model.id,
            label: m.track_model_option({ name: model.name, kind: kindLabel(model.kind) })
        }))
    ])

    // Any face model but the slot's own can read the cheeks for it
    const cheekModels = $derived(slot === 'face' ? models.filter(model => model.id !== view?.modelId) : [])
    const cheekOptions = $derived([
        { value: '', label: m.track_model_none() },
        ...cheekModels.map(model => ({ value: model.id, label: model.name }))
    ])

    let importing = $state(false)

    // From the file dialog until the model is in the list, which takes a while for a large one
    let reading = $state(false)

    let importKind = $state<ModelKind>('etvrLeap')

    function kindLabel(kind: ModelKind): string {
        if (kind === 'etvrLeap') return m.track_kind_leap()
        if (kind === 'etvrNext') return m.track_kind_next()

        return m.track_kind_babble()
    }

    // Eye models are LEAP or NEXT, so the dialog asks; the face has one kind, so it does not
    function openImport() {
        importKind = slot === 'eye' ? 'etvrLeap' : 'babbleFace'
        importing = true
    }

    // The dialog closes first: the file dialog opens on the backend and must not sit under this one
    async function chooseFile() {
        importing = false
        reading = true

        await tracking.importModel(importKind)

        reading = false
    }

    function selectModel(id: string) {
        void tracking.selectModel(slot, id || null)
    }

    function selectCheekModel(id: string) {
        void tracking.selectCheekModel(id || null)
    }

    function removeSelected() {
        if (selected) void tracking.removeModel(selected.id)
    }

    function setProcessor(processor: string) {
        if (view) void tracking.setSlotOptions(slot, processor as Processor, view.cpuThreads)
    }

    function setThreads(cpuThreads: number) {
        if (view) void tracking.setSlotOptions(slot, view.processor, cpuThreads)
    }
</script>

<SettingGroup {title}>
    {#if view}
        {#if slot === 'eye' && tracking.state?.eyelidReset}
            <div class="setting" transition:reveal>
                <SettingBlock>
                    <p class="note">{m.track_eyelid_reset()}</p>
                </SettingBlock>
            </div>
        {/if}

        {#if slot === 'eye' && tracking.state?.gazeReset}
            <div class="setting" transition:reveal>
                <SettingBlock>
                    <p class="note">{m.track_gaze_reset()}</p>
                </SettingBlock>
            </div>
        {/if}

        <SettingBlock>
            <SettingRow label={m.track_model()}>
                {#snippet children()}
                    <Select
                        value={view.modelId ?? ''}
                        options={modelOptions}
                        aria-label={m.track_model()}
                        onValueChange={selectModel}
                        {@attach slot === 'eye' && tourTarget('eyeModel')}
                    />

                    <ConfirmButton
                        label={m.track_remove()}
                        confirmLabel={m.track_remove_confirm({ name: selected?.name ?? '' })}
                        disabled={!selected}
                        onConfirm={removeSelected}
                    />
                {/snippet}
            </SettingRow>

            {#if models.length === 0}
                <p class="note">{m.track_no_model()}</p>
                <p class="hint">{m.track_no_model_hint()}</p>
            {/if}
        </SettingBlock>

        {#if slot === 'eye' && releases.newer.leap !== null}
            <div class="setting" transition:reveal><ReleaseRow product="leap" /></div>
        {/if}

        {#if offerLeap}
            <div class="setting" transition:reveal>
                <SettingRow label={m.track_leap()} hint={m.track_leap_hint()}>
                    {#snippet children()}
                        <!-- The tutorial stops pointing at it once it is pressed -->
                        <Button
                            busy={tracking.downloading}
                            disabled={!tracking.state?.usable}
                            onclick={() => tracking.downloadLeap()}
                            {@attach !tracking.downloading && tourTarget('eyeDownload')}
                        >
                            {m.track_leap_download()}
                        </Button>
                    {/snippet}
                </SettingRow>
            </div>
        {/if}

        <SettingRow label={m.track_import_row()}>
            {#snippet children()}
                <GuideButton id="models" {@attach tourTarget(slot === 'eye' ? 'eyeGuide' : 'faceGuide')} />

                <Button
                    busy={reading}
                    disabled={!tracking.state?.usable}
                    onclick={openImport}
                    {@attach tourTarget(slot === 'eye' ? 'eyeImport' : 'faceImport')}
                >
                    {m.track_import()}
                </Button>
            {/snippet}
        </SettingRow>

        {#if selected && slot === 'face'}
            <div class="setting" transition:reveal>
                <SettingBlock>
                    <SettingRow label={m.track_cheek_model()} hint={m.track_cheek_model_hint()}>
                        {#snippet children()}
                            <Select
                                value={tracking.state?.cheekModelId ?? ''}
                                options={cheekOptions}
                                disabled={cheekModels.length === 0}
                                aria-label={m.track_cheek_model()}
                                onValueChange={selectCheekModel}
                            />
                        {/snippet}
                    </SettingRow>

                    {#if cheekModels.length === 0}
                        <p class="hint">{m.track_cheek_model_missing()}</p>
                    {/if}
                </SettingBlock>
            </div>
        {/if}

        {#if selected}
            <div class="setting" transition:reveal>
                <SettingBlock>
                    <SettingRow label={m.track_processor()} hint={m.track_processor_hint()}>
                        {#snippet children()}
                            <Segmented
                                bind:value={() => view.processor, setProcessor}
                                aria-label={m.track_processor()}
                                options={[
                                    { value: 'auto', label: m.track_processor_auto() },
                                    { value: 'cpu', label: m.track_processor_cpu() },
                                    { value: 'gpu', label: m.track_processor_gpu() }
                                ]}
                            />
                        {/snippet}
                    </SettingRow>

                    {#if view.processor !== 'gpu'}
                        <div transition:reveal>
                            <SettingRow label={m.track_cpu_threads()}>
                                {#snippet children()}
                                    <NumberStepper
                                        value={view.cpuThreads}
                                        min={1}
                                        max={8}
                                        step={1}
                                        aria-label={m.track_cpu_threads()}
                                        decreaseLabel={m.calib_step_decrease()}
                                        increaseLabel={m.calib_step_increase()}
                                        onCommit={setThreads}
                                    />
                                {/snippet}
                            </SettingRow>
                        </div>
                    {/if}
                </SettingBlock>
            </div>

            <div class="setting" transition:reveal>
                <SettingBlock>
                    <!-- Says what the slot is doing now; a model that is loading or stopped is worth a line of its own -->
                    <div class="status" role="status">
                        {#if view.state === 'loading'}
                            <p>{m.track_status_loading()}</p>
                        {:else if view.state === 'running'}
                            {#if tracking.state?.paused}
                                <p>{m.track_status_paused()}</p>
                            {:else}
                                <p>{view.provider === 'directMl' ? m.track_status_gpu() : m.track_status_cpu()}</p>
                            {/if}

                            {#if stats && !tracking.state?.paused}
                                <p class="num">
                                    {m.track_status_rate({ perSecond: stats.processedHz.toFixed(1), ms: frameMs.toFixed(1) })}
                                </p>
                            {/if}

                            {#if view.gpuError}
                                <p>{m.track_status_gpu_fallback({ error: view.gpuError })}</p>
                            {/if}

                            {#if slot === 'face' && tracking.state?.cheekError}
                                <p>{m.track_cheek_error({ error: tracking.state.cheekError })}</p>
                            {/if}
                        {:else if view.state === 'failed'}
                            <p>{m.track_status_failed({ error: view.error ?? '' })}</p>
                        {/if}
                    </div>

                    {#if settings.value.developerMode && stats}
                        <dl>
                            <dt>{m.track_dev_prepare()}</dt>
                            <dd class="num">
                                {m.track_dev_time({ mean: stats.prepare.meanMs.toFixed(1), p95: stats.prepare.p95Ms.toFixed(1) })}
                            </dd>

                            <dt>{m.track_dev_run()}</dt>
                            <dd class="num">
                                {m.track_dev_time({ mean: stats.run.meanMs.toFixed(1), p95: stats.run.p95Ms.toFixed(1) })}
                            </dd>

                            <dt>{m.track_dev_adapter()}</dt>
                            <dd class="num">
                                {m.track_dev_time({ mean: stats.adapter.meanMs.toFixed(1), p95: stats.adapter.p95Ms.toFixed(1) })}
                            </dd>

                            <dt>{m.track_dev_frame_age()}</dt>
                            <dd class="num">
                                {m.track_dev_time({
                                    mean: stats.frameAge.meanMs.toFixed(1),
                                    p95: stats.frameAge.p95Ms.toFixed(1)
                                })}
                            </dd>

                            <dt>{m.track_dev_input_rate()}</dt>
                            <dd class="num">{m.track_dev_rate({ hz: stats.inputHz.toFixed(1) })}</dd>

                            <dt>{m.track_dev_dropped()}</dt>
                            <dd class="num">{stats.dropped}</dd>

                            {#if stats.gazeRefused !== null}
                                <dt>{m.track_dev_gaze_refused()}</dt>
                                <dd class="num">{m.track_dev_share({ percent: (stats.gazeRefused * 100).toFixed(0) })}</dd>
                            {/if}

                            {#if stats.cheekRuns !== null}
                                <dt>{m.track_dev_cheek_runs()}</dt>
                                <dd class="num">{m.track_dev_share({ percent: (stats.cheekRuns * 100).toFixed(0) })}</dd>
                            {/if}

                            {#if view.provider}
                                <dt>{m.track_dev_provider()}</dt>
                                <dd>{view.provider === 'directMl' ? m.track_provider_directml() : m.track_provider_cpu()}</dd>
                            {/if}
                        </dl>
                    {/if}
                </SettingBlock>
            </div>
        {/if}

        {#if tracking.error && tracking.errorSlot === slot}
            <p class="error" role="alert" transition:reveal>{tracking.error}</p>
        {/if}
    {:else}
        <SettingBlock>
            <p class="note">{m.track_status_loading()}</p>
        </SettingBlock>
    {/if}
</SettingGroup>

<Dialog bind:open={importing} title={m.track_import_title()}>
    {#if slot === 'eye'}
        <div class="kind" {@attach tourTarget('eyeKind')}>
            <span>{m.track_import_kind()}</span>

            <Segmented
                bind:value={() => importKind, kind => (importKind = kind as ModelKind)}
                aria-label={m.track_import_kind()}
                options={[
                    { value: 'etvrLeap', label: m.track_kind_leap() },
                    { value: 'etvrNext', label: m.track_kind_next() }
                ]}
            />
        </div>
    {/if}

    <p class="notice">{m.track_import_licence()}</p>

    {#snippet actions()}
        <div class="guide"><GuideButton id="models" {@attach slot === 'eye' && tourTarget('fileGuide')} /></div>

        <Button onclick={() => (importing = false)}>{m.common_cancel()}</Button>
        <Button variant="primary" onclick={chooseFile} {@attach slot === 'eye' && tourTarget('eyeFile')}>
            {m.track_import_choose()}
        </Button>
    {/snippet}
</Dialog>

<style>
    .note {
        color: var(--ink-dim);
    }

    .hint {
        color: var(--ink-faint);
        font-size: var(--fs-sm);
    }

    .status {
        display: grid;
        gap: var(--s-1);
        color: var(--ink-dim);
        font-size: var(--fs-sm);

        & p {
            margin: 0;
        }
    }

    .error {
        color: var(--bad);
        font-size: var(--fs-sm);
    }

    .kind {
        display: grid;
        gap: var(--s-2);
        margin-bottom: var(--s-3);
        font-size: var(--fs-sm);
        color: var(--ink-dim);
    }

    /* Apart from the buttons that end the dialog */
    .guide {
        margin-right: auto;
    }

    .notice {
        color: var(--ink-dim);
        font-size: var(--fs-sm);
    }

    dl {
        display: grid;
        grid-template-columns: max-content minmax(0, 1fr);
        gap: var(--s-1) var(--s-6);
        margin: 0;
        font-size: var(--fs-sm);
    }

    dt {
        color: var(--ink-dim);
    }

    dd {
        margin: 0;
    }
</style>
