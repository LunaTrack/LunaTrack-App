<script lang="ts">
    import { Popover } from 'bits-ui'
    import type { Snippet } from 'svelte'
    import { m } from '$lib/paraglide/messages'
    import Button from './Button.svelte'

    interface Props {
        /** What the bubble asks. Null while there is nothing to ask, so that a press on the button acts at once. */
        question: string | null
        /** Text of the button in the bubble that goes ahead. */
        action: string
        /** `danger` for what throws something away or lowers a protection. */
        tone?: 'danger' | 'primary'
        disabled?: boolean
        /** Called once the user has agreed. */
        onConfirm: () => void
        /** The button the bubble points at, which takes the given props. */
        trigger: Snippet<[Record<string, unknown>]>
    }

    let { question, action, tone = 'danger', disabled = false, onConfirm, trigger }: Props = $props()

    const questionId = $props.id()

    let open = $state(false)

    // The bubble still shows its question while it fades out, when what it asked about may be gone
    let asked = $state<string | null>(null)

    // The question only stands while the button could be pressed and there is something to ask
    $effect(() => {
        if (disabled || question === null) open = false
    })

    function setOpen(next: boolean) {
        if (next && question === null) {
            onConfirm()

            return
        }

        asked = question
        open = next
    }

    function agree() {
        setOpen(false)
        onConfirm()
    }
</script>

<Popover.Root bind:open={() => open, setOpen}>
    <Popover.Trigger {disabled}>
        {#snippet child({ props })}
            {@render trigger(props)}
        {/snippet}
    </Popover.Trigger>

    <Popover.Portal>
        <Popover.Content
            class="lt-confirm"
            role="alertdialog"
            aria-labelledby={questionId}
            sideOffset={4}
            arrowPadding={14}
            collisionPadding={12}
        >
            <p id={questionId}>{open ? question : asked}</p>

            <!-- Cancel comes first, so it has the focus and a second Enter throws nothing away -->
            <div class="actions">
                <Button size="sm" variant="quiet" onclick={() => setOpen(false)}>{m.common_cancel()}</Button>
                <Button size="sm" variant={tone} onclick={agree}>{action}</Button>
            </div>

            <Popover.Arrow class="lt-confirm-tail" width={16} height={8} />
        </Popover.Content>
    </Popover.Portal>
</Popover.Root>

<style>
    /* A floating surface. It is a step brighter than the panels it lies on, or its tail would not show there. */
    :global(.lt-confirm) {
        z-index: 50;
        display: grid;
        gap: var(--s-3);
        max-width: min(20rem, calc(100vw - 2 * var(--s-4)));
        padding: var(--s-3) var(--s-4);
        border-radius: var(--r-panel);
        background: var(--twilight);
        box-shadow: var(--lift);
        color: var(--ink);
        font-size: var(--fs-sm);
        outline: none;
    }

    :global(.lt-confirm-tail) {
        color: var(--twilight);

        /* On the text line it would leave a gap to the bubble */
        & > :global(svg) {
            display: block;
        }
    }

    p {
        text-wrap: pretty;
        word-break: keep-all;
        overflow-wrap: anywhere;
    }

    .actions {
        /* The quiet button lights up in this colour, which is the bubble's own */
        --twilight: var(--twilight-hi);

        display: flex;
        justify-content: flex-end;
        gap: var(--s-2);
    }
</style>
