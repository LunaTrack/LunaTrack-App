<script lang="ts">
    import CircleArrowUp from '@lucide/svelte/icons/circle-arrow-up'
    import { getVersion } from '@tauri-apps/api/app'
    import { onMount } from 'svelte'
    import { m } from '$lib/paraglide/messages'

    interface Props {
        /** A newer app version exists; the capsule turns gold and gains an update icon. */
        outOfDate?: boolean
    }

    // Not a button yet: the update check comes later, and with it a click that opens the release page.
    let { outOfDate = false }: Props = $props()

    let version = $state<string | null>(null)

    // The version never changes while the app runs, so it is read once
    onMount(() => {
        let disposed = false

        getVersion()
            .then(value => {
                if (!disposed) version = value
            })
            // Without a version there is nothing to show; the capsule simply stays absent
            .catch(() => {})

        return () => {
            disposed = true
        }
    })
</script>

{#if version !== null}
    <span
        class="capsule"
        class:out-of-date={outOfDate}
        role="img"
        aria-label={outOfDate ? m.app_version_update({ version }) : m.app_version({ version })}
        data-tauri-drag-region
    >
        <span class="text num" data-tauri-drag-region>v{version}</span>

        {#if outOfDate}
            <CircleArrowUp size="1em" aria-hidden="true" />
        {/if}
    </span>
{/if}

<style>
    .capsule {
        --tone: var(--ok);

        display: inline-flex;
        align-items: center;
        gap: var(--s-1);
        padding: 1px var(--s-2);
        border-radius: var(--r-pill);
        background: color-mix(in oklab, var(--tone) 14%, transparent);
        color: var(--tone);
        font-size: var(--fs-xs);
        line-height: 1.4;
        white-space: nowrap;

        &.out-of-date {
            --tone: var(--star-deep);
        }
    }
</style>
