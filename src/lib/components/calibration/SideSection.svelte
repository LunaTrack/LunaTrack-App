<script lang="ts">
    import type { Axis, CalibrationEdit, Item, Side } from '$lib/api/types'
    import { layoutLabel } from '$lib/calibration/labels'
    import { m } from '$lib/paraglide/messages'
    import { calibration } from '$lib/state/calibration.svelte'
    import { toasts } from '$lib/state/toast.svelte'
    import { Panel } from '$lib/ui'
    import CopyPaste from './CopyPaste.svelte'
    import { liveAxis } from './live'
    import RangeBar from './RangeBar.svelte'
    import RangeChip from './RangeChip.svelte'
    import ResetButton from './ResetButton.svelte'

    interface Props {
        item: Item
        side: Side
        /** Show the side's name as the panel heading; single-side items show the axis rows only. */
        header: boolean
        /** Called when the user changes something, so the page can drop a stale undo offer. */
        onEdit?: () => void
    }

    let { item, side, header, onEdit }: Props = $props()

    /** The edit that sets the range of one axis, or undefined while the calibration is not there. */
    function rangeEdit(axis: Axis, range: [number, number]): CalibrationEdit | undefined {
        const params = calibration.axisParams(item.id, side.id, axis.id)

        return params && { kind: 'axis', item: item.id, side: side.id, axis: axis.id, params: { ...params, range } }
    }

    // Each step of a drag is shown and previewed; the last one is saved
    function previewRange(axis: Axis, range: [number, number]) {
        const edit = rangeEdit(axis, range)
        if (!edit) return

        onEdit?.()
        calibration.preview(edit, message => toasts.error(message))
    }

    async function setRange(axis: Axis, range: [number, number]) {
        const edit = rangeEdit(axis, range)
        if (!edit) return

        onEdit?.()

        const error = await calibration.edit(edit)
        if (error) toasts.error(error)
    }

    async function resetAxis(axis: Axis) {
        onEdit?.()

        const error = await calibration.edit({ kind: 'resetAxis', item: item.id, side: side.id, axis: axis.id })
        if (error) toasts.error(error)
    }
</script>

{#snippet sideName()}{layoutLabel(side.label)}{/snippet}

<Panel heading={header ? sideName : undefined}>
    {#each item.axes as axis (axis.id)}
        {@const params = calibration.axisParams(item.id, side.id, axis.id)}
        {@const live = liveAxis(calibration.live, item.id, side.id, axis.id)}
        {@const name = layoutLabel(axis.label)}

        <div class="row">
            <span class="name">{name}</span>

            <!-- The range follows the handles while they are dragged -->
            <span class="chip">
                {#if params}
                    <RangeChip
                        value={params.range}
                        domain={axis.domain}
                        label={m.calib_range_label({ axis: name })}
                        onCommit={range => setRange(axis, range)}
                    />
                {/if}
            </span>

            <!-- A derived axis (the widen) has no range of its own: its bar is a read-only meter of the value it sends,
                 since its raw value is the lid's and would read as a widen -->
            <div class="bar">
                <RangeBar
                    domain={axis.domain}
                    range={params?.range}
                    clamp={params?.clamp}
                    live={live ? { raw: axis.derived ? live.final : live.raw, final: live.final } : null}
                    label={m.calib_range_label({ axis: name })}
                    onInput={range => previewRange(axis, range)}
                    onCommit={range => setRange(axis, range)}
                />
            </div>

            <span class="tools">
                {#if params}
                    <CopyPaste
                        kind="range"
                        domain={axis.domain}
                        label={m.calib_range_label({ axis: name })}
                        value={params.range}
                        onPaste={range => setRange(axis, range)}
                    />
                {/if}

                {#if !axis.derived}
                    <ResetButton
                        label={m.calib_reset_axis({ axis: name })}
                        question={m.calib_reset_axis_confirm({ axis: name })}
                        onConfirm={() => resetAxis(axis)}
                    />
                {/if}
            </span>
        </div>
    {/each}
</Panel>

<style>
    /* The bar is taller than its track (handles and bubbles stand above it), so the name, chip and tools are
       boxes as tall as the track at the bottom of the row: their centres line up with the track's */
    .row {
        --track: 1.1rem;

        display: grid;
        grid-template-columns: minmax(4.5rem, 7rem) 6.5rem minmax(0, 1fr) auto;
        align-items: end;
        gap: var(--s-3);
        padding-bottom: var(--s-1);
    }

    .name,
    .chip,
    .tools {
        display: flex;
        align-items: center;
        height: var(--track);
    }

    .name {
        min-width: 0;
        overflow: hidden;
        text-overflow: ellipsis;
        white-space: nowrap;
    }

    .chip {
        justify-content: center;
    }

    .bar {
        display: flex;
        align-items: flex-end;
        gap: var(--s-3);

        & :global(.rangebar) {
            flex: 1;
            min-width: 0;
        }
    }

    .tools {
        gap: 2px;
    }
</style>
