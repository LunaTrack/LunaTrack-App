<script lang="ts">
    import Check from '@lucide/svelte/icons/check'
    import ChevronUp from '@lucide/svelte/icons/chevron-up'
    import Circle from '@lucide/svelte/icons/circle'
    import CircleDot from '@lucide/svelte/icons/circle-dot'
    import Minus from '@lucide/svelte/icons/minus'
    import SkipForward from '@lucide/svelte/icons/skip-forward'
    import X from '@lucide/svelte/icons/x'
    import { onMount } from 'svelte'
    import { page } from '$app/state'
    import { m } from '$lib/paraglide/messages'
    import { calibration } from '$lib/state/calibration.svelte'
    import { tracking } from '$lib/state/tracking.svelte'
    import { tutorial } from '$lib/state/tutorial.svelte'
    import { fitsInCorner, pickCorner, type Size } from '$lib/tutorial/placement'
    import { isAtStep, TUTORIAL_STEPS, type StepState } from '$lib/tutorial/steps'
    import { Button, IconButton } from '$lib/ui'

    /** What a screen reader hears after a step's name. */
    const STATE_LABELS: Record<StepState, () => string> = {
        current: () => m.tutorial_state_current(),
        done: () => m.tutorial_state_done(),
        skipped: () => m.tutorial_state_skipped(),
        open: () => m.tutorial_state_open()
    }

    let box: HTMLElement | undefined = $state()

    // A dialog reaches into every corner, as the crop popup does, so the open window would cover part of it
    let crowded = $state(false)

    // The user opened the window over that dialog anyway; it counts until the dialog closes
    let insisted = $state(false)

    const folded = $derived(tutorial.minimized || (crowded && !insisted))

    // The size of the open window, to tell while it is folded whether it would fit again
    let openSize: Size | null = null

    const progress = $derived(m.tutorial_progress({ index: tutorial.index + 1, count: TUTORIAL_STEPS.length }))
    const away = $derived(!isAtStep(tutorial.step, page.url.pathname))

    const skippedSteps = $derived(
        TUTORIAL_STEPS.filter((_, index) => tutorial.states[index] === 'skipped').map(step => step.label())
    )

    // Two steps are finished by what the tracking does, which is only read while someone watches
    onMount(() => tracking.watch())

    $effect(() => tutorial.noteJob(calibration.jobResult))

    // Dialogs open, close and grow without telling anyone, so the window looks where they are, once a frame
    $effect(() => {
        const element = box
        const area = element?.offsetParent
        if (!element || !area) return

        let handle = requestAnimationFrame(function follow() {
            handle = requestAnimationFrame(follow)

            const dialogs = [...document.querySelectorAll('.lt-dialog')].map(dialog => dialog.getBoundingClientRect())
            const size = { width: element.offsetWidth, height: element.offsetHeight }
            const rect = area.getBoundingClientRect()

            if (!folded) openSize = size
            if (dialogs.length === 0) insisted = false

            crowded = openSize !== null && !fitsInCorner(openSize, rect, dialogs)
            tutorial.corner = pickCorner(tutorial.corner, size, rect, [], dialogs)
        })

        return () => cancelAnimationFrame(handle)
    })

    function unfold() {
        tutorial.minimized = false
        insisted = crowded
    }
</script>

