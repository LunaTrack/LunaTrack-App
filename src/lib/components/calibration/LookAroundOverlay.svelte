<script lang="ts">
    import { m } from '$lib/paraglide/messages'
    import { calibration } from '$lib/state/calibration.svelte'
    import { Button } from '$lib/ui'

    /** The running look-around job; the overlay exists only while there is one. */
    const job = $derived(calibration.job?.kind === 'lookAround' ? calibration.job : null)

    // The status only holds the time left, so the longest time seen in a phase stands for its length.
    let phase = $state<string | null>(null)
    let total = $state(0)

    $effect(() => {
        if (!job) {
            phase = null
            total = 0

            return
        }
        if (job.phase !== phase) {
            phase = job.phase
            total = job.remainingMs
        } else if (job.remainingMs > total) {
            total = job.remainingMs
        }
    })

    const seconds = $derived(job ? Math.max(0, Math.ceil(job.remainingMs / 1000)) : 0)
    const progress = $derived(job && total > 0 ? 1 - job.remainingMs / total : 0)

    let cancel = $state<HTMLElement | null>(null)

    // The rest of the app is inert behind the overlay, so focus has to start on the one control.
    $effect(() => {
        if (job) cancel?.querySelector('button')?.focus()
    })

    function onKeydown(event: KeyboardEvent) {
        if (job && event.key === 'Escape') {
            event.preventDefault()
            void calibration.cancelJob()
        }
    }
</script>

<svelte:window onkeydown={onKeydown} />

{#if job}
    <div class="overlay" role="alertdialog" aria-modal="true" aria-labelledby="look-around-title">
        <h2 id="look-around-title">{m.calib_look_around_title()}</h2>

        <p class="hint">{job.phase === 'countdown' ? m.calib_look_around_get_ready() : m.calib_look_around_hint()}</p>

        <p class="seconds num" aria-live="off">{seconds}</p>

        <div class="progress" role="progressbar" aria-valuemin="0" aria-valuemax="100" aria-valuenow={Math.round(progress * 100)}>
            <span style:--progress={progress}></span>
        </div>

        <div bind:this={cancel}>
            <Button variant="secondary" onclick={() => calibration.cancelJob()}>{m.common_cancel()}</Button>
        </div>
    </div>
{/if}

<style>
    /* Covers the title bar and the dock too, which is why it sits in the root layout */
    .overlay {
        position: fixed;
        inset: 0;
        z-index: 60;
        display: grid;
        align-content: center;
        justify-items: center;
        gap: var(--s-5);
        background: color-mix(in oklab, var(--void) 92%, transparent);
        animation: fade-in 120ms var(--ease);
    }

    h2 {
        color: var(--calib);
        font-size: var(--fs-3xl);
    }

    .hint {
        color: var(--ink-dim);
    }

    .seconds {
        font-family: var(--font-display);
        font-size: 6rem;
        line-height: 1;
    }

    .progress {
        width: min(24rem, 70vw);
        height: 3px;
        overflow: hidden;
        background: var(--twilight);

        & span {
            display: block;
            height: 100%;
            background: var(--calib);
            transform-origin: left center;
            scale: var(--progress) 1;
        }
    }

    @keyframes fade-in {
        from {
            opacity: 0;
        }
    }
</style>
