<script lang="ts">
    import { RELEASE_TEXTS } from '$lib/components/shell/releaseText'
    import { openLink } from '$lib/links'
    import { m } from '$lib/paraglide/messages'
    import { releasePage, type Product } from '$lib/state/releases'
    import { releases } from '$lib/state/releases.svelte'
    import { tracking } from '$lib/state/tracking.svelte'
    import { Button } from '$lib/ui'
    import SettingRow from './SettingRow.svelte'

    interface Props {
        /** A product with a newer release. */
        product: Product
    }

    let { product }: Props = $props()

    const versions = $derived({ current: releases.running[product] ?? '-', latest: releases.newer[product] ?? '-' })
</script>

<SettingRow label={RELEASE_TEXTS[product].title()} hint={RELEASE_TEXTS[product].text(versions)}>
    {#snippet children()}
        <!-- The app installs this one itself; the others come from their release page -->
        {#if product === 'leap'}
            <Button busy={tracking.downloading} disabled={!tracking.state?.usable} onclick={() => tracking.downloadLeap()}>
                {m.track_leap_download()}
            </Button>
        {:else}
            <Button onclick={() => openLink(releasePage(product))}>{m.app_update_open()}</Button>
        {/if}
    {/snippet}
</SettingRow>
