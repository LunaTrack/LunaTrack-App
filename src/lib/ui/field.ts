import type { Attachment } from 'svelte/attachments'
import { on } from 'svelte/events'

/**
 * What the fields for a number share: entering one selects the number, so that typing replaces it, and Escape only gives up
 * what was typed. Without this it would also close the dialog around the field, along with every other edit there.
 *
 * @param cancel Drops what was typed.
 */
export function numberField(cancel: () => void): Attachment<HTMLInputElement> {
    return input => {
        // The press under way is the one that enters the field
        let entering = false

        const listeners = [
            on(input, 'pointerdown', () => (entering = document.activeElement !== input)),

            on(input, 'focus', () => {
                if (!entering) input.select()
            }),

            // A press puts the cursor somewhere after the focus came, so this waits for its end. What it marked stays.
            on(input, 'click', () => {
                if (entering && input.selectionStart === input.selectionEnd) input.select()

                entering = false
            }),

            // On the field itself: Svelte's own handlers run at the document, next to the dialog's
            on(input, 'keydown', event => {
                if (event.key !== 'Escape') return

                event.stopPropagation()
                cancel()
                input.blur()
            })
        ]

        return () => listeners.forEach(remove => remove())
    }
}
