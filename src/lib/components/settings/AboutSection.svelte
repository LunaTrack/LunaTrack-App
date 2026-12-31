<script lang="ts">
    import VersionCapsule from '$lib/components/shell/VersionCapsule.svelte'
    import { GUIDE_IDS, guideIn, type GuideId } from '$lib/guides'
    import { openLink } from '$lib/links'
    import { logoOf, paletteOf } from '$lib/palettes'
    import { m } from '$lib/paraglide/messages'
    import { guide } from '$lib/state/guide.svelte'
    import { releasePage } from '$lib/state/releases'
    import { releases } from '$lib/state/releases.svelte'
    import { settings } from '$lib/state/settings.svelte'
    import { Button, Dialog, Panel } from '$lib/ui'
    import license from '../../../../LICENSE?raw'
    import LicenseText from './LicenseText.svelte'
    import NoticesDialog from './NoticesDialog.svelte'
    import ReleaseRow from './ReleaseRow.svelte'
    import SettingGroup from './SettingGroup.svelte'
    import SettingRow from './SettingRow.svelte'

    const LICENSE_NAME = 'Apache License 2.0'

    const GUIDE_HINTS: Record<GuideId, () => string> = {
        safety: () => m.about_safety_hint(),
        models: () => m.about_models_hint(),
        vrcft: () => m.about_vrcft_hint()
    }

    let licenseOpen = $state(false)
    let noticesOpen = $state(false)

    const logo = $derived(logoOf(paletteOf(settings.value.palette)))

    // Empty until a check has something to say
    const updateText = $derived.by(() => {
        if (releases.newer.app !== null) return m.app_update_available({ version: releases.newer.app })
        if (releases.checking || releases.outcome === null) return ''

        return releases.outcome === 'latest' ? m.app_update_latest() : m.app_update_failed()
    })
</script>

<!-- A row with a button that shows something to read -->
{#snippet document(label: string, hint: string, show: () => void)}
    <SettingRow {label} {hint}>
        {#snippet children({ labelId })}
            <Button onclick={show} id="{labelId}-open" aria-labelledby="{labelId} {labelId}-open">{m.about_open()}</Button>
        {/snippet}
    </SettingRow>
{/snippet}

<Panel>
    <div class="app">
        <img src={logo} alt="" />

        <div class="name">
            <div class="title">
                <h2>{m.app_name()}</h2>
                <VersionCapsule />
            </div>

            <p>{m.about_tagline()}</p>
        </div>

        <p class="update" role="status">{updateText}</p>

        {#if releases.newer.app !== null}
            <Button variant="primary" onclick={() => openLink(releasePage('app'))}>{m.app_update_open()}</Button>
        {:else}
            <Button busy={releases.checking} onclick={() => releases.checkNow()}>{m.app_update_check()}</Button>
        {/if}
    </div>
</Panel>

<!-- The app's own version is above; these are here because the button there checks for them too -->
{#if releases.newer.firmware !== null || releases.newer.leap !== null}
    <SettingGroup title={m.settings_updates()}>
        {#if releases.newer.firmware !== null}
            <ReleaseRow product="firmware" />
        {/if}

        {#if releases.newer.leap !== null}
            <ReleaseRow product="leap" />
        {/if}
    </SettingGroup>
{/if}

<SettingGroup title={m.about_guides()}>
    {#each GUIDE_IDS as id (id)}
        {@render document(guideIn(id, settings.value.locale).title, GUIDE_HINTS[id](), () => guide.open(id))}
    {/each}
</SettingGroup>

<SettingGroup title={m.about_licenses()}>
    {@render document(m.app_name(), LICENSE_NAME, () => (licenseOpen = true))}
    {@render document(m.notices_title(), m.notices_hint(), () => (noticesOpen = true))}
</SettingGroup>

<Dialog bind:open={licenseOpen} title={LICENSE_NAME} wide>
    <LicenseText text={license} />

    {#snippet actions()}
        <Button onclick={() => (licenseOpen = false)}>{m.dialog_close()}</Button>
    {/snippet}
</Dialog>

<NoticesDialog bind:open={noticesOpen} />

<style>
    .app {
        display: flex;
        align-items: center;
        gap: var(--s-4);
    }

    img {
        width: 3.5rem;
        height: 3.5rem;
    }

    .name {
        flex: 1;
    }

    .update {
        max-width: 20rem;
        font-size: var(--fs-sm);
        text-align: right;
        text-wrap: balance;
    }

    .title {
        display: flex;
        align-items: center;
        gap: var(--s-2);
    }

    h2 {
        font-size: var(--fs-lg);
    }

    p {
        color: var(--ink-dim);
    }
</style>
