<script lang="ts">
    import type { Snippet } from 'svelte'

    interface Props {
        label: string
        hint?: string
        error?: string | null
        /** The control; receives the generated id so the label points at it. */
        children: Snippet<[{ id: string }]>
    }

    let { label, hint, error = null, children }: Props = $props()

    const id = $props.id()
</script>

<div class="field">
    <label for={id}>{label}</label>

    {@render children({ id })}

    {#if error}
        <p class="error" role="alert">{error}</p>
    {:else if hint}
        <p class="hint">{hint}</p>
    {/if}
</div>

<style>
    .field {
        display: grid;
        gap: var(--s-2);
        justify-items: start;
    }

    label {
        color: var(--ink-dim);
        font-size: var(--fs-sm);
    }

    .hint {
        color: var(--ink-faint);
        font-size: var(--fs-xs);
    }

    .error {
        color: var(--bad);
        font-size: var(--fs-xs);
    }
</style>
