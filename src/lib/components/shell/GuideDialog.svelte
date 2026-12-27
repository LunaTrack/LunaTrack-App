<script lang="ts">
    import type { Guide } from '$lib/guides'
    import { m } from '$lib/paraglide/messages'
    import { Button, Dialog } from '$lib/ui'

    interface Props {
        open: boolean
        guide: Guide
    }

    let { open = $bindable(), guide }: Props = $props()
</script>

<!-- A document of the repository, to read in the app. Its HTML is made from a file that ships with the app. -->
<Dialog bind:open title={guide.title} wide>
    <div class="guide">{@html guide.html}</div>

    {#snippet actions()}
        <Button onclick={() => (open = false)}>{m.dialog_close()}</Button>
    {/snippet}
</Dialog>

<style>
    .guide {
        display: grid;
        gap: var(--s-3);
        padding-right: var(--s-4);
        color: var(--ink);
        line-height: 1.6;
        word-break: keep-all;
        overflow-wrap: anywhere;
        user-select: text;

        & :global(h2) {
            margin-top: var(--s-4);
            font-size: var(--fs-lg);
        }

        & :global(ul) {
            display: grid;
            gap: var(--s-2);
            margin: 0;
            padding-left: var(--s-5);
        }

        & :global(li::marker) {
            color: var(--ink-faint);
        }

        & :global(code) {
            padding: 0 var(--s-1);
            border-radius: var(--r-control);
            background: var(--void);
            font-family: var(--font-code);
            font-size: 0.9em;
        }
    }
</style>
