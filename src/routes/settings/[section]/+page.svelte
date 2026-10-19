<script lang="ts">
    import AppearanceSection from '$lib/components/settings/AppearanceSection.svelte'
    import ConnectionSection from '$lib/components/settings/ConnectionSection.svelte'
    import DeveloperSection from '$lib/components/settings/DeveloperSection.svelte'
    import SettingsNav from '$lib/components/settings/SettingsNav.svelte'
    import Page from '$lib/components/shell/Page.svelte'
    import { m } from '$lib/paraglide/messages'
    import { Panel } from '$lib/ui'
    import type { PageProps } from './$types'

    let { data }: PageProps = $props()
</script>

<Page>
    <div class="layout">
        <SettingsNav current={data.section} />

        <Panel>
            <div class="column">
                {#if data.section === 'appearance'}
                    <AppearanceSection />
                {:else if data.section === 'connection'}
                    <ConnectionSection />
                {:else if data.section === 'filtering'}
                    <p class="note">{m.settings_filtering_note()}</p>
                {:else}
                    <DeveloperSection />
                {/if}
            </div>
        </Panel>
    </div>
</Page>

<style>
    .layout {
        display: grid;
        /* The panel ends where its rows end instead of stretching to the window */
        grid-template-columns: 14rem minmax(0, 50rem);
        gap: var(--s-6);
        align-items: start;
    }

    /* Rows stay readable at any window width instead of stretching to it */
    .column {
        display: grid;
        gap: var(--s-8);
        max-width: 46rem;
    }

    .note {
        color: var(--ink-dim);
    }
</style>
