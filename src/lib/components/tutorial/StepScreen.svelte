<script lang="ts">
    import { Dialog } from 'bits-ui'
    import GuideButton from '$lib/components/shell/GuideButton.svelte'
    import { m } from '$lib/paraglide/messages'
    import { tutorial, type Opening } from '$lib/state/tutorial.svelte'
    import { vr } from '$lib/state/vr.svelte'
    import { TUTORIAL_STEPS } from '$lib/tutorial/steps'
    import { Button } from '$lib/ui'
    import Emphasis from './Emphasis.svelte'
    import { STEP_ICONS } from './stepIcons'

    // What it shows, kept while it fades out
    let shown = $state.raw<Opening>({ kind: 'start', index: 0 })

    // A dialog is open under it, which covers the title strip too and must not get the focus
    let overDialog = $state(false)

    // The screen whose main button has the focus
    let focused: string | null = null

    let actions: HTMLElement | undefined = $state()

    // A start of SteamVR that did not get as far as a status, which has its own error
    let failure = $state<string | null>(null)

    $effect.pre(() => {
        // While its page opens, the screen stays as the user pressed it
        if (!tutorial.opening || tutorial.starting) return

        shown = tutorial.opening
        overDialog = document.querySelector('.lt-dialog') !== null
    })

    const { kind, index } = $derived(shown)
    const step = $derived(TUTORIAL_STEPS[index])
    const Icon = $derived(STEP_ICONS[step.id])

    const seenDone = $derived(tutorial.seenDone(index))

    // Those that were passed over by moving on to a later one, too
    const skippedSteps = $derived(
        TUTORIAL_STEPS.filter((_, other) => ['skipped', 'open'].includes(tutorial.states[other])).map(each => each.label())
    )

    const title = $derived(kind === 'stop' ? m.tutorial_stop_title() : step.label())

    /** The one line under the title. A step that waits for SteamVR says why, and the end what is still left. */
    const text = $derived.by(() => {
        if (kind === 'stop') return m.tutorial_stop_body()
        if (kind === 'finish' && skippedSteps.length > 0) return m.tutorial_finish_skipped({ steps: skippedSteps.join(', ') })

        return kind === 'vr' && step.vr ? step.vr.reason() : step.text()
    })

    const vrError = $derived(vr.connecting ? null : (vr.status?.error ?? failure))

    /** SteamVR is on this PC, so it can be started. */
    const canStartVr = $derived(vr.status?.runtime === 'installed')

    const vrState = $derived.by(() => {
        if (vr.connecting) return m.tutorial_vr_starting()
        if (vr.status === null) return m.tutorial_vr_checking()
        if (vr.status.runtime === 'missing') return m.tutorial_vr_missing()
        if (vr.status.runtime === 'unsupported') return m.vr_unsupported()

        return m.tutorial_vr_stopped()
    })

    /** The small line under the buttons: how to come back to the tutorial. */
    const foot = $derived(kind === 'vr' ? m.tutorial_vr_skip() : kind === 'finish' ? m.tutorial_finish_again() : null)

    // Enter goes on from each screen, also when one gives way to the next. Skip alone is nothing to press by accident.
    $effect(() => {
        const ready = tutorial.opening && actions && (kind !== 'vr' || canStartVr)
        const screen = ready ? `${kind} ${index}` : null

        if (screen !== null && screen !== focused) actions?.querySelector<HTMLElement>('button:last-of-type')?.focus()

        focused = screen
    })

    async function startVr() {
        failure = null
        failure = await vr.connect()

        // The user pressed Start already, so the step begins without another press
        if (vr.connected && tutorial.opening?.kind === 'start') await tutorial.begin()
    }
</script>

<!--
    A dialog, so it comes before one that is open under it. Otherwise the title strip and the row of icons stay in use, and
    the layout makes the rest inert.
