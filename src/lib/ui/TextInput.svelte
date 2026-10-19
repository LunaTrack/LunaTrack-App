<script lang="ts">
    import type { HTMLInputAttributes } from 'svelte/elements'

    interface Props extends Omit<HTMLInputAttributes, 'value'> {
        value?: string
        /** The element itself, for moving focus. */
        ref?: HTMLInputElement
    }

    let { value = $bindable(''), ref = $bindable(), ...rest }: Props = $props()
</script>

<input bind:this={ref} bind:value class="lt-input" {...rest} />

<style>
    .lt-input {
        width: 100%;
        padding: var(--s-2) var(--s-3);
        border: 0;
        border-radius: var(--r-control);
        background: var(--void);
        color: var(--ink);
        font-size: var(--fs-md);

        &::placeholder {
            color: var(--ink-faint);
        }

        &:disabled {
            opacity: 0.4;
        }
    }
</style>
