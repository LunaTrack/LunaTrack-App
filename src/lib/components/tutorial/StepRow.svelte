<script lang="ts">
    import Check from '@lucide/svelte/icons/check'
    import X from '@lucide/svelte/icons/x'
    import { onMount } from 'svelte'
    import { m } from '$lib/paraglide/messages'
    import { calibration } from '$lib/state/calibration.svelte'
    import { tracking } from '$lib/state/tracking.svelte'
    import { tutorial } from '$lib/state/tutorial.svelte'
    import { vr } from '$lib/state/vr.svelte'
    import { TUTORIAL_STEPS, type StepState } from '$lib/tutorial/steps'
    import { Button } from '$lib/ui'
    import { STEP_ICONS } from './stepIcons'

    /** How long a step shows its check before the next one opens, so the user sees what they did. */
    const DONE_MS = 900

    /** What a screen reader hears after a step's name. */
    const STATE_LABELS: Record<StepState, () => string> = {
        current: () => m.tutorial_state_current(),
        done: () => m.tutorial_state_done(),
        skipped: () => m.tutorial_state_skipped(),
        open: () => m.tutorial_state_open()
    }

    // An automatic calibration covers the window
    const covered = $derived(calibration.job !== null && calibration.job.kind !== 'recenter')

    /** The furthest step that was reached; the line is filled up to it. */
    const reached = $derived(
        tutorial.states.reduce((furthest, state, index) => (state === 'open' ? furthest : index), tutorial.index)
    )

    let height = $state(0)
    let bottom = $state(0)

    // Two steps are finished by what the tracking does, which is only read while someone watches
    onMount(() => tracking.watch())

    $effect(() => tutorial.noteJob(calibration.jobResult))

    // Two steps wait for SteamVR, and go on by themselves when it connects
    $effect(() => {
        if (tutorial.step.vr) return vr.use()
    })

    $effect(() => {
        if (!tutorial.over) return

        const timer = setTimeout(() => tutorial.next(), DONE_MS)

        return () => clearTimeout(timer)
    })

    // Pages, dialogs and toasts end above the row, with as much room over it as under it
    $effect(() => {
        const room = height + 2 * bottom

        tutorial.room = room
        document.documentElement.style.setProperty('--tour-room', `${room}px`)
    })

    onMount(() => () => {
        tutorial.room = 0
        document.documentElement.style.removeProperty('--tour-room')
    })

    /** Measure the gap under the row, which the style sets. */
    function measure(row: HTMLElement) {
        bottom = parseFloat(getComputedStyle(row).bottom)
    }
</script>

