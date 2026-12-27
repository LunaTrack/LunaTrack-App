<script lang="ts">
    import { fade } from 'svelte/transition'
    import Emphasis from '$lib/components/tutorial/Emphasis.svelte'
    import { safetyNotice } from '$lib/guides'
    import { reducedMotion } from '$lib/motion'
    import { logoOf, paletteOf } from '$lib/palettes'
    import { m } from '$lib/paraglide/messages'
    import { firstRun } from '$lib/state/firstRun.svelte'
    import { settings } from '$lib/state/settings.svelte'
    import { Button, Segmented } from '$lib/ui'
    import GuideDialog from './GuideDialog.svelte'
    import SafetyPicture from './SafetyPicture.svelte'

    /**
     * The texts in the current language. The layout keeps this screen outside of what a language change rebuilds, so that
     * choosing one here neither plays the entrance again nor takes the focus away.
     */
    const words = $derived.by(() => {
        // Messages are not reactive themselves
        const { locale } = settings.value

        return {
            language: m.settings_language(),
            welcome: m.first_welcome(),
            welcomeText: m.first_welcome_text(),
            begin: m.tutorial_begin(),
            title: firstRun.fresh ? m.first_safety() : m.first_safety_new(),
            points: [
                { about: 'led', title: m.first_led(), text: m.first_led_text() },
                { about: 'stop', title: m.first_stop(), text: m.first_stop_text() },
                { about: 'limit', title: m.first_limit(), text: m.first_limit_text() }
            ] as const,
            note: m.first_safety_new_text(),
            back: m.tutorial_back(),
            confirm: m.first_confirm(),
            medical: m.first_not_medical(),
            full: m.first_full(),
            notice: safetyNotice(locale)
        }
    })

    let reading = $state(false)

    let heading = $state<HTMLElement>()

    // Each screen starts at its title, for a screen reader. Not at the button, or Enter would confirm a notice nobody read.
    $effect(() => heading?.focus())
</script>

<div
    class="first"
    role="dialog"
    aria-modal="true"
    aria-label={firstRun.screen === 'welcome' ? words.welcome : words.title}
    out:fade={{ duration: reducedMotion() ? 0 : 220 }}
>
    {#if firstRun.screen === 'welcome'}
        <div class="screen">
            <img class="logo part" src={logoOf(paletteOf(settings.value.palette))} alt="" />

            <div class="words part">
                <h1 bind:this={heading} tabindex="-1">{words.welcome}</h1>
                <p class="lead">{words.welcomeText}</p>
            </div>

            <div class="choose part">
                <Segmented
                    size="lg"
                    aria-label={words.language}
                    options={[
                        { value: 'ko', label: m.settings_language_ko() },
                        { value: 'en', label: m.settings_language_en() }
                    ]}
                    bind:value={() => settings.value.locale, locale => void settings.update({ locale })}
                />

                <Button size="lg" variant="primary" onclick={() => firstRun.next()}>{words.begin}</Button>
            </div>
        </div>
    {:else}
        <div class="screen">
            <div class="words part">
                <h1 class="small" bind:this={heading} tabindex="-1">{words.title}</h1>

                {#if !firstRun.fresh}
                    <p class="note">{words.note}</p>
                {/if}
            </div>

            <ul>
                {#each words.points as point (point.about)}
                    <li class="part">
                        <div class="picture"><SafetyPicture about={point.about} /></div>

                        <div class="point">
                            <h2><Emphasis text={point.title} /></h2>
                            <p>{point.text}</p>
                        </div>
                    </li>
                {/each}
            </ul>

            <div class="end part">
                <div class="actions">
                    {#if firstRun.fresh}
                        <Button size="lg" onclick={() => firstRun.back()}>{words.back}</Button>
                    {/if}

                    <Button size="lg" variant="primary" onclick={() => firstRun.confirm()}>{words.confirm}</Button>
                </div>

                <p class="foot">
                    {words.medical}
                    <Button variant="quiet" onclick={() => (reading = true)}>{words.full}</Button>
                </p>
            </div>
        </div>
    {/if}
</div>

<GuideDialog bind:open={reading} guide={words.notice} />

<style>
    /* Covers the app below the title strip, over the toasts (30) and the setup guide (32), and under dialogs (40) */
    .first {
        position: fixed;
        inset: var(--header-h) 0 0;
        z-index: 33;
        overflow-y: auto;
        background: var(--night);
    }

    /* Centred while it fits, and scrolled from its top when it does not */
    .screen {
        display: grid;
        align-content: center;
        justify-items: center;
        gap: min(var(--s-8), 3.5vh);
        min-height: 100%;
        padding: var(--s-4) var(--s-8);
        text-align: center;
        /* Lines of about the same length, so the eye runs down the middle */
        text-wrap: balance;
        word-break: keep-all;
    }

    /* The parts come in one shortly after the other */
    .part {
        animation: settle 420ms var(--ease) backwards;
    }

    .part + .part,
    li:nth-child(2) {
        animation-delay: 50ms;
    }

    .choose.part,
    li:nth-child(3) {
        animation-delay: 100ms;
    }

    .end.part {
        animation-delay: 150ms;
    }

    .logo {
        height: min(10.5rem, 22vh);
    }

    .words {
        display: grid;
        gap: var(--s-2);
    }

    /* Takes the focus on each screen, but is nothing to act on */
    h1 {
        font-size: min(3.9rem, 8vh);
        font-weight: 700;
        line-height: 1.25;
        outline: none;

        &.small {
            font-size: min(3rem, 6.5vh);
        }
    }

    .lead {
        color: var(--ink-dim);
        font-size: 1.7rem;
    }

    .note {
        color: var(--ink-dim);
        font-size: var(--fs-lg);
    }

    .choose {
        display: grid;
        justify-items: center;
        gap: var(--s-6);
    }

    ul {
        display: grid;
        grid-template-columns: repeat(3, minmax(0, 1fr));
        gap: var(--s-6);
        width: min(92rem, 100%);
        margin: 0;
        padding: 0;
        list-style: none;
        text-align: left;
    }

    li {
        display: grid;
        grid-template-rows: auto 1fr;
        overflow: hidden;
        border-radius: var(--r-panel);
        background: var(--dusk);
    }

    .picture {
        /* Gives way first, so that the smallest window still shows everything */
        height: min(17.5rem, 45vh - 8.5rem);
        padding-block: var(--s-3);
        background: var(--twilight);
    }

    .point {
        display: grid;
        align-content: start;
        gap: var(--s-2);
        padding: var(--s-5) var(--s-6) var(--s-6);

        & h2 {
            font-family: var(--font-body);
            font-size: 1.65rem;
            font-weight: 600;
            line-height: 1.35;

            /* Gold is what to remember */
            & :global(strong) {
                color: var(--star-deep);
                font-weight: 700;
                white-space: nowrap;
            }
        }

        & p {
            color: var(--ink-dim);
            font-size: var(--fs-lg);
        }
    }

    .end {
        display: grid;
        justify-items: center;
        gap: var(--s-2);
    }

    .actions {
        display: flex;
        gap: var(--s-3);
    }

    .foot {
        display: flex;
        align-items: center;
        color: var(--ink-dim);
    }

    @keyframes settle {
        from {
            opacity: 0;
            transform: translateY(18px);
        }
    }
</style>
