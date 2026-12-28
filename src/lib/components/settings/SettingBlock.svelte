<script lang="ts">
    import type { Snippet } from 'svelte'

    interface Props {
        /** Names the block; the items below it are set under this heading. */
        label?: string
        /** A small reading under the label. */
        hint?: string
        /** The rows and content that belong together; no line is drawn between them. */
        children: Snippet
    }

    let { label, hint, children }: Props = $props()
</script>

<!-- One setting: the group draws a single line before the whole block, never between what is inside it -->
<div class="setting block">
    {#if label}
        <div class="head">
            <p>{label}</p>

            {#if hint}
                <p class="hint">{hint}</p>
            {/if}
        </div>
    {/if}

    <div class="items" class:headed={label !== undefined}>
        {@render children()}
    </div>
</div>

<style>
    .block {
        container-type: inline-size;
        width: 100%;
    }

    .hint {
        color: var(--ink-faint);
        font-size: var(--fs-sm);
    }

    /* A column of flex, not a grid, so the gap of a row that opens or closes goes with it (`reveal`) */
    .items {
        display: flex;
        flex-direction: column;
        gap: var(--s-3);
        min-width: 0;
    }

    .items.headed {
        margin-top: var(--s-3);
    }
</style>
