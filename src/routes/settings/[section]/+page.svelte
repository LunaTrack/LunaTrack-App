<script lang="ts">
    import AboutSection from '$lib/components/settings/AboutSection.svelte'
    import AppearanceSection from '$lib/components/settings/AppearanceSection.svelte'
    import CalibrationSection from '$lib/components/settings/CalibrationSection.svelte'
    import DeveloperSection from '$lib/components/settings/DeveloperSection.svelte'
    import GeneralSection from '$lib/components/settings/GeneralSection.svelte'
    import { SECTIONS } from '$lib/components/settings/sections'
    import SettingsNav from '$lib/components/settings/SettingsNav.svelte'
    import TrackingSection from '$lib/components/settings/TrackingSection.svelte'
    import { m } from '$lib/paraglide/messages'
    import { SplitPane } from '$lib/ui'
    import type { PageProps } from './$types'

    let { data }: PageProps = $props()

    const section = $derived(SECTIONS.find(candidate => candidate.slug === data.section))
</script>

<div class="workbench">
    <SplitPane id="settings.list" defaultSize={260} min={180} max={360} label={m.settings_list_resize()}>
        {#snippet pane()}
            <div class="list">
                <SettingsNav current={data.section} />
            </div>
        {/snippet}

        <div class="detail">
            <h1>{section?.title()}</h1>

            <!-- One surface per group; each section brings its own groups -->
            <div class="groups">
                {#if data.section === 'general'}
                    <GeneralSection />
                {:else if data.section === 'appearance'}
                    <AppearanceSection />
                {:else if data.section === 'calibration'}
                    <CalibrationSection />
                {:else if data.section === 'tracking'}
                    <TrackingSection />
                {:else if data.section === 'developer'}
                    <DeveloperSection />
                {:else}
                    <AboutSection />
                {/if}
            </div>
        </div>
    </SplitPane>
</div>

<style>
    .workbench {
        height: 100%;
    }

    .list {
        height: 100%;
        padding: var(--s-3);
        overflow-y: auto;
        background: var(--dusk);
    }

    /* The detail scrolls by itself, so the list stays put */
    .detail {
        display: grid;
        align-content: start;
        gap: var(--s-4);
        height: 100%;
        padding: var(--s-5) var(--s-6) var(--s-6);
        overflow-y: auto;
    }

    h1 {
        font-size: var(--fs-xl);
    }

    /* Panels and rows follow the pane's width up to 770 px, each control at its row's right end */
    .groups {
        display: grid;
        gap: var(--s-4);
        width: 100%;
        max-width: 55rem;
    }
</style>
