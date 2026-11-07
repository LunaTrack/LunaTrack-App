<script lang="ts">
    import { m } from '$lib/paraglide/messages'
    import { Button, Dialog } from '$lib/ui'

    interface Props {
        open: boolean
        title: string
        /** What the list below is about. */
        intro: string
        /** The risks, one line each. */
        risks: string[]
        confirmLabel: string
        /** Shows the confirm button in the danger tone, for a step that can break things. */
        danger?: boolean
        onconfirm: () => void
    }

    let { open = $bindable(), title, intro, risks, confirmLabel, danger = false, onconfirm }: Props = $props()
</script>

<Dialog bind:open {title}>
    <p>{intro}</p>

    <ul>
        {#each risks as risk (risk)}
            <li>{risk}</li>
        {/each}
    </ul>

    {#snippet actions()}
        <Button onclick={() => (open = false)}>{m.common_cancel()}</Button>

        <Button
            variant={danger ? 'danger' : 'primary'}
            onclick={() => {
                open = false
                onconfirm()
            }}
        >
            {confirmLabel}
        </Button>
    {/snippet}
</Dialog>

<style>
    ul {
        display: grid;
        gap: var(--s-1);
        margin: var(--s-2) 0 0;
        padding-left: var(--s-5);
    }
</style>
