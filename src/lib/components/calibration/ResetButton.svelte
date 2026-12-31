<script lang="ts">
    import RotateCcw from '@lucide/svelte/icons/rotate-ccw'
    import { m } from '$lib/paraglide/messages'
    import { ConfirmButton } from '$lib/ui'

    interface Props {
        /** What the button does; spoken, and shown as the tooltip. */
        label: string
        /** What the bubble at the button asks, since a reset throws a setting away. */
        question: string
        /** Called once the user has agreed in the bubble. */
        onConfirm: () => void
    }

    let { label, question, onConfirm }: Props = $props()
</script>

<ConfirmButton compact {label} {question} action={m.common_reset()} {onConfirm}>
    {#snippet icon()}<RotateCcw size="1em" aria-hidden="true" />{/snippet}
</ConfirmButton>
