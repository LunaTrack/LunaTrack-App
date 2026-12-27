import { goto } from '$app/navigation'
import { page } from '$app/state'
import type { JobKind, JobResultView, TutorialMark } from '../api/types'
import { pickBubble } from '../tutorial/bubbles'
import { SETUP_STEP } from '../tutorial/setup'
import {
    hasExtra,
    isAtStep,
    stepAfter,
    stepIndexOf,
    stepStates,
    TUTORIAL_STEPS,
    type TutorialContext,
    type TutorialStep
} from '../tutorial/steps'
import { tourTargets } from '../tutorial/targets'
import { client } from './client.svelte'
import { settings } from './settings.svelte'
import { tracking } from './tracking.svelte'
import { vr } from './vr.svelte'

/** The screen that covers the app before a step starts, or while the user looks at a step. */
export interface Opening {
    /**
     * - `start`: the step is about to start.
     * - `vr`: it waits for SteamVR.
     * - `done`: there is nothing left to do in it.
     * - `resume`: the user looks at the step they are at.
     * - `look`: the user looks at another step.
     * - `finish`: the end of the tutorial.
     * - `stop`: the question whether to stop.
     */
    kind: 'start' | 'vr' | 'done' | 'resume' | 'look' | 'finish' | 'stop'
    /** The step it is about. */
    index: number
}

/**
 * The tutorial: first the guide that sets up the tracker, then its steps, each with a screen that opens it and then the
 * highlight on what to do next. The step it is at and how the others ended live in the settings, so it goes on after a
 * restart. The rest lives here and not in the components, which a language change rebuilds.
 */
export class TutorialStore {
    /** The question whether to stop is open. */
    asking = $state(false)

    /** The step whose screen the user opened from the row of icons, if any. */
    peeking = $state<number | null>(null)

    /** The page of the setup guide. */
    setupPage = $state(0)

    /** The setup guide was opened once more, from the Devices page, so closing it ends nothing. */
    setupAgain = $state(false)

    /** Height in px the row of icons takes at the bottom of the window; 0 while it is not there. */
    room = $state(0)

    /** Whether the page is darkened around what to do next. The user can turn it off to use something else first. */
    highlighting = $state(true)

    /** The page of the step that was started is opening behind its screen. */
    starting = $state(false)

    // The user started the current step, so its screen is gone
    #working = $state(false)

    // The calibration jobs that ended well since the start; not kept over a restart
    #calibrated = $state.raw<ReadonlySet<JobKind>>(new Set())

    // The cameras whose crop was saved since the step was opened, so the instructions go on to the next one
    #cropped = $state.raw<ReadonlySet<number>>(new Set())

    // Whether the camera in the crop window has its LED on
    #ledOn = $state(false)

    // How far the user has read in a row of instructions, and whether they use the whole dialog instead
    #read = $state(0)
    #free = $state(false)

    running = $derived(settings.value.tutorial === 'running')

    /** The setup guide covers the app. */
    settingUp = $derived(this.setupAgain || (this.running && settings.value.tutorialStep === SETUP_STEP))

    index = $derived(stepIndexOf(settings.value.tutorialStep))

    step = $derived<TutorialStep>(TUTORIAL_STEPS[this.index])

