<script lang="ts">
    import { Switch } from 'bits-ui'

    let { checked = $bindable(false), ...rest }: Switch.RootProps = $props()
</script>

<Switch.Root bind:checked {...rest} class="lt-switch">
    <Switch.Thumb class="lt-switch-thumb" />
</Switch.Root>

<style>
    :global(.lt-switch) {
        flex: none;
        width: 2.5rem;
        height: 1.4rem;
        padding: 0.2rem;
        border: 0;
        border-radius: var(--r-pill);
        background: var(--twilight);
        transition:
            background-color var(--t-mid) var(--ease),
            opacity var(--t-quick) var(--ease);

        &[data-state='checked'] {
            background: var(--moon);
        }

        &[data-disabled] {
            opacity: 0.4;
            cursor: default;
        }
    }

    :global(.lt-switch-thumb) {
        display: block;
        width: 1rem;
        height: 1rem;
        border-radius: 50%;
        background: var(--ink);
        transition:
            translate var(--t-mid) var(--ease),
            background-color var(--t-mid) var(--ease);

        &[data-state='checked'] {
            translate: 1.1rem 0;
            background: var(--night);
        }
    }
</style>
