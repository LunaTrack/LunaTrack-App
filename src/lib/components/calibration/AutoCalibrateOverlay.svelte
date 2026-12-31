<script lang="ts">
    import { fade } from 'svelte/transition'
    import { eyelidCard, gazeCard } from '$lib/calibration/guide'
    import { layoutLabel } from '$lib/calibration/labels'
    import { MID_MS, motionMs } from '$lib/motion'
    import { m } from '$lib/paraglide/messages'
    import { calibration } from '$lib/state/calibration.svelte'
    import { Button } from '$lib/ui'
    import { beep } from './beep'

    /**
     * The running automatic job (look around, eyelids, an expression or the gaze's sequence in the headset); the overlay
     * exists only while there is one. A recenter counts down on its button instead.
     */
    const job = $derived(calibration.job && calibration.job.kind !== 'recenter' ? calibration.job : null)

    /** The job waits until the user has read what its next step asks for. */
    const waiting = $derived(job?.waiting === true)

    /** A gaze job in the headset, where the dot leads; the eyelid job in the headset keeps its own steps. */
    const gazeVr = $derived(job?.vr === true && job.kind !== 'eyelid')

    /** The step of a job of several, numbered for people. */
    const step = $derived(job?.stage ? m.calib_vr_step({ index: job.stage.index + 1, count: job.stage.count }) : null)

    /** The calibrated item, named while an expression is made so the user knows which one. */
    const item = $derived(job ? calibration.item(job.item) : undefined)

    /** Title and text of the current step. Phases without wording of their own keep the look-around text. */
    const card = $derived.by(() => {
        if (!job) return null

        if (gazeVr && job.kind === 'preciseRecenter') {
            return { title: m.calib_vr_precise_recenter_title(), text: m.calib_vr_precise_recenter_hint() }
        }
        if (gazeVr) return gazeCard(job.stage?.kind ?? job.kind)

        if (job.kind === 'expression' && job.phase === 'recording') {
            return { title: m.calib_auto_expression_title(), text: m.calib_auto_expression_hint() }
        }
        if (job.phase === 'keepOpen' || job.phase === 'closeEyes' || job.phase === 'openWide') return eyelidCard(job.phase)

        return {
            title: m.calib_look_around_title(),
            text: job.phase === 'countdown' ? m.calib_look_around_get_ready() : m.calib_look_around_hint()
        }
    })

    // A job in the headset switches phase with every dot, so its count and bar run over the whole job
    const left = $derived(job ? (gazeVr ? job.remainingMs : job.phaseRemainingMs) : 0)

    // The status only holds the time left in each phase, so the longest time seen in a phase stands for its length.
    let phase = $state<string | null>(null)
    let total = $state(0)

    $effect(() => {
        if (!job) {
            phase = null
            total = 0

            return
        }

        const current = gazeVr ? 'vr' : job.phase

        if (current !== phase) {
            phase = current
            total = left
        } else if (left > total) {
            total = left
        }
    })

    const seconds = $derived(job ? Math.max(0, Math.ceil(left / 1000)) : 0)
    const progress = $derived(job && total > 0 ? 1 - left / total : 0)

    /** Which part of a job shows. It changes with the part, not with every snapshot. */
    const part = $derived(!job ? null : waiting ? 'waiting' : 'running')

    // Closed eyes can't see when a step begins or ends, so a beep marks both. Each eyelid step waits first, so it begins
    // and ends with a change between the two parts.
    const eyelidPart = $derived(job?.kind === 'eyelid' ? part : null)
    let lastEyelidPart: 'waiting' | 'running' | null = null

    $effect(() => {
        if (eyelidPart && lastEyelidPart && eyelidPart !== lastEyelidPart) beep()

        lastEyelidPart = eyelidPart
    })

    // The last step ends with the job; a cancelled job leaves no result, so it stays silent
    let resultSeen = false

    $effect(() => {
        const result = calibration.jobResult

        if (!result) {
            resultSeen = false

            return
        }
        if (resultSeen) return

        resultSeen = true
        if (result.kind === 'eyelid') beep()
    })

    let overlay = $state<HTMLElement | null>(null)
    let start = $state<HTMLElement | null>(null)
    let cancel = $state<HTMLElement | null>(null)

    // The rest of the app is inert behind the overlay, so focus has to start on its one control. A step that was just
    // confirmed takes the focus off the buttons instead: the key that confirmed it must not press Cancel next.
    let confirmed = false

    $effect(() => {
        if (part === null) {
            confirmed = false
        } else if (part === 'waiting') {
            confirmed = true
            start?.querySelector('button')?.focus()
        } else if (confirmed) {
            overlay?.focus()
        } else {
            cancel?.querySelector('button')?.focus()
        }
    })

    function onKeydown(event: KeyboardEvent) {
        if (!job) return

        if (event.key === 'Escape') {
            event.preventDefault()
            void calibration.cancelJob()

            return
        }

        if (event.key !== 'Enter' && event.key !== ' ') return

        // A key still held from before says nothing about this step
        if (event.repeat) {
            event.preventDefault()

            return
        }

        // A focused button takes the key itself; anywhere else it confirms, since the user may not look for the button
        if (waiting && !(event.target instanceof HTMLButtonElement)) {
            event.preventDefault()
            void calibration.confirmStep()
        }
    }
