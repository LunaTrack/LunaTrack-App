<script lang="ts">
    import CircleArrowUp from '@lucide/svelte/icons/circle-arrow-up'
    import { openLink } from '$lib/links'
    import { m } from '$lib/paraglide/messages'
    import { app } from '$lib/state/app.svelte'
    import { releasePage } from '$lib/state/releases'
    import { releases } from '$lib/state/releases.svelte'

    // The version the update check compares with. Without one there is nothing to show; the capsule simply stays absent.
    const version = $derived(app.buildInfo?.version ?? null)
</script>

{#if version !== null}
    {#if releases.newer.app !== null}
        <button
            type="button"
            class="capsule out-of-date"
            aria-label={m.app_version_update({ version })}
            title={m.app_version_update({ version })}
            onclick={() => openLink(releasePage('app'))}
        >
            <span class="num">v{version}</span>
            <CircleArrowUp size="1em" aria-hidden="true" />
        </button>
    {:else}
        <span class="capsule" role="img" aria-label={m.app_version({ version })} data-tauri-drag-region>
            <span class="num" data-tauri-drag-region>v{version}</span>
        </span>
    {/if}
{/if}

<style>
    .capsule {
        --tone: var(--ok);

        display: inline-flex;
        align-items: center;
        gap: var(--s-1);
        padding: 1px var(--s-2);
        border: 0;
        border-radius: var(--r-pill);
        background: color-mix(in oklab, var(--tone) 14%, transparent);
        color: var(--tone);
        font-size: var(--fs-xs);
        line-height: 1.4;
        white-space: nowrap;
    }

    .out-of-date {
        --tone: var(--star-deep);

        transition: background-color var(--t-quick) var(--ease);

        &:hover {
            background: color-mix(in oklab, var(--tone) 26%, transparent);
        }
    }
</style>
