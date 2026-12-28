<script lang="ts">
    import { resizeTo } from './splitter'

    interface Props {
        /** `vertical` is a line between columns, `horizontal` a line between rows. */
        orientation?: 'vertical' | 'horizontal'
        /** Size in px of the pane this handle sizes. */
        size: number
        min: number
        max: number
        /** Dragging below this size collapses the pane. */
        collapseAt?: number
        /** Size of the collapsed pane; 0 by default. */
        collapsedSize?: number
        /** True when the sized pane is after the handle, so dragging toward it grows it. */
        invert?: boolean
        /** Called with the new size on every pointer move and key press. */
        onResize: (size: number) => void
        /** Called with the final size when the pointer is released and after each key press. */
        onCommit?: (size: number) => void
        /** Called on a double click, which asks for the pane's default size. */
        onReset?: () => void
        /** Whether the handle is being dragged. */
        dragging?: boolean
        'aria-label': string
    }

    let {
        orientation = 'vertical',
        size,
        min,
        max,
        collapseAt,
        collapsedSize = 0,
        invert = false,
        onResize,
        onCommit,
        onReset,
        dragging = $bindable(false),
        'aria-label': ariaLabel
    }: Props = $props()

    /** How far an arrow key moves the handle. */
    const KEY_STEP = 16

    const limits = $derived({ min, max, collapseAt, collapsedSize })

    // A pane that can collapse reports its collapsed size as the smallest value
    const smallest = $derived(collapseAt === undefined ? min : collapsedSize)

    const collapsed = $derived(collapseAt !== undefined && size < min)

    // The drag is computed from where it started, not from the last move, so clamping never accumulates
    let startPosition = 0
    let startSize = 0
    let lastSize = 0

    function position(event: PointerEvent): number {
        return orientation === 'vertical' ? event.clientX : event.clientY
    }

    function onpointerdown(event: PointerEvent) {
        if (event.button !== 0) return

        event.preventDefault()
        ;(event.currentTarget as HTMLElement).setPointerCapture(event.pointerId)

        dragging = true
        startPosition = position(event)
        startSize = size
        lastSize = size
    }

    function onpointermove(event: PointerEvent) {
        if (!dragging) return

        const delta = position(event) - startPosition
        const next = resizeTo(startSize + (invert ? -delta : delta), limits)

        if (next === lastSize) return

        lastSize = next
        onResize(next)
    }

    // Release, cancel and a lost capture all end the drag; only the first one commits
    function finish() {
        if (!dragging) return

        dragging = false
        onCommit?.(lastSize)
    }

    function change(next: number) {
        if (next === size) return

        onResize(next)
        onCommit?.(next)
    }

    function onkeydown(event: KeyboardEvent) {
        const [shrink, grow] = orientation === 'vertical' ? ['ArrowLeft', 'ArrowRight'] : ['ArrowUp', 'ArrowDown']

        // The key pointing away from the start edge moves the handle that way, which grows a pane in front of it
        const direction = event.key === grow ? 1 : event.key === shrink ? -1 : 0

        if (direction !== 0) {
            event.preventDefault()

            const delta = (invert ? -direction : direction) * KEY_STEP

            if (collapsed && delta > 0) {
                // From a collapsed pane the first growing key opens it to its smallest usable size
                change(min)
            } else if (delta < 0 && collapseAt !== undefined && size <= min) {
                // From the smallest usable size a shrinking key collapses it, which a 16 px step alone could not
                change(resizeTo(collapseAt - 1, limits))
            } else {
                change(resizeTo(size + delta, limits))
            }
        } else if (event.key === 'Home') {
            event.preventDefault()
            change(smallest)
        } else if (event.key === 'End') {
            event.preventDefault()
            change(max)
        }
    }
</script>

<!-- A separator with a value is a focusable widget (ARIA window splitter), which the a11y rules do not know -->
<!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions -->
<div
    class="lt-splitter {orientation}"
    class:active={dragging}
    role="separator"
    tabindex="0"
    aria-orientation={orientation}
    aria-valuenow={size}
    aria-valuemin={smallest}
    aria-valuemax={max}
    aria-label={ariaLabel}
    {onpointerdown}
    {onpointermove}
    onpointerup={finish}
    onpointercancel={finish}
    onlostpointercapture={finish}
    {onkeydown}
    ondblclick={() => onReset?.()}
></div>

<style>
    /* A 7 px grab zone with a 1 px line drawn in its middle */
    .lt-splitter {
        position: relative;
        flex: none;
        touch-action: none;
        outline: none;

        &::before {
            content: '';
            position: absolute;
            background: var(--twilight-hi);
            transition: background-color var(--t-quick) var(--ease);
        }

        &.vertical {
            width: 7px;
            height: 100%;
            cursor: col-resize;

            &::before {
                inset-block: 0;
                left: 3px;
                width: 1px;
            }
        }

        &.horizontal {
            width: 100%;
            height: 7px;
            cursor: row-resize;

            &::before {
                inset-inline: 0;
                top: 3px;
                height: 1px;
            }
        }

        &:hover::before,
        &:focus-visible::before,
        &.active::before {
            background: var(--moon);
        }

        /* A thicker line, so focus does not rely on colour alone */
        &.vertical:focus-visible::before {
            left: 2px;
            width: 3px;
        }

        &.horizontal:focus-visible::before {
            top: 2px;
            height: 3px;
        }
    }
</style>
