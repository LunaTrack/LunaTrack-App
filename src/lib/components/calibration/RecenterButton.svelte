<script lang="ts">
    import { m } from '$lib/paraglide/messages'
    import { calibration } from '$lib/state/calibration.svelte'
    import { Button } from '$lib/ui'

    interface Props {
        /** Item to recenter. */
        item: string
        disabled?: boolean
    }

    let { item, disabled = false }: Props = $props()

    /** How long the outcome stays next to the button. */
    const NOTE_MS = 2000

    let note = $state<{ text: string; ok: boolean } | null>(null)

    const job = $derived(calibration.job)
    const running = $derived(job?.kind === 'recenter' && job.item === item)
    const seconds = $derived(job ? Math.max(0, Math.ceil(job.remainingMs / 1000)) : 0)

    // Another job (any item) blocks starting this one
    const blocked = $derived(job !== null && !running)

    let timer: ReturnType<typeof setTimeout> | undefined

    function show(text: string, ok: boolean) {
        clearTimeout(timer)
        note = { text, ok }
        timer = setTimeout(() => (note = null), NOTE_MS)
    }

    // The result of the job arrives in the snapshots for about a second; it is shown once.
    let seen = false

    $effect(() => {
        const result = calibration.jobResult

        if (!result || result.kind !== 'recenter') {
            seen = false

            return
        }
        if (seen) return

        seen = true
        show(result.ok ? m.calib_recenter_done() : (result.message ?? m.calib_job_failed()), result.ok)
    })

    $effect(() => () => clearTimeout(timer))

    async function click() {
        if (running) {
            await calibration.cancelJob()

            return
        }

        note = null

        const error = await calibration.startJob(item, 'recenter')
        if (error) show(error, false)
    }
</script>

<div class="recenter">
    <Button
        variant="secondary"
        disabled={disabled || blocked}
        aria-label={running ? m.calib_recenter_cancel({ seconds }) : undefined}
        onclick={click}
    >
        {#if running}
            <span class="count num">{seconds}</span>
        {:else}
            {m.calib_recenter()}
        {/if}
    </Button>

    {#if note}
        <p class="note" class:bad={!note.ok} role="status">{note.text}</p>
    {/if}
</div>

<style>
    .recenter {
        display: flex;
        align-items: center;
        gap: var(--s-3);
    }

    .count {
        min-width: 3ch;
        font-family: var(--font-display);
        font-size: var(--fs-xl);
        line-height: 1;
    }

    .note {
        color: var(--ink-dim);
        font-size: var(--fs-sm);

        &.bad {
            color: var(--warn);
        }
    }
</style>
