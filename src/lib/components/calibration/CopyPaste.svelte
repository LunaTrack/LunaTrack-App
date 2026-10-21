<script lang="ts">
    import Check from '@lucide/svelte/icons/check'
    import ClipboardPaste from '@lucide/svelte/icons/clipboard-paste'
    import Copy from '@lucide/svelte/icons/copy'
    import type { Domain, Point } from '$lib/api/types'
    import { m } from '$lib/paraglide/messages'
    import { formatRange } from '$lib/state/calibration'
    import { clipboard } from '$lib/state/clipboard.svelte'

    type Props = {
        domain: Domain
        /** What the copy is called in tooltips, for example "Sensitivity". */
        label: string
    } & (
        | {
              kind: 'range'
              /** The value to copy. */
              value: [number, number]
              /** Called with the pasted value. */
              onPaste: (value: [number, number]) => void
          }
        | {
              kind: 'curve'
              value: Point[]
              onPaste: (value: Point[]) => void
          }
    )

    let props: Props = $props()

    /** How long the copy button shows its check after a copy. */
    const COPIED_MS = 1200

    let copied = $state(false)

    const pasteable = $derived(clipboard.pasteable(props.kind, props.domain))

    // The paste tooltip says what would land, so a range can be checked before it replaces the current one.
    const pasteTitle = $derived.by(() => {
        if (!pasteable) return m.calib_paste_empty()

        return pasteable.kind === 'range'
            ? m.calib_paste_range({ range: formatRange(pasteable.value) })
            : m.calib_paste_curve({ count: pasteable.points.length })
    })

    $effect(() => {
        if (!copied) return

        const timer = setTimeout(() => (copied = false), COPIED_MS)

        return () => clearTimeout(timer)
    })

    function copy() {
        if (props.kind === 'range') clipboard.copy({ kind: 'range', domain: props.domain, value: props.value })
        else clipboard.copy({ kind: 'curve', domain: props.domain, points: props.value })

        copied = true
    }

    function paste() {
        if (!pasteable) return

        if (props.kind === 'range' && pasteable.kind === 'range') props.onPaste([pasteable.value[0], pasteable.value[1]])
        else if (props.kind === 'curve' && pasteable.kind === 'curve') props.onPaste(pasteable.points.map(p => ({ ...p })))
    }
</script>

<span class="copypaste">
    <button
        type="button"
        title={copied ? m.calib_copied() : m.calib_copy({ label: props.label })}
        aria-label={m.calib_copy({ label: props.label })}
        onclick={copy}
    >
        <!-- Both icons share one cell, so the swap does not move anything -->
        <span class="icon" class:shown={!copied}><Copy size="1em" aria-hidden="true" /></span>
        <span class="icon" class:shown={copied}><Check size="1em" aria-hidden="true" /></span>
    </button>

    <button
        type="button"
        title={pasteTitle}
        aria-label={m.calib_paste({ label: props.label })}
        disabled={!pasteable}
        onclick={paste}
    >
        <ClipboardPaste size="1em" aria-hidden="true" />
    </button>
</span>

<span class="visually-hidden" role="status">{copied ? m.calib_copied() : ''}</span>

<style>
    .copypaste {
        display: inline-flex;
        align-items: center;
    }

    /* Same square as the compact reset next to it */
    button {
        display: inline-grid;
        place-items: center;
        width: 2rem;
        height: 2rem;
        padding: 0;
        border: 0;
        border-radius: var(--r-control);
        background: transparent;
        color: var(--ink-dim);
        transition:
            background-color 150ms var(--ease),
            color 150ms var(--ease);

        &:hover:not(:disabled) {
            background: var(--twilight);
            color: var(--ink);
        }

        &:disabled {
            opacity: 0.35;
            cursor: default;
        }
    }

    .icon {
        display: inline-flex;
        grid-area: 1 / 1;
        opacity: 0;
        scale: 0.8;
        transition:
            opacity 150ms var(--ease),
            scale 150ms var(--ease);

        &.shown {
            opacity: 1;
            scale: 1;
        }
    }
</style>