    #context = $derived<TutorialContext>({
        session: client.session,
        stats: client.stats,
        tracking: tracking.state,
        cropped: this.#cropped,
        ledOn: this.#ledOn,
        calibrated: this.#calibrated
    })

    /** How the row of icons shows each step. */
    states = $derived(stepStates(this.index, settings.value.tutorialMarks, this.#context))

    /** Whether the app sees that the current step is finished. */
    stepDone = $derived(this.step.done?.(this.#context) === true)

    /** Whether nothing is left to do in the current step, also nothing that is only worth doing. */
    #complete = $derived(this.stepDone && !hasExtra(this.step, this.#context))

    /** The step waits for SteamVR: until it is connected there is nothing to do but start it, or skip the step. */
    needsVr = $derived(this.step.vr?.needed(this.#context) === true && !vr.connected)

    /** The screen over the app, if there is one. */
    opening = $derived.by<Opening | null>(() => {
        const { index } = this

        if (this.asking) return { kind: 'stop', index }
        if (!this.running || this.settingUp) return null

        if (this.peeking !== null && this.peeking !== index) return { kind: 'look', index: this.peeking }
        if (this.last) return { kind: 'finish', index }
        if (this.#complete) return this.#working ? null : { kind: 'done', index }
        if (this.needsVr) return { kind: 'vr', index }
        if (!this.#working) return { kind: 'start', index }

        return this.peeking === null ? null : { kind: 'resume', index }
    })

    /** The current step was worked on and is complete, so it is time for the next one. */
    over = $derived(this.running && !this.settingUp && this.#working && this.#complete && this.opening === null)

    /** What to do next, if the step has an instruction for what is on screen, also while the highlight is off. */
    instruction = $derived.by(() => {
        if (!this.running || this.settingUp || !this.#working || this.needsVr || !this.atPage) return null

        const bubbles = this.step.bubbles ?? []

        return pickBubble(
            this.stepDone ? bubbles.filter(bubble => bubble.extra) : bubbles,
            this.#context,
            tourTargets,
            this.#read,
            this.#free
        )
    })

    /** Whether the page the step happens on is open. */
    get atPage(): boolean {
        return isAtStep(this.step, page.url.pathname)
    }

    /**
     * How far each part of the current step is, from 0 to 1; empty for a step without parts. A row of instructions counts
     * towards the part it belongs to.
     */
    parts = $derived.by(() => {
        const { parts } = this.step
        if (!parts) return []

        const done = parts.done(this.#context)
        const place = this.instruction?.place
        const begun = place ? place.index / place.count : 0

        return Array.from({ length: parts.count }, (_, index) => (index < done ? 1 : index === done ? begun : 0))
    })

    get last(): boolean {
        return this.index === TUTORIAL_STEPS.length - 1
    }

    /** Whether the app sees that a step is finished, which is more than how the user left it. */
    seenDone(index: number): boolean {
        return TUTORIAL_STEPS[index].done?.(this.#context) === true
    }

    /** Start with the setup guide, forgetting an earlier run. */
    start(): void {
        this.setupPage = 0
        this.setupAgain = false
        this.#restart()

        // Already behind the guide, so that the page does not change in view when the guide closes
        void this.#openPage()
    }

    /**
     * Open the setup guide once more, without changing the step the tutorial is at.
     *
     * @param page The page to start at.
     */
    openSetup(page = 0): void {
        this.setupPage = page
        this.setupAgain = true
    }

    /**
     * The tracker is set up: go back to where the guide was opened, or on to the first step. Someone who opened the guide
     * from the Devices page goes on with the tutorial too, unless they have been through it.
     */
    finishSetup(): void {
        const again = this.setupAgain

        this.setupAgain = false

        if (again && (this.running || settings.value.tutorial === 'done')) return

        if (again) this.#restart()

        this.select(0)
    }

    /** Close the setup guide before its end. As a part of the tutorial, that asks whether to stop. */
    closeSetup(): void {
        if (this.setupAgain) this.setupAgain = false
        else this.asking = true
    }

    /**
     * Go to any step; its screen opens, and the page stays as it is until the user starts it.
     *
     * @param index The step's place in the list.
     */
    select(index: number): void {
        this.#working = false
        this.#cropped = new Set()
        this.read(0)
        this.peeking = null
        this.highlighting = true

        void settings.update({ tutorialStep: TUTORIAL_STEPS[index].id })
    }

    /** Leave the step's screen for its page, to start the step or go on with it. */
    async begin(): Promise<void> {
        const { index } = this

        // The new page comes up behind the screen, so the old one does not show in between
        this.starting = true
        await this.#openPage()
        this.starting = false

        // The user went on to another step in the meantime
        if (this.index !== index) return

        this.peeking = null
        this.#working = true
    }

    /**
     * Go to another step from its screen, and start it if nothing stands in the way.
     *
     * @param index The step's place in the list.
     */
    async move(index: number): Promise<void> {
        this.select(index)

        if (this.opening?.kind === 'start') await this.begin()
    }

    /** The current step is finished: go on to the next one, or end after the last. */
    next(): void {
        if (this.last) this.#end('done')
        else if (this.stepDone) this.#leave('done')
    }

    /** Go on without the current step. One that was done before and is only looked at again stays done. */
    skip(): void {
        this.#leave(settings.value.tutorialMarks[this.step.id] === 'done' ? 'done' : 'skipped')
    }

    /** Go on without the current step because it was done before, which the app cannot see by itself. */
    already(): void {
        this.#leave('done')
    }

    /**
     * Look at a step from the row of icons, or stop looking at it.
     *
     * @param index The step's place in the list.
     */
    peek(index: number): void {
        this.asking = false
        this.peeking = this.peeking === index ? null : index
    }

    /** Go back from a screen the user opened, as with Escape. The one that opens a step waits for an answer. */
    dismiss(): void {
        if (this.asking) this.asking = false
        else this.peeking = null
    }

    /** Close the tutorial. Before the last step the user is asked first. */
    close(): void {
        if (this.last) this.#end('done')
        else this.asking = true
    }

    /** Stop before the end, once the user confirmed it. */
    stop(): void {
        this.#end('skipped')
    }

    /**
     * Take note of a calibration job that ended.
     *
     * @param result The result, or null while there is none.
     */
    noteJob(result: JobResultView | null): void {
        if (!result?.ok || this.#calibrated.has(result.kind)) return

        this.#calibrated = new Set([...this.#calibrated, result.kind])
    }

    /**
     * Take note of a camera whose crop was saved.
     *
     * @param camera Camera 0 to 2.
     */
    noteCrop(camera: number): void {
        this.#cropped = new Set([...this.#cropped, camera])
    }

    /**
     * Take note of the IR LED of the camera in the crop window.
     *
     * @param on Whether it is on.
     */
    noteLed(on: boolean): void {
        this.#ledOn = on
    }

    /**
     * Turn to another instruction of the row.
     *
     * @param index Its place in the row.
     */
    read(index: number): void {
        this.#read = Math.max(0, index)
        this.#free = false
    }

    /**
     * Use the whole dialog instead of reading the row on, or go back to where the user was in it.
     *
     * @param free Whether to use the whole dialog.
     */
    workFreely(free: boolean): void {
        this.#free = free
    }

    /** Open the page the current step happens on, unless it is open already. */
    async #openPage(): Promise<void> {
        const { href } = this.step

        if (href === null || this.atPage) return

        // Rejects when a newer navigation takes over, which is then the one the user wants
        await goto(href).catch(() => {})
    }

    /** Run from the start, forgetting an earlier run. */
    #restart(): void {
        this.asking = false
        this.peeking = null
        this.#working = false
        this.#calibrated = new Set()

        void settings.update({ tutorial: 'running', tutorialMarks: {}, tutorialStep: SETUP_STEP })
    }

    #leave(mark: TutorialMark): void {
        const tutorialMarks = { ...settings.value.tutorialMarks, [this.step.id]: mark }
        const next = stepAfter(this.index, tutorialMarks)

        void settings.update({ tutorialMarks })
        this.select(next)
    }

    #end(state: 'done' | 'skipped'): void {
        this.asking = false
        this.peeking = null

        void settings.update({ tutorial: state })
    }
}

export const tutorial = new TutorialStore()
