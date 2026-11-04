<script lang="ts">
    import Check from '@lucide/svelte/icons/check'
    import RotateCcw from '@lucide/svelte/icons/rotate-ccw'
    import { IconButton } from '$lib/ui'

    interface Props {
        /** What the button does; spoken, and shown as the tooltip. */
        label: string
        /** The same while the button waits for a second click. */
        confirmLabel: string
        disabled?: boolean
        /** Called on the second click, within `timeoutMs` of the first. */
        onConfirm: () => void
        /** How long the button waits for the second click before it relaxes. */
        timeoutMs?: number
    }

    let { label, confirmLabel, disabled = false, onConfirm, timeoutMs = 3000 }: Props = $props()

    let armed = $state(false)

    // The armed state ends by itself, so a forgotten click never leaves a loaded button behind.
    $effect(() => {
        if (!armed) return

        const timer = setTimeout(() => (armed = false), timeoutMs)

        return () => clearTimeout(timer)
    })

    function click() {
        if (!armed) {
            armed = true

            return
        }

        armed = false
        onConfirm()
    }

    function onkeydown(event: KeyboardEvent) {
        if (event.key === 'Escape' && armed) {
            event.stopPropagation()
            armed = false
        }
    }
</script>

<!-- A reset throws a setting away, so it asks twice: the first click turns the icon into a red check -->
<IconButton
    size="sm"
    tone={armed ? 'bad' : 'neutral'}
    aria-label={armed ? confirmLabel : label}
    {disabled}
    onclick={click}
    onblur={() => (armed = false)}
    {onkeydown}
>
    {#if armed}
        <Check size="1em" aria-hidden="true" />
    {:else}
        <RotateCcw size="1em" aria-hidden="true" />
    {/if}
</IconButton>
