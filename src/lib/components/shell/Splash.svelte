<script lang="ts">
    import { getCurrentWindow } from '@tauri-apps/api/window'
    import { fade } from 'svelte/transition'
    import { reducedMotion } from '$lib/motion'
    import { logoOf, paletteOf } from '$lib/palettes'
    import { m } from '$lib/paraglide/messages'
    import { settings } from '$lib/state/settings.svelte'
    import { startup } from '$lib/state/startup.svelte'
    import { Button } from '$lib/ui'

    // A fast start never shows the splash; a failure shows it at once.
    const visible = $derived(!startup.done && (startup.slow || startup.error !== null))

    function stepLabel(step: typeof startup.step): string {
        switch (step) {
            case 'build':
                return m.startup_step_build()
            case 'settings':
                return m.startup_step_settings()
            case 'events':
                return m.startup_step_events()
            case 'snapshot':
                return m.startup_step_snapshot()
            case 'network':
                return m.startup_step_network()
            case 'frames':
                return m.startup_step_frames()
        }
    }
</script>

{#if visible}
    <div class="splash" data-tauri-drag-region out:fade={{ duration: reducedMotion() ? 0 : 200 }}>
        <div class="column" data-tauri-drag-region>
            <img class="logo" src={logoOf(paletteOf(settings.value.palette))} alt="" width="112" height="112" />

            <p class="wordmark" data-tauri-drag-region>{m.app_name()}</p>

            {#if startup.error !== null}
                <div class="failure">
                    <h1>{m.startup_failed()}</h1>
                    <p class="error">{startup.error}</p>

                    <Button variant="quiet" onclick={() => getCurrentWindow().close()}>{m.window_close()}</Button>
                </div>
            {:else}
                <div class="loading">
                    <div class="track">
                        <div class="fill" style:width="{startup.progress * 100}%"></div>
                    </div>

                    <p class="step">{m.startup_loading({ step: stepLabel(startup.step) })}</p>
                </div>
            {/if}
        </div>
    </div>
{/if}

<style>
    .splash {
        position: fixed;
        inset: 0;
        z-index: 100;
        display: grid;
        place-items: center;
        background: var(--night);
    }

    .column {
        display: grid;
        justify-items: center;
        gap: var(--s-4);
    }

    /* One orchestrated moment: the logo fades in and its star glints once */
    .logo {
        animation:
            fade-in 400ms var(--ease) both,
            glint 900ms var(--ease) 200ms both;
    }

    .wordmark {
        font-family: var(--font-display);
        font-size: var(--fs-2xl);
        font-weight: 700;
        letter-spacing: -0.01em;
    }

    .loading,
    .failure {
        display: grid;
        gap: var(--s-2);
        margin-top: var(--s-4);
    }

    .loading {
        width: 280px;
    }

    .track {
        height: 3px;
        border-radius: var(--r-pill);
        background: var(--void);
    }

    .fill {
        height: 100%;
        border-radius: inherit;
        background: var(--moon);
        transition: width 200ms var(--ease);
    }

    .step {
        color: var(--ink-dim);
        font-size: var(--fs-xs);
    }

    .failure {
        max-width: 28rem;
        justify-items: start;
    }

    .failure h1 {
        font-size: var(--fs-lg);
    }

    .error {
        color: var(--ink-dim);
        font-size: var(--fs-sm);
        user-select: text;
    }

    @keyframes fade-in {
        from {
            opacity: 0;
        }
    }

    @keyframes glint {
        50% {
            filter: drop-shadow(0 0 18px color-mix(in oklab, var(--star) 35%, transparent));
        }
    }
</style>
