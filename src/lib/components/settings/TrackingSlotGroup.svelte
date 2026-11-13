<script lang="ts">
    import type { GazeFlips, ModelInfo, ModelKind, Processor, SlotStats, SlotView, TrackingSlot } from '$lib/api/types'
    import { m } from '$lib/paraglide/messages'
    import { kindsOfSlot } from '$lib/state/tracking'
    import { tracking } from '$lib/state/tracking.svelte'
    import { settings } from '$lib/state/settings.svelte'
    import { Button, ConfirmButton, Dialog, NumberStepper, Segmented, Select, Switch } from '$lib/ui'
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

    // Frame time is the three stages the frame passes through, in the order they run
    const frameMs = $derived(stats ? stats.prepare.meanMs + stats.run.meanMs + stats.adapter.meanMs : 0)

    const modelOptions = $derived([
        { value: '', label: m.track_model_none() },
        ...models.map(model => ({
            value: model.id,
            label: m.track_model_option({ name: model.name, kind: kindLabel(model.kind) })
        }))
    ])

    let importing = $state(false)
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
    function chooseFile() {
        importing = false
        void tracking.importModel(importKind)
    }

    function selectModel(id: string) {
        void tracking.selectModel(slot, id || null)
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

    // Each flip is sent with the other three as they are now
    function setFlip(key: keyof GazeFlips, value: boolean) {
        if (tracking.state) void tracking.setGazeFlips({ ...tracking.state.flips, [key]: value })
    }
</script>

<SettingGroup {title}>
    {#if view}
        {#if slot === 'eye' && tracking.state?.eyelidReset}
            <SettingBlock>
                <p class="note">{m.track_eyelid_reset()}</p>
            </SettingBlock>
        {/if}

        <SettingBlock>
            <SettingRow label={m.track_model()}>
                {#snippet children()}
                    <Select
                        value={view.modelId ?? ''}
                        options={modelOptions}
                        aria-label={m.track_model()}
                        onValueChange={selectModel}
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

        <SettingRow label={m.track_import_row()}>
            {#snippet children()}
                <Button disabled={!tracking.state?.usable} onclick={openImport}>{m.track_import()}</Button>
            {/snippet}
        </SettingRow>

        {#if selected}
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
                {/if}
            </SettingBlock>

            {#if slot === 'eye' && tracking.state}
                {@const flips = tracking.state.flips}

                <SettingBlock label={m.track_flip()} hint={m.track_flip_hint()}>
                    <SettingRow label={m.track_flip_left_x()}>
                        {#snippet children({ labelId })}
                            <Switch
                                checked={flips.leftX}
                                aria-labelledby={labelId}
                                onCheckedChange={value => setFlip('leftX', value)}
                            />
                        {/snippet}
                    </SettingRow>

                    <SettingRow label={m.track_flip_left_y()}>
                        {#snippet children({ labelId })}
                            <Switch
                                checked={flips.leftY}
                                aria-labelledby={labelId}
                                onCheckedChange={value => setFlip('leftY', value)}
                            />
                        {/snippet}
                    </SettingRow>

                    <SettingRow label={m.track_flip_right_x()}>
                        {#snippet children({ labelId })}
                            <Switch
                                checked={flips.rightX}
                                aria-labelledby={labelId}
                                onCheckedChange={value => setFlip('rightX', value)}
                            />
                        {/snippet}
                    </SettingRow>

                    <SettingRow label={m.track_flip_right_y()}>
                        {#snippet children({ labelId })}
                            <Switch
                                checked={flips.rightY}
                                aria-labelledby={labelId}
                                onCheckedChange={value => setFlip('rightY', value)}
                            />
                        {/snippet}
                    </SettingRow>
                </SettingBlock>
            {/if}

            <SettingBlock>
                <!-- Says what the slot is doing now; a model that is loading or stopped is worth a line of its own -->
                <div class="status" role="status">
                    {#if view.state === 'loading'}
                        <p>{m.track_status_loading()}</p>
                    {:else if view.state === 'running'}
                        <p>{view.provider === 'directMl' ? m.track_status_gpu() : m.track_status_cpu()}</p>

                        {#if stats}
                            <p class="num">
                                {m.track_status_rate({ perSecond: stats.processedHz.toFixed(1), ms: frameMs.toFixed(1) })}
                            </p>
                        {/if}

                        {#if view.gpuError}
                            <p>{m.track_status_gpu_fallback({ error: view.gpuError })}</p>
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
                            {m.track_dev_time({ mean: stats.frameAge.meanMs.toFixed(1), p95: stats.frameAge.p95Ms.toFixed(1) })}
                        </dd>

                        <dt>{m.track_dev_input_rate()}</dt>
                        <dd class="num">{m.track_dev_rate({ hz: stats.inputHz.toFixed(1) })}</dd>

                        <dt>{m.track_dev_dropped()}</dt>
                        <dd class="num">{stats.dropped}</dd>

                        {#if view.provider}
                            <dt>{m.track_dev_provider()}</dt>
                            <dd>{view.provider === 'directMl' ? m.track_provider_directml() : m.track_provider_cpu()}</dd>
                        {/if}
                    </dl>
                {/if}
            </SettingBlock>
        {/if}

        {#if tracking.error && tracking.errorSlot === slot}
            <p class="error" role="alert">{tracking.error}</p>
        {/if}
    {:else}
        <SettingBlock>
            <p class="note">{m.track_status_loading()}</p>
        </SettingBlock>
    {/if}
</SettingGroup>

<Dialog bind:open={importing} title={m.track_import_title()}>
    {#if slot === 'eye'}
        <div class="kind">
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
        <Button onclick={() => (importing = false)}>{m.common_cancel()}</Button>
        <Button variant="primary" onclick={chooseFile}>{m.track_import_choose()}</Button>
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
