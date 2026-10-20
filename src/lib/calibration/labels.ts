import { m } from '$lib/paraglide/messages'

/** Every message function by key, for the lookup of keys that only the layout file knows. */
const messages: Record<string, unknown> = m

/**
 * Turn a layout label into display text. The layout file holds either a message key or plain text
 * (a user-edited layout may name things freely), so unknown keys are shown as they are.
 *
 * Messages are plain functions, not reactive: call this while rendering, inside the keyed locale block.
 *
 * @param key A message key or plain text.
 */
export function layoutLabel(key: string): string {
    const message = Object.hasOwn(messages, key) ? messages[key] : undefined

    return typeof message === 'function' ? (message as () => string)() : key
}