</script>

<svelte:window onkeydown={onKeydown} />

{#if job && card}
    <div
        bind:this={overlay}
        class="overlay"
        role="alertdialog"
        aria-modal="true"
        aria-labelledby="auto-calibrate-title"
        aria-describedby="auto-calibrate-text"
        tabindex="-1"
        out:fade={{ duration: motionMs(MID_MS) }}
    >
        {#if job.kind === 'expression' && item}
            <p class="item">{layoutLabel(item.label)}</p>
        {:else if step}
            <p class="item">{step}</p>
        {/if}

        <!-- Each step's words come in anew, so a change is seen -->
        {#key `${card.title} ${card.text}`}
            <h2 id="auto-calibrate-title">{card.title}</h2>

            <p id="auto-calibrate-text" class="text" class:reading={waiting}>{card.text}</p>
        {/key}

        {#if waiting}
            <div class="start" bind:this={start}>
                <Button variant="primary" size="lg" onclick={() => calibration.confirmStep()}>{m.calib_guide_start()}</Button>

                {#if job.vr}
                    <p class="note">{m.calib_guide_vr_note()}</p>
                {/if}
            </div>
        {:else}
            <p class="seconds num" class:closing={job.phase === 'closeEyes'} aria-live="off">{seconds}</p>

            <div
                class="progress"
                role="progressbar"
                aria-valuemin="0"
                aria-valuemax="100"
                aria-valuenow={Math.round(progress * 100)}
            >
                <span style:--progress={progress}></span>
            </div>
        {/if}

        <div bind:this={cancel}>
            <Button variant={waiting ? 'quiet' : 'secondary'} onclick={() => calibration.cancelJob()}>{m.common_cancel()}</Button>
        </div>
    </div>
{/if}

<style>
    /* Covers the title bar and the rail too, which is why it sits in the root layout */
    .overlay {
        position: fixed;
        inset: 0;
        z-index: 60;
        display: grid;
        align-content: center;
        justify-items: center;
        gap: var(--s-5);
        background: color-mix(in oklab, var(--void) 92%, transparent);
        animation: lt-fade var(--t-mid) var(--ease);

        /* Focused only by script, to have the keys go nowhere */
        &:focus {
            outline: none;
        }
    }

    .item {
        color: var(--ink-dim);
        font-size: var(--fs-lg);
    }

    h2 {
        color: var(--calib);
        font-size: var(--fs-3xl);
        animation: lt-settle var(--t-slow) var(--ease);
    }

    .text {
        max-width: 36rem;
        color: var(--ink-dim);
        text-align: center;
        text-wrap: balance;
        word-break: keep-all;
        animation: lt-settle var(--t-slow) var(--ease) 50ms backwards;

        /* While the step waits its instructions are the one thing to read */
        &.reading {
            color: var(--ink);
            font-size: var(--fs-xl);
            line-height: 1.5;
        }
    }

    .start {
        display: grid;
        justify-items: center;
        gap: var(--s-3);
        margin-top: var(--s-4);
    }

    .note {
        color: var(--ink-dim);
        text-align: center;
        word-break: keep-all;
    }

    .seconds {
        font-family: var(--font-display);
        font-size: 6rem;
        line-height: 1;
    }

    .seconds.closing {
        font-size: 9rem;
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
</style>
