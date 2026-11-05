/** Length of the tone, in ms. */
const BEEP_MS = 180

/** Pitch of the tone, in Hz. A low sine sounds soft. */
const BEEP_HZ = 440

/** Peak volume, well below full scale. */
const BEEP_GAIN = 0.12

/**
 * Play one short, soft tone, for the user who cannot look at the screen. Does nothing where Web Audio is missing,
 * as in the tests, and never throws.
 */
export function beep(): void {
    try {
        const AudioContextClass =
            globalThis.AudioContext ?? (globalThis as { webkitAudioContext?: typeof AudioContext }).webkitAudioContext
        if (!AudioContextClass) return

        const context = new AudioContextClass()
        const oscillator = context.createOscillator()
        const gain = context.createGain()
        const now = context.currentTime

        oscillator.type = 'sine'
        oscillator.frequency.value = BEEP_HZ

        // A short fade in and out avoids a click at both ends
        gain.gain.setValueAtTime(0, now)
        gain.gain.linearRampToValueAtTime(BEEP_GAIN, now + 0.02)
        gain.gain.linearRampToValueAtTime(0, now + BEEP_MS / 1000)

        oscillator.connect(gain).connect(context.destination)
        oscillator.start(now)
        oscillator.stop(now + BEEP_MS / 1000)
        oscillator.onended = () => void context.close()
    } catch {
        // No sound is better than a broken page
    }
}
