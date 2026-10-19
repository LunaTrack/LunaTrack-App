<script lang="ts">
    import type { Snippet } from 'svelte'

    interface Props {
        label: string
        hint?: string
        /** The control; receives the id of the label so it can name itself after it. */
        children: Snippet<[{ labelId: string }]>
    }

    let { label, hint, children }: Props = $props()

    const labelId = $props.id()
</script>

<div class="row">
    <div class="text">
        <p id={labelId}>{label}</p>

        {#if hint}
            <p class="hint">{hint}</p>
        {/if}
    </div>

    <div class="control">
        {@render children({ labelId })}
    </div>
</div>

<style>
    .row {
        display: flex;
        align-items: center;
        justify-content: space-between;
        gap: var(--s-6);
    }

    .text {
        min-width: 0;
    }

    .hint {
        color: var(--ink-faint);
        font-size: var(--fs-sm);
    }

    .control {
        display: flex;
        flex: none;
        align-items: center;
        justify-content: flex-end;
        gap: var(--s-3);
    }
</style>
