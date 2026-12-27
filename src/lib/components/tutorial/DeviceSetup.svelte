<script lang="ts">
    import X from '@lucide/svelte/icons/x'
    import { m } from '$lib/paraglide/messages'
    import { client } from '$lib/state/client.svelte'
    import { tutorial } from '$lib/state/tutorial.svelte'
    import { SETUP_PAGES, trackersOnNetwork } from '$lib/tutorial/setup'
    import { Button, IconButton } from '$lib/ui'
    import FindPage from './setup/FindPage.svelte'
    import LightPage from './setup/LightPage.svelte'
    import PhonePage from './setup/PhonePage.svelte'
    import PowerPage from './setup/PowerPage.svelte'
    import WifiPage from './setup/WifiPage.svelte'

    const page = $derived(SETUP_PAGES[tutorial.setupPage])
    const last = $derived(tutorial.setupPage === SETUP_PAGES.length - 1)

    const found = $derived(trackersOnNetwork(client.devices))

    // Only the last page has something to wait for; the others are read and done away from the PC
    const ready = $derived(!last || found.length > 0)
    const title = $derived(last && found.length > 0 ? m.setup_find_found() : page.title())

    let heading = $state<HTMLElement>()
    let body = $state<HTMLElement>()

    // A new page starts at its title, for the eye and for a screen reader
    $effect(() => {
        void tutorial.setupPage

        body?.scrollTo(0, 0)
        heading?.focus()
    })

    function onKeydown(event: KeyboardEvent) {
        if (event.key !== 'Escape') return

        event.preventDefault()
        tutorial.closeSetup()
    }
</script>

<!-- Behind the question whether to stop, it waits -->
<div
    class="guide"
    role="dialog"
    aria-modal="true"
    aria-label={m.setup_title()}
    tabindex="-1"
    inert={tutorial.asking}
    onkeydown={onKeydown}
>
    <header>
        <h2>{m.setup_title()}</h2>

        <ol>
            {#each SETUP_PAGES as each, index (each.id)}
                <li>
                    <button
                        type="button"
                        aria-current={index === tutorial.setupPage ? 'step' : undefined}
                        onclick={() => (tutorial.setupPage = index)}
                    >
                        <span class="number num">{index + 1}</span>
                        {each.label()}
                    </button>
                </li>
            {/each}
        </ol>

        <IconButton aria-label={m.setup_close()} onclick={() => tutorial.closeSetup()}>
            <X size="1.1em" aria-hidden="true" />
        </IconButton>
    </header>

    <div class="body" bind:this={body}>
        <div class="page">
            <h1 bind:this={heading} tabindex="-1">{title}</h1>

            {#if page.id === 'power'}
                <PowerPage />
            {:else if page.id === 'light'}
                <LightPage />
            {:else if page.id === 'phone'}
                <PhonePage />
            {:else if page.id === 'wifi'}
                <WifiPage />
            {:else}
                <FindPage {found} />
            {/if}
        </div>
    </div>

    <footer>
        <Button variant="quiet" disabled={tutorial.setupPage === 0} onclick={() => (tutorial.setupPage -= 1)}>
            {m.tutorial_back()}
        </Button>

        <div class="forward">
            {#if last}
                <Button variant={ready ? 'primary' : 'secondary'} onclick={() => tutorial.finishSetup()}>
                    {m.setup_continue()}
                </Button>
            {:else}
                {#if !tutorial.setupAgain}
                    <Button variant="quiet" onclick={() => tutorial.finishSetup()}>{m.setup_already()}</Button>
                {/if}

                <Button variant="primary" onclick={() => (tutorial.setupPage += 1)}>{m.tutorial_next()}</Button>
            {/if}
        </div>
    </footer>
</div>

<style>
    /*
     * Covers the app below the title strip, so the window can still be moved and closed. Above the toasts (30), and under
     * the screen (54) that asks whether to stop. The layout makes what it covers inert.
     */
    .guide {
        position: fixed;
        inset: var(--header-h) 0 0;
        z-index: 32;
        display: grid;
        grid-template-rows: auto minmax(0, 1fr) auto;
        background: var(--night);
        outline: none;
        /* It and the row of icons are never there together, and share the layer that stays over a page change */
        view-transition-name: tutorial;
    }

    header,
    footer {
        display: flex;
        align-items: center;
        justify-content: space-between;
        gap: var(--s-4);
        padding: var(--s-3) var(--s-6);
    }

    h2 {
        font-size: var(--fs-lg);
    }

    ol {
        display: flex;
        gap: var(--s-1);
        margin: 0;
        padding: 0;
        list-style: none;

        & button {
            display: flex;
            align-items: center;
            gap: var(--s-2);
            padding: var(--s-1) var(--s-3) var(--s-1) var(--s-1);
            border: 0;
            border-radius: var(--r-pill);
            background: transparent;
            color: var(--ink-dim);

            &:hover {
                background: var(--dusk);
                color: var(--ink);
            }

            &[aria-current] {
                background: var(--moon-soft);
                color: var(--moon);
                font-weight: 500;
            }
        }
    }

    .number {
        display: grid;
        place-items: center;
        width: 1.75rem;
        height: 1.75rem;
        border-radius: 50%;
        background: var(--twilight);
        font-size: var(--fs-sm);
    }

    .body {
        overflow-y: auto;
    }

    /* Centred while it fits, and scrolled from its top when it does not */
    .page {
        display: grid;
        align-content: center;
        gap: var(--s-6);
        width: min(64rem, 100%);
        min-height: 100%;
        margin-inline: auto;
        padding: var(--s-4) var(--s-6);
    }

    /* Takes the focus on each page, but is nothing to act on */
    h1 {
        font-size: var(--fs-2xl);
        outline: none;
    }

    .forward {
        display: flex;
        gap: var(--s-2);
    }
</style>
