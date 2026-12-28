<script lang="ts">
    import { fade } from 'svelte/transition'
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

    /** A gaze job in the headset, where the dot leads; the eyelid job in the headset keeps its own steps. */
    const gazeVr = $derived(job?.vr === true && job.kind !== 'eyelid')

    /** The countdown before the gaze's sequence, while the headset shows what to do. */
    const intro = $derived(job?.vr === true && job.kind === 'gazeAuto' && !job.stage)

    /** The step of a sequence job, numbered for people. */
    const step = $derived(job?.stage ? m.calib_vr_step({ index: job.stage.index + 1, count: job.stage.count }) : null)

    /** The calibrated item, named while an expression is made so the user knows which one. */
    const item = $derived(job ? calibration.item(job.item) : undefined)

    /** Title and hint of the current phase. Phases without wording of their own keep the look-around text. */
    const text = $derived.by(() => {
        if (!job) return null

        // In the headset the dot leads, so the text only says where to look, step by step
        const kind = job.stage?.kind ?? job.kind

        if (intro) return { title: m.calib_vr_intro_title(), hint: m.calib_vr_intro_hint() }

        if (gazeVr && kind === 'recenter') return { title: m.calib_vr_recenter_title(), hint: m.calib_vr_recenter_hint() }
        if (gazeVr && kind === 'lookAround') {
            return { title: m.calib_vr_look_around_title(), hint: m.calib_vr_look_around_hint() }
        }
        if (gazeVr && kind === 'gazeCheck') return { title: m.calib_vr_check_title(), hint: m.calib_vr_check_hint() }
        if (gazeVr && kind === 'preciseRecenter') {
            return { title: m.calib_vr_precise_recenter_title(), hint: m.calib_vr_precise_recenter_hint() }
        }
        if (gazeVr) return { title: m.calib_vr_dots_title(), hint: m.calib_vr_dots_hint() }

        if (job.kind === 'expression' && job.phase === 'recording') {
            return { title: m.calib_auto_expression_title(), hint: m.calib_auto_expression_hint() }
        }
        if (job.kind === 'eyelid' && job.phase === 'countdown') {
            const hint = job.vr ? m.calib_auto_eyelid_vr_countdown_hint() : m.calib_auto_eyelid_countdown_hint()

            return { title: m.calib_auto_eyelid_countdown_title(), hint }
        }
        if (job.kind === 'eyelid' && job.phase === 'keepOpen') {
            return { title: m.calib_auto_eyelid_keep_open_title(), hint: m.calib_auto_eyelid_keep_open_hint() }
        }
        if (job.kind === 'eyelid' && job.phase === 'closeEyes') {
            return { title: m.calib_auto_eyelid_close_title(), hint: m.calib_auto_eyelid_close_hint() }
        }
        if (job.kind === 'eyelid' && job.phase === 'openWide') {
            return { title: m.calib_auto_eyelid_wide_title(), hint: m.calib_auto_eyelid_wide_hint() }
        }

        return {
            title: m.calib_look_around_title(),
            hint: job.phase === 'countdown' ? m.calib_look_around_get_ready() : m.calib_look_around_hint()
        }
    })

    // A job in the headset switches phase with every dot, so its count and bar run over the whole job, after the
    // countdown before it
    const left = $derived(job ? (gazeVr && !intro ? job.remainingMs : job.phaseRemainingMs) : 0)

    // The status only holds the time left in each phase, so the longest time seen in a phase stands for its length.
    let phase = $state<string | null>(null)
    let total = $state(0)

    $effect(() => {
        if (!job) {
            phase = null
            total = 0

            return
        }

        const current = intro ? 'intro' : gazeVr ? 'vr' : job.phase

        if (current !== phase) {
            phase = current
            total = left
        } else if (left > total) {
            total = left
        }
    })

    const seconds = $derived(job ? Math.max(0, Math.ceil(left / 1000)) : 0)
    const progress = $derived(job && total > 0 ? 1 - left / total : 0)

    // Eyes closed cannot read the screen, so a beep marks the start of the closing, and another the start of the
    // opening wide
    let cuePhase: string | null = null

    $effect(() => {
        const now = job?.kind === 'eyelid' && (job.phase === 'closeEyes' || job.phase === 'openWide') ? job.phase : null

        if (now && now !== cuePhase) beep()
        cuePhase = now
    })

    // A beep marks the end of an eyelid job too; a cancelled job leaves no result, so it stays silent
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

{#if job && text}
    <div
        class="overlay"
        role="alertdialog"
        aria-modal="true"
        aria-labelledby="auto-calibrate-title"
        out:fade={{ duration: motionMs(MID_MS) }}
    >
        {#if job.kind === 'expression' && item}
            <p class="item">{layoutLabel(item.label)}</p>
        {:else if step}
            <p class="item">{step}</p>
        {/if}

        <!-- Each step's words come in anew, so a change is seen -->
        {#key `${text.title} ${text.hint}`}
            <h2 id="auto-calibrate-title">{text.title}</h2>

            <p class="hint">{text.hint}</p>
        {/key}

        <p class="seconds num" class:closing={job.phase === 'closeEyes'} aria-live="off">{seconds}</p>

        <div class="progress" role="progressbar" aria-valuemin="0" aria-valuemax="100" aria-valuenow={Math.round(progress * 100)}>
            <span style:--progress={progress}></span>
        </div>

        <div bind:this={cancel}>
            <Button variant="secondary" onclick={() => calibration.cancelJob()}>{m.common_cancel()}</Button>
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

    .hint {
        max-width: 36rem;
        color: var(--ink-dim);
        text-align: center;
        animation: lt-settle var(--t-slow) var(--ease) 50ms backwards;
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
