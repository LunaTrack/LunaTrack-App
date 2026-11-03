<script lang="ts">
    import AppearanceSection from '$lib/components/settings/AppearanceSection.svelte'
    import CalibrationSection from '$lib/components/settings/CalibrationSection.svelte'
    import ConnectionSection from '$lib/components/settings/ConnectionSection.svelte'
    import DeveloperSection from '$lib/components/settings/DeveloperSection.svelte'
    import DeviceSection from '$lib/components/settings/DeviceSection.svelte'
    import SettingsNav from '$lib/components/settings/SettingsNav.svelte'
    import UpdateSection from '$lib/components/settings/UpdateSection.svelte'
    import Page from '$lib/components/shell/Page.svelte'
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
                {:else if data.section === 'device'}
                    <DeviceSection />
                {:else if data.section === 'update'}
                    <UpdateSection />
                {:else if data.section === 'calibration'}
                    <CalibrationSection />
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
        grid-template-columns: 14rem minmax(0, 1fr);
        gap: var(--s-6);
        align-items: start;
    }

    /* Panel and rows follow the window width, with each control at the row's right end */
    .column {
        display: grid;
        gap: var(--s-6);
    }
</style>
