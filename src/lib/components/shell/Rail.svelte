<script lang="ts">
    import { page } from '$app/state'
    import { m } from '$lib/paraglide/messages'
    import { glide } from '$lib/ui/glide'
    import { isActive, NAV_ITEMS } from './nav'
    import SessionCard from './SessionCard.svelte'

    interface Props {
        /** Icons only, in the narrow form the rail takes when dragged shut. */
        collapsed: boolean
    }

    let { collapsed }: Props = $props()
</script>

<div class="rail" class:collapsed>
    <nav aria-label={m.rail_nav_label()} {@attach glide("[aria-current='page']")}>
        {#each NAV_ITEMS as item (item.href)}
            {@const active = isActive(page.url.pathname, item.href)}
            {@const label = item.label()}

            <!-- Without the text, the label is all a screen reader or a hover has -->
            <a
                href={item.href}
                aria-current={active ? 'page' : undefined}
                aria-label={collapsed ? label : undefined}
                title={collapsed ? label : undefined}
            >
                <item.icon size="1.3em" aria-hidden="true" />

                {#if !collapsed}
                    <span class="label">{label}</span>
                {/if}
            </a>
        {/each}
    </nav>

    <div class="session">
        <SessionCard {collapsed} />
    </div>
</div>

<style>
    .rail {
        display: flex;
        flex-direction: column;
        gap: var(--s-2);
        height: 100%;
        padding: var(--s-2) 10px var(--s-3);
        background: var(--void);

        &.collapsed {
            align-items: center;
        }
    }

    nav {
        display: flex;
        flex-direction: column;
        gap: var(--s-1);
        min-height: 0;
    }

    .collapsed nav {
        align-items: center;
    }

    a {
        display: flex;
        align-items: center;
        gap: 10px;
        height: 44px;
        padding: 0 var(--s-3);
        border-radius: var(--r-control);
        color: var(--ink-dim);
        text-decoration: none;
        transition:
            background-color var(--t-quick) var(--ease),
            color var(--t-mid) var(--ease);

        &:hover {
            background: var(--twilight);
            color: var(--ink);
        }

        /* The mark behind it slides (`glide`) */
        &[aria-current='page'] {
            background: transparent;
            color: var(--moon);
        }
    }

    .collapsed a {
        justify-content: center;
        width: 44px;
        padding: 0;
    }

    .label {
        min-width: 0;
        overflow: hidden;
        text-overflow: ellipsis;
        white-space: nowrap;
        animation: lt-fade var(--t-mid) var(--ease);
    }

    /* Pinned to the bottom */
    .session {
        margin-top: auto;
    }
</style>
