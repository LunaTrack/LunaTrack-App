import type { Attachment } from 'svelte/attachments'

/**
 * Let the mark of the chosen item slide to the next one: `<nav {@attach glide("[aria-current='page']")}>`. The mark itself
 * is drawn by `app.css` under `[data-glide]`, with the corners of `--glide-r`.
 *
 * @param chosen Selector of the chosen item, which is a child of the element.
 */
export function glide(chosen: string): Attachment<HTMLElement> {
    return list => {
        // The item the mark is on; null while nothing is chosen
        let marked: Element | null = null

        /** Put the mark where the chosen item is. Only a change of the item slides; a new layout is followed at once. */
        function place() {
            const item = list.querySelector<HTMLElement>(`:scope > ${chosen}`)

            if (item === null) {
                marked = null
                list.dataset.glide = 'off'

                return
            }

            // Offsets, since a rectangle would be off while a dialog or a page around the list is still coming in
            const measures = {
                '--glide-x': `${item.offsetLeft}px`,
                '--glide-y': `${item.offsetTop}px`,
                '--glide-w': `${item.offsetWidth}px`,
                '--glide-h': `${item.offsetHeight}px`
            }

            const same = Object.entries(measures).every(([name, value]) => list.style.getPropertyValue(name) === value)

            // Nothing new, so a slide under way goes on
            if (same && marked === item) return

            list.dataset.glide = marked !== null && marked !== item ? 'move' : 'still'
            marked = item

            for (const [name, value] of Object.entries(measures)) list.style.setProperty(name, value)
        }

        // The size of any item can move the others, such as with another text size
        const sizes = new ResizeObserver(place)

        function watchSizes() {
            sizes.disconnect()
            sizes.observe(list)

            for (const item of list.children) sizes.observe(item)
        }

        const changes = new MutationObserver(records => {
            if (records.some(record => record.type === 'childList' && record.target === list)) watchSizes()

            place()
        })

        // The mark is placed against the list, so this comes before the first measure
        list.dataset.glide = 'off'

        place()
        watchSizes()

        changes.observe(list, { childList: true, subtree: true, attributeFilter: ['data-state', 'aria-current'] })

        return () => {
            changes.disconnect()
            sizes.disconnect()
        }
    }
}
