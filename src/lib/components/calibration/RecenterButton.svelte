<script lang="ts">
    import { m } from '$lib/paraglide/messages'
    import { calibration } from '$lib/state/calibration.svelte'
    import { toasts } from '$lib/state/toast.svelte'
    import { Button } from '$lib/ui'

    interface Props {
        /** Item to recenter. */
        item: string
        disabled?: boolean
    }

    let { item, disabled = false }: Props = $props()

    const job = $derived(calibration.job)
    const running = $derived(job?.kind === 'recenter' && job.item === item)
    const seconds = $derived(job ? Math.max(0, Math.ceil(job.remainingMs / 1000)) : 0)

    // Another job (any item) blocks starting this one
    const blocked = $derived(job !== null && !running)

    // The result of the job arrives in the snapshots for about a second; it is shown once, as a toast.
    let seen = false

    $effect(() => {
        const result = calibration.jobResult

        if (!result || result.kind !== 'recenter') {
            seen = false

            return
        }
        if (seen) return

        seen = true

        if (result.ok) toasts.info(m.calib_recenter_done())
        else toasts.error(result.message ?? m.calib_job_failed())
    })

    async function click() {
        if (running) {
            await calibration.cancelJob()

            return
        }

        const error = await calibration.startJob(item, 'recenter')
        if (error) toasts.error(error)
    }
</script>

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

<style>
    .count {
        min-width: 3ch;
        font-family: var(--font-display);
        font-size: var(--fs-xl);
        line-height: 1;
    }
</style>
