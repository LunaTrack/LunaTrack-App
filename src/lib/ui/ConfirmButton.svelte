<script lang="ts">
    import type { Snippet } from 'svelte'
    import Button from './Button.svelte'
    import ConfirmBubble from './ConfirmBubble.svelte'
    import IconButton from './IconButton.svelte'

    interface Props {
        /** Text of the button; with `compact` it is the tooltip and the accessible name. */
        label: string
        /** What the bubble at the button asks. */
        question: string
        /** Text of the button in the bubble that goes ahead; the label, unless given. */
        action?: string
        /** `danger` for what throws something away or lowers a protection. */
        tone?: 'danger' | 'primary'
        icon?: Snippet
        /** Icon only: a square button. */
        compact?: boolean
        /** The size of the buttons it stands beside. */
        size?: 'sm' | 'md'
        disabled?: boolean
        /** Called once the user has agreed in the bubble. */
        onConfirm: () => void
    }

    let {
        label,
        question,
        action = label,
        tone = 'danger',
        icon,
        compact = false,
        size = 'sm',
        disabled = false,
        onConfirm
    }: Props = $props()
</script>

<ConfirmBubble {question} {action} {tone} {disabled} {onConfirm}>
    {#snippet trigger(props)}
        {#if compact}
            <IconButton {...props} {size} aria-label={label}>
                {@render icon?.()}
            </IconButton>
        {:else}
            <Button {...props} {size} {icon}>{label}</Button>
        {/if}
    {/snippet}
</ConfirmBubble>