-->
<Dialog.Root open={tutorial.opening !== null}>
    <Dialog.Portal>
        <Dialog.Content
            class={['lt-step-screen', overDialog && 'lt-step-screen-whole']}
            trapFocus={overDialog}
            preventScroll={false}
            onOpenAutoFocus={event => event.preventDefault()}
            onInteractOutside={event => event.preventDefault()}
            onEscapeKeydown={event => {
                event.preventDefault()
                tutorial.dismiss()
            }}
            data-tour-layer
        >
            <!-- Each step comes in anew -->
            {#key `${kind === 'stop'} ${index}`}
                <div class="picture part"><Icon size="50%" strokeWidth={1.8} aria-hidden="true" /></div>

                <div class="words part">
                    {#if kind !== 'stop'}
                        <p class="count num">{m.tutorial_progress({ index: index + 1, count: TUTORIAL_STEPS.length })}</p>
                    {/if}

                    <Dialog.Title class="lt-step-title">{title}</Dialog.Title>
                    <Dialog.Description class="lt-step-text"><Emphasis {text} /></Dialog.Description>

                    {#if kind === 'vr'}
                        <p class="note strong" role="status">{vrState}</p>

                        {#if vrError}
                            <p class="note error" role="alert">{vrError}</p>
                        {/if}
                    {:else if kind !== 'stop' && kind !== 'finish'}
                        {#if kind === 'done' || (kind === 'look' && seenDone)}
                            <p class="note strong">{m.tutorial_step_finished()}</p>
                        {/if}

                        {#if step.note}
                            <p class="note"><Emphasis text={step.note()} /></p>
                        {/if}

                        {#if step.guide}
                            <div class="guide"><GuideButton id={step.guide} variant="secondary" /></div>
                        {/if}
                    {/if}
                </div>
            {/key}

            <!-- The main one comes last; its place is where the next screen has it too -->
            <div class="actions" bind:this={actions}>
                {#if kind === 'stop'}
                    <Button size="lg" onclick={() => tutorial.dismiss()}>{m.common_cancel()}</Button>
                    <Button size="lg" variant="primary" onclick={() => tutorial.stop()}>{m.tutorial_stop_confirm()}</Button>
                {:else if kind === 'look'}
                    <Button size="lg" onclick={() => tutorial.dismiss()}>{m.tutorial_return()}</Button>

                    {#if !seenDone && index < TUTORIAL_STEPS.length - 1}
                        <Button size="lg" variant="primary" onclick={() => tutorial.move(index)}>{m.tutorial_move()}</Button>
                    {/if}
                {:else if kind === 'finish'}
                    <Button size="lg" variant="primary" onclick={() => tutorial.next()}>{m.tutorial_end()}</Button>
                {:else if kind === 'done'}
                    <Button size="lg" variant="primary" onclick={() => tutorial.next()}>{m.tutorial_next()}</Button>
                {:else}
                    <Button size="lg" onclick={() => tutorial.skip()}>{m.tutorial_skip()}</Button>

                    {#if step.already}
                        <Button size="lg" onclick={() => tutorial.already()}>{m.tutorial_already()}</Button>
                    {/if}

                    {#if kind === 'start'}
                        <Button size="lg" variant="primary" onclick={() => tutorial.begin()}>{m.tutorial_begin()}</Button>
                    {:else if kind === 'resume'}
                        <Button size="lg" variant="primary" onclick={() => tutorial.begin()}>{m.tutorial_resume()}</Button>
                    {:else if canStartVr}
                        <Button size="lg" variant="primary" busy={vr.connecting} onclick={startVr}>{m.tutorial_vr_start()}</Button
                        >
                    {/if}
                {/if}
            </div>

            <!-- Good to know, but not what the screen asks -->
            {#if foot !== null}
                {#key index}
                    <p class="foot part">{foot}</p>
                {/key}
            {/if}
        </Dialog.Content>
    </Dialog.Portal>
</Dialog.Root>

<style>
    /*
     * Covers the app below the title strip, so the window can still be moved. Over dialogs (41), which a step may have open,
     * and under the row of icons (55).
     */
    :global(.lt-step-screen) {
        position: fixed;
        inset: var(--header-h) 0 0;
        z-index: 54;
        container-type: size;
        display: flex;
        flex-direction: column;
        align-items: center;
        gap: min(2rem, 3vh);
        padding: var(--s-4) var(--s-6) calc(var(--tour-room) + var(--s-4));
        overflow-y: auto;
        background: var(--tour-screen);
        color: var(--tour-ink);
        text-align: center;
        /* Lines of about the same length, so the eye runs down the middle */
        text-wrap: balance;
        word-break: keep-all;
        outline: none;
        pointer-events: auto;
        view-transition-name: tutorial-screen;

        /* Centred while it fits, and scrolled from its top when it does not */
        &::before,
        &::after {
            content: '';
            flex: 1;
        }

        &[data-state='open'] {
            animation: enter 220ms var(--ease);
        }

        /* An animation of its own name: the same one reversed would not start again, and the screen would be cut off */
        &[data-state='closed'] {
            animation: leave 220ms var(--ease) forwards;
        }
    }

    :global(.lt-step-screen-whole) {
        top: 0;
    }

    /* The parts come in alike, one shortly after the other */
    .part {
        animation: settle 420ms var(--ease) backwards;
    }

    .words {
        animation-delay: 50ms;
    }

    .foot {
        animation-delay: 100ms;
    }

    .picture {
        display: grid;
        flex: none;
        place-items: center;
        width: min(7.5rem, 16vh);
        aspect-ratio: 1;
        border-radius: 50%;
        background: var(--moon);
        color: var(--night);
    }

    /* The smallest window with large text has no room for it, and the row of icons shows it too */
    @container (height < 38rem) {
        .picture {
            display: none;
        }
    }

    .words {
        display: grid;
        justify-items: center;
        gap: var(--s-2);
    }

    .count {
        color: var(--tour-ink-dim);
        font-size: var(--fs-lg);
    }

    :global(.lt-step-title) {
        margin: 0;
        font-family: var(--font-display);
        font-size: min(3.9rem, 8vh);
        font-weight: 700;
        letter-spacing: -0.02em;
        line-height: 1.2;
    }

    :global(.lt-step-text) {
        max-width: 44rem;
        font-size: 1.7rem;
        line-height: 1.5;

        /* Gold is what to act on */
        & :global(strong) {
            color: var(--star);
            font-weight: 700;
        }
    }

    .guide {
        margin-top: var(--s-3);
    }

    .note {
        max-width: 40rem;
        color: var(--tour-ink-dim);
        font-size: var(--fs-lg);

        &.strong {
            color: var(--tour-ink);
        }

        &.error {
            color: color-mix(in oklab, var(--bad) 60%, white);
        }
    }

    .actions {
        display: flex;
        gap: var(--s-3);
    }

    .foot {
        max-width: 40rem;
        color: var(--tour-ink-dim);
        font-size: var(--fs-md);
        opacity: 0.75;
    }

    @keyframes enter {
        from {
            opacity: 0;
        }
    }

    @keyframes leave {
        to {
            opacity: 0;
        }
    }

    @keyframes settle {
        from {
            opacity: 0;
            transform: translateY(18px);
        }
    }
</style>
