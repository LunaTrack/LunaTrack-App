<script lang="ts">
    import type { Snippet } from 'svelte'

    interface Props {
        /** The picture beside the text. */
        figure: Snippet
        children: Snippet
    }

    let { figure, children }: Props = $props()
</script>

<!-- One page of the setup guide: a picture, and what to do beside it -->
<div class="sheet">
    <div class="figure" aria-hidden="true">{@render figure()}</div>

    <div class="text">{@render children()}</div>
</div>

<style>
    .sheet {
        display: grid;
        grid-template-columns: 20rem minmax(0, 1fr);
        align-items: center;
        gap: calc(2 * var(--s-8));
    }

    .figure {
        display: grid;
        justify-items: center;

        & :global(svg) {
            display: block;
            width: 100%;
            height: auto;
            /* Never taller than the page has room for beside the title and the buttons */
            max-height: min(27rem, calc(100vh - 16rem));
        }
    }

    .text {
        display: grid;
        gap: var(--s-4);
        /* Korean breaks between words, not inside them */
        word-break: keep-all;

        /* The numbers say what the order of work is, so they stand out from the text */
        & :global(ol) {
            display: grid;
            gap: var(--s-4);
            margin: 0;
            padding: 0;
            counter-reset: step;
            list-style: none;
        }

        & :global(ol > li) {
            display: grid;
            grid-template-columns: 1.75rem minmax(0, 1fr);
            gap: var(--s-1) var(--s-3);
            counter-increment: step;

            &::before {
                content: counter(step);
                display: grid;
                place-items: center;
                width: 1.75rem;
                height: 1.75rem;
                border-radius: 50%;
                background: var(--twilight);
                font-size: var(--fs-sm);
                font-weight: 500;
            }
        }

        & :global(ol > li > *) {
            grid-column: 2;
            padding-top: 0.1rem;
        }

        /* A name or an address to look for or type, so it can be selected */
        & :global(code) {
            justify-self: start;
            padding: var(--s-1) var(--s-3);
            border-radius: var(--r-control);
            background: var(--void);
            font-family: var(--font-code);
            font-size: var(--fs-md);
            user-select: text;
        }

        & :global(.aside) {
            color: var(--ink-dim);
        }

        /* The help behind a Collapsible */
        & :global(.help) {
            display: grid;
            gap: var(--s-3);
            padding-left: var(--s-6);
            color: var(--ink-dim);
        }
    }
</style>