{#snippet stateIcon(state: StepState)}
    {#if state === 'done'}
        <Check size="1em" aria-hidden="true" />
    {:else if state === 'current'}
        <CircleDot size="1em" aria-hidden="true" />
    {:else if state === 'skipped'}
        <SkipForward size="1em" aria-hidden="true" />
    {:else}
        <Circle size="1em" aria-hidden="true" />
    {/if}
{/snippet}

<!-- Presses in here must not close an open dialog, which data-tour-layer tells it. Behind its own question it waits. -->
<aside
    bind:this={box}
    bind:offsetHeight={tutorial.height}
    class="window {tutorial.corner}"
    class:folded
    class:waiting={tutorial.asking}
    inert={tutorial.asking}
    aria-label={m.tutorial_title()}
    data-tour-layer
>
    {#if folded}
        <button type="button" class="pill" aria-expanded="false" onclick={unfold}>
            {m.tutorial_title()}
            <span class="count num">{progress}</span>
            <ChevronUp size="1em" aria-hidden="true" />
        </button>
    {:else}
        <header>
            <h2>{m.tutorial_title()}</h2>
            <span class="count num">{progress}</span>

            <IconButton size="sm" aria-label={m.tutorial_minimize()} onclick={() => (tutorial.minimized = true)}>
                <Minus size="1em" aria-hidden="true" />
            </IconButton>
            <IconButton size="sm" aria-label={m.tutorial_close()} onclick={() => tutorial.close()}>
                <X size="1em" aria-hidden="true" />
            </IconButton>
        </header>

        <ol>
            {#each TUTORIAL_STEPS as step, index (step.id)}
                {@const state = tutorial.states[index]}

                <li class={state}>
                    <button
                        type="button"
                        class="step"
                        aria-current={state === 'current' ? 'step' : undefined}
                        onclick={() => tutorial.select(index)}
                    >
                        <span class="icon">{@render stateIcon(state)}</span>
                        <span class="name">{step.label()}</span>
                        <span class="visually-hidden">{STATE_LABELS[state]()}</span>
                    </button>

                    {#if state === 'current'}
                        <div class="body">
                            <p>{step.text()}</p>

                            {#if tutorial.last && skippedSteps.length > 0}
                                <p>{m.tutorial_finish_skipped({ steps: skippedSteps.join(', ') })}</p>
                            {/if}

                            {#if tutorial.stepDone}
                                <p class="finished"><Check size="1em" aria-hidden="true" />{m.tutorial_step_done()}</p>
                            {/if}

                            {#if away}
                                <Button size="sm" onclick={() => tutorial.openPage()}>{m.tutorial_open_page()}</Button>
                            {/if}
                        </div>
                    {/if}
                </li>
            {/each}
        </ol>

        <footer>
            <Button variant="quiet" size="sm" disabled={tutorial.index === 0} onclick={() => tutorial.back()}>
                {m.tutorial_back()}
            </Button>

            <div class="forward">
                {#if tutorial.last}
                    <Button variant="primary" size="sm" onclick={() => tutorial.next()}>{m.tutorial_end()}</Button>
                {:else}
                    {#if !tutorial.stepDone}
                        <Button variant="quiet" size="sm" onclick={() => tutorial.skip()}>{m.tutorial_skip()}</Button>
                    {/if}

                    <!-- Gold says it is time to go on; until then the step itself is what to do -->
                    <Button
                        variant={tutorial.ready ? 'primary' : 'secondary'}
                        size="sm"
                        disabled={!tutorial.canNext}
                        onclick={() => tutorial.next()}
                    >
                        {m.tutorial_next()}
                    </Button>
                {/if}
            </div>
        </footer>
    {/if}
</aside>

<style>
    /*
     * Floats in a corner of the page beside the rail. Above dialogs (41) and menus (50), since steps lead into them, and
     * below the calibration overlay (60). An open dialog turns the pointer off for the rest of the app, but not here. The
     * distance from the edges is CORNER_MARGIN.
     */
    .window {
        position: absolute;
        z-index: 55;
        display: flex;
        flex-direction: column;
        width: 21rem;
        max-width: calc(100% - 2 * var(--s-4));
        max-height: calc(100% - 2 * var(--s-4));
        overflow: hidden;
        border-radius: var(--r-panel);
        background: var(--dusk);
        box-shadow: var(--lift);
        pointer-events: auto;
        /* Its own layer in a page change, or the page would be drawn over it for that moment */
        view-transition-name: tutorial;

        &.bottom-right,
        &.bottom-left {
            bottom: var(--s-4);
        }

        &.top-right,
        &.top-left {
            top: var(--s-4);
        }

        &.bottom-right,
        &.top-right {
            right: var(--s-4);
        }

        &.bottom-left,
        &.top-left {
            left: var(--s-4);
        }

        &.folded {
            width: auto;
            border-radius: var(--r-pill);
        }

        /* Under the dialog that asks whether to stop, and dimmed with everything else */
        &.waiting {
            z-index: 35;
        }
    }

    .pill {
        display: flex;
        align-items: center;
        gap: var(--s-2);
        padding: var(--s-2) var(--s-4);
        border: 0;
        background: var(--twilight-hi);
        font-weight: 500;

        &:hover {
            background: color-mix(in oklab, var(--twilight-hi) 92%, var(--hover-tint));
        }
    }

    /* A strip of its own tone, so the window reads as one over panels of the same colour */
    header {
        display: flex;
        flex: none;
        align-items: center;
        gap: var(--s-1);
        padding: var(--s-2) var(--s-2) var(--s-2) var(--s-4);
        background: var(--twilight-hi);
    }

    h2 {
        margin-right: var(--s-1);
        font-size: var(--fs-md);
    }

    .count {
        color: var(--ink-dim);
        font-size: var(--fs-sm);
        font-weight: 400;
    }

    header .count {
        flex: 1;
    }

    ol {
        flex: 1;
        min-height: 0;
        margin: 0;
        padding: var(--s-2);
        overflow-y: auto;
        list-style: none;
    }

    li {
        border-radius: var(--r-control);

        &.current {
            background: var(--moon-soft);
        }
    }

    .step {
        display: flex;
        align-items: center;
        gap: var(--s-3);
        width: 100%;
        padding: var(--s-1) var(--s-2);
        border: 0;
        border-radius: var(--r-control);
        background: transparent;
        color: var(--ink-dim);
        text-align: left;

        li:not(.current) &:hover {
            background: var(--twilight);
        }

        .current & {
            padding-top: var(--s-2);
            color: var(--moon);
            font-weight: 500;
        }

        .skipped &,
        .open & {
            color: var(--ink-dim);
        }

        &:focus-visible {
            outline-offset: -2px;
        }
    }

    .icon {
        display: grid;
        flex: none;

        .done & {
            color: var(--ok);
        }

        .open &,
        .skipped & {
            color: var(--ink-faint);
        }
    }

    .name {
        min-width: 0;
        overflow-wrap: anywhere;
    }

    /* Lines up with the step's name */
    .body {
        display: grid;
        justify-items: start;
        gap: var(--s-2);
        padding: 0 var(--s-3) var(--s-3) calc(var(--s-2) + 1em + var(--s-3));
        color: var(--ink);
        font-size: var(--fs-sm);
    }

    .finished {
        display: flex;
        align-items: center;
        gap: var(--s-1);
        color: var(--ok);
    }

    footer {
        display: flex;
        flex: none;
        align-items: center;
        justify-content: space-between;
        gap: var(--s-2);
        padding: 0 var(--s-3) var(--s-3);
    }

    .forward {
        display: flex;
        gap: var(--s-2);
    }
</style>