<!-- Presses in here must not close an open dialog, which data-tour-layer tells it -->
<nav class="row" bind:offsetHeight={height} inert={covered} aria-label={m.tutorial_title()} data-tour-layer {@attach measure}>
    <ol>
        {#each TUTORIAL_STEPS as step, index (step.id)}
            {@const state = tutorial.states[index]}
            {@const current = state === 'current'}
            {@const done = state === 'done' || (current && tutorial.over)}
            {@const Icon = STEP_ICONS[step.id]}

            <li class={state} class:done class:shown={index === tutorial.opening?.index}>
                {#if index > 0}
                    <span class="line" class:filled={index <= reached} aria-hidden="true"></span>
                {/if}

                <button
                    type="button"
                    class="step"
                    title={step.label()}
                    aria-label="{step.label()}, {STATE_LABELS[state]()}"
                    aria-current={current ? 'step' : undefined}
                    onclick={() => tutorial.peek(index)}
                >
                    <span class="icon"><Icon size="1.6rem" aria-hidden="true" /></span>

                    <!-- Always there, so it can grow out of the icon -->
                    <span class="unfold" aria-hidden="true">
                        <span class="name">
                            {step.label()}

                            {#if current && tutorial.parts.length > 0}
                                <span class="parts">
                                    {#each tutorial.parts as part, place (place)}
                                        <span class="part" style:--part={part}></span>
                                    {/each}
                                </span>
                            {/if}
                        </span>
                    </span>

                    {#if done}
                        <span class="badge"><Check size="0.9rem" strokeWidth={4} aria-hidden="true" /></span>
                    {/if}
                </button>
            </li>
        {/each}
    </ol>

    <div class="tools">
        {#if tutorial.opening === null}
            {#if tutorial.instruction}
                <Button variant="quiet" onclick={() => (tutorial.highlighting = !tutorial.highlighting)}>
                    {tutorial.highlighting ? m.tour_highlight_off() : m.tour_highlight_on()}
                </Button>
            {:else if !tutorial.atPage}
                <Button variant="quiet" onclick={() => tutorial.begin()}>{m.tutorial_open_page()}</Button>
            {/if}
        {/if}

        <button
            type="button"
            class="close"
            title={m.tutorial_close()}
            aria-label={m.tutorial_close()}
            onclick={() => tutorial.close()}
        >
            <X size="1.3rem" aria-hidden="true" />
        </button>
    </div>
</nav>

<style>
    /*
     * Floats at the bottom of the window, over dialogs (41), the highlight (54) and the screen that opens a step (54), and
     * under the calibration overlay (60). An open dialog turns the pointer off for the rest of the app, but not here.
     */
    .row {
        --node: 3.4rem;

        position: fixed;
        inset: auto 0 var(--s-3);
        z-index: 55;
        display: flex;
        align-items: center;
        gap: var(--s-3);
        width: max-content;
        max-width: calc(100vw - 2 * var(--s-3));
        margin-inline: auto;
        padding: 0.7rem;
        border-radius: var(--r-pill);
        background: var(--dusk);
        box-shadow:
            var(--lift),
            0 0 0 1px color-mix(in srgb, var(--ink) 10%, transparent);
        pointer-events: auto;
        /* Its own layer in a page change, or the page would be drawn over it for that moment */
        view-transition-name: tutorial;
        animation: arrive 450ms var(--ease);
    }

    ol {
        display: flex;
        margin: 0;
        padding: 0;
        list-style: none;
    }

    li {
        display: flex;
        align-items: center;
    }

    .line {
        position: relative;
        width: 1.3rem;
        height: 4px;
        background: var(--twilight-hi);

        &::before {
            content: '';
            position: absolute;
            inset: 0;
            background: var(--ok);
            scale: 0 1;
            transform-origin: 0 50%;
            transition: scale 500ms var(--ease);
        }

        &.filled::before {
            scale: 1 1;
        }
    }

    .step {
        position: relative;
        display: flex;
        align-items: center;
        height: var(--node);
        padding: 0;
        border: 1.5px solid transparent;
        border-radius: var(--r-pill);
        background: var(--twilight-hi);
        color: var(--ink-dim);
        transition:
            background-color 300ms var(--ease),
            color 300ms var(--ease);

        &:hover {
            color: var(--ink);
        }

        .done & {
            background: color-mix(in oklab, var(--ok) 22%, var(--dusk));
            color: var(--ok);
        }

        .skipped & {
            border: 1.5px dashed var(--ink-faint);
            background: transparent;
        }

        /* The screen is about it */
        .shown & {
            outline: 2px solid var(--moon);
            outline-offset: 2px;
        }

        /* Where the user is, wherever that is in the list; the ring calls the eye when it moves on */
        .current & {
            background: var(--moon);
            color: var(--night);
        }

        .current &::after {
            content: '';
            position: absolute;
            inset: 0;
            z-index: -1;
            border-radius: inherit;
            background: var(--moon);
            opacity: 0;
            animation: ring 900ms ease-out 2;
        }
    }

    .icon {
        display: grid;
        flex: none;
        place-items: center;
        width: calc(var(--node) - 3px);
    }

    /* A track that grows from nothing to the width of the name */
    .unfold {
        display: grid;
        grid-template-columns: 0fr;
        transition: grid-template-columns 450ms var(--ease);

        .current & {
            grid-template-columns: 1fr;
        }
    }

    .name {
        display: grid;
        gap: 3px;
        min-width: 0;
        overflow: hidden;
        font-weight: 700;
        line-height: 1.3;
        white-space: nowrap;

        .current & {
            padding-right: 1.3rem;
        }
    }

    .parts {
        display: flex;
        gap: 3px;
    }

    .part {
        flex: 1;
        height: 4px;
        border-radius: 2px;
        background: linear-gradient(currentColor, currentColor) no-repeat 0 0 / calc(100% * var(--part)) 100%;
        background-color: color-mix(in srgb, currentColor 28%, transparent);
        transition: background-size 300ms var(--ease);
    }

    .badge {
        position: absolute;
        right: -4px;
        bottom: -4px;
        display: grid;
        place-items: center;
        width: 1.35rem;
        height: 1.35rem;
        border-radius: 50%;
        background: var(--ok);
        color: var(--night);
    }

    .tools {
        display: flex;
        align-items: center;
    }

    .close {
        display: grid;
        place-items: center;
        width: var(--node);
        height: var(--node);
        padding: 0;
        border: 0;
        border-radius: 50%;
        background: transparent;
        color: var(--ink-dim);

        &:hover {
            background: var(--twilight);
            color: var(--ink);
        }
    }

    @keyframes arrive {
        from {
            opacity: 0;
            translate: 0 100%;
        }
    }

    @keyframes ring {
        from {
            opacity: 0.6;
        }

        to {
            transform: scale(1.12, 1.6);
            opacity: 0;
        }
    }
</style>
