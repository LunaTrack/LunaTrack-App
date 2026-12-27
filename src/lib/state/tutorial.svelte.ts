import { goto } from '$app/navigation'
import { page } from '$app/state'
import type { JobKind, JobResultView, TutorialMark } from '../api/types'
import { m } from '$lib/paraglide/messages'
import type { Corner } from '../tutorial/placement'
import { SETUP_PAGES, SETUP_STEP } from '../tutorial/setup'
import { isAtStep, stepIndexOf, stepStates, TUTORIAL_STEPS, type TutorialContext, type TutorialStep } from '../tutorial/steps'
import { client } from './client.svelte'
import { settings } from './settings.svelte'
import { toasts } from './toast.svelte'
import { tracking } from './tracking.svelte'

/**
 * The tutorial: first the guide that sets up the tracker, then the window with its steps. It holds which step it is at and how the others ended. The progress lives in the settings, so it goes on after a
 * restart. The rest lives here and not in the window, which a language change rebuilds.
 */
export class TutorialStore {
    /** The window shows as a small button. */
    minimized = $state(false)

    /** The question whether to stop is open. */
    asking = $state(false)

    /** The page of the setup guide. */
    setupPage = $state(0)

    /** The setup guide was opened once more, from the Devices page or with Back, so closing it ends nothing. */
    setupAgain = $state(false)

    /** The corner of the page the window is in. */
    corner = $state<Corner>('bottom-right')

    /** The window's height in px, for what must stay clear of it. */
    height = $state(0)

    // The calibration jobs that ended well since the start; not kept over a restart, and Next does not need it
    #calibrated = $state.raw<ReadonlySet<JobKind>>(new Set())

    running = $derived(settings.value.tutorial === 'running')

    /** The setup guide covers the app. */
    settingUp = $derived(this.setupAgain || (this.running && settings.value.tutorialStep === SETUP_STEP))

    index = $derived(stepIndexOf(settings.value.tutorialStep))

    step = $derived<TutorialStep>(TUTORIAL_STEPS[this.index])

    #context = $derived<TutorialContext>({
        session: client.session,
        stats: client.stats,
        tracking: tracking.state,
        calibrated: this.#calibrated
    })

    /** How the list shows each step. */
    states = $derived(stepStates(this.index, settings.value.tutorialMarks, this.#context))

    /** Whether the app sees that the current step is finished. */
    stepDone = $derived(this.step.done?.(this.#context) === true)

    /** Whether Next is what to press now: the step is finished, or the app cannot tell and leaves it to the user. */
    ready = $derived(this.stepDone || this.step.done === undefined)

    /** Whether Next may be pressed. */
    canNext = $derived(this.ready || this.step.optional === true)

    get last(): boolean {
        return this.index === TUTORIAL_STEPS.length - 1
    }

    /** Start with the setup guide, forgetting an earlier run. */
    start(): void {
        this.minimized = false
        this.asking = false
        this.setupPage = 0
        this.setupAgain = false
        this.#calibrated = new Set()

        void settings.update({ tutorial: 'running', tutorialMarks: {}, tutorialStep: SETUP_STEP })

        // Already behind the guide, so that the page does not change in view when the guide closes
        this.openPage()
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

    /** The tracker is set up: go back to where the guide was opened, or on to the first step. */
    finishSetup(): void {
        if (this.setupAgain) this.setupAgain = false
        else this.select(0)
    }

    /** Close the setup guide before its end. As a part of the tutorial, that asks whether to stop. */
    closeSetup(): void {
        if (this.setupAgain) this.setupAgain = false
        else this.asking = true
    }

    /** The current step is finished: go on to the next one, or end after the last. */
    next(): void {
        if (!this.canNext) return

        this.#leave('done')
    }

    /** Go on without the current step, and say how to come back to it. */
    skip(): void {
        toasts.info(m.tutorial_step_skipped())

        this.#leave('skipped')
    }

    /** Go back to the step before; before the first one is the setup guide's last page. */
    back(): void {
        if (this.index > 0) this.select(this.index - 1)
        else this.openSetup(SETUP_PAGES.length - 1)
    }

    /**
     * Go to any step and open its page.
     *
     * @param index The step's place in the list.
     */
    select(index: number): void {
        const step = TUTORIAL_STEPS[index]

        void settings.update({ tutorialStep: step.id })
        this.openPage()
    }

    /** Open the page the current step happens on, unless it is open already. */
    openPage(): void {
        const { href } = this.step

        if (href === null || isAtStep(this.step, page.url.pathname)) return

        // Rejects when a newer navigation takes over, which is then the one the user wants
        goto(href).catch(() => {})
    }

    /** Close the window. Before the last step the user is asked first. */
    close(): void {
        if (this.last) this.#end('done')
        else this.asking = true
    }

    /** Stop before the end, once the user confirmed it. */
    stop(): void {
        this.asking = false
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

    #leave(mark: TutorialMark): void {
        if (this.last) return this.#end('done')

        void settings.update({ tutorialMarks: { ...settings.value.tutorialMarks, [this.step.id]: mark } })
        this.select(this.index + 1)
    }

    #end(state: 'done' | 'skipped'): void {
        void settings.update({ tutorial: state })
    }
}

export const tutorial = new TutorialStore()
