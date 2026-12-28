<script lang="ts">
    import { guideIn, type GuideId } from '$lib/guides'
    import { externalLinks } from '$lib/links'
    import { m } from '$lib/paraglide/messages'
    import { guide } from '$lib/state/guide.svelte'
    import { settings } from '$lib/state/settings.svelte'
    import { Button, Dialog } from '$lib/ui'

    // The one that is open, kept while the dialog fades out
    let shown = $state<GuideId>('safety')

    $effect.pre(() => {
        if (guide.id !== null) shown = guide.id
    })

    const { title, html } = $derived(guideIn(shown, settings.value.locale))
</script>

<!--
    A document of the repository, to read in the app. Its HTML is made from a file that ships with the app. It goes on top,
    since the tutorial's screens lead to it too.
-->
<Dialog bind:open={() => guide.id !== null, open => !open && guide.close()} {title} wide top>
    <div class="guide" {@attach externalLinks}>{@html html}</div>

    {#snippet actions()}
        <Button onclick={() => guide.close()}>{m.dialog_close()}</Button>
    {/snippet}
</Dialog>

<style>
    .guide {
        display: grid;
        grid-template-columns: minmax(0, 1fr);
        gap: var(--s-3);
        padding-right: var(--s-4);
        color: var(--ink);
        line-height: 1.6;
        word-break: keep-all;
        overflow-wrap: anywhere;
        user-select: text;

        /* A second part of the document, after the line break that sets it apart on GitHub */
        & :global(h1) {
            padding-top: var(--s-6);
            border-top: 1px solid var(--twilight-hi);
            font-size: var(--fs-xl);
        }

        & > :global(br) {
            display: none;
        }

        & :global(h2) {
            margin-top: var(--s-4);
            font-size: var(--fs-lg);
        }

        & :global(h3) {
            margin-top: var(--s-2);
            font-size: var(--fs-md);
        }

        & :global(:is(ul, ol)) {
            display: grid;
            grid-template-columns: minmax(0, 1fr);
            gap: var(--s-2);
            margin: 0;
            padding-left: var(--s-5);
        }

        & :global(li::marker) {
            color: var(--ink-faint);
        }

        & :global(a) {
            color: var(--moon);
            text-underline-offset: 0.2em;
        }

        & :global(code) {
            padding: 0 var(--s-1);
            border-radius: var(--r-control);
            background: var(--void);
            font-family: var(--font-code);
            font-size: 0.9em;
        }

        & :global(pre) {
            margin: var(--s-2) 0 0;
            padding: var(--s-2) var(--s-3);
            border-radius: var(--r-control);
            background: var(--void);
            white-space: pre-wrap;
        }

        & :global(pre code) {
            padding: 0;
        }

        & :global(table) {
            width: 100%;
            border-collapse: collapse;
            overflow-wrap: break-word;
        }

        /* The name of a file stays on one line, and the other columns give way */
        & :global(td a) {
            white-space: nowrap;
        }

        & :global(:is(th, td)) {
            padding: var(--s-2) var(--s-4) var(--s-2) 0;
            border-bottom: 1px solid var(--twilight-hi);
            text-align: left;
            vertical-align: top;
        }

        & :global(th) {
            color: var(--ink-dim);
            font-size: var(--fs-sm);
            font-weight: 500;
        }
    }
</style>
