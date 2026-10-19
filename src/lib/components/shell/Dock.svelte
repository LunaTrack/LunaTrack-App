<script lang="ts">
    import { page } from '$app/state'
    import { m } from '$lib/paraglide/messages'
    import { isActive, NAV_ITEMS } from './nav'
</script>

<nav aria-label={m.dock_label()}>
    {#each NAV_ITEMS as item (item.href)}
        {@const active = isActive(page.url.pathname, item.href)}

        <a href={item.href} aria-current={active ? 'page' : undefined}>
            <item.icon size="1.15em" aria-hidden="true" />
            {item.label()}
        </a>
    {/each}
</nav>

<style>
    nav {
        position: fixed;
        z-index: 10;
        bottom: var(--s-4);
        left: 50%;
        translate: -50% 0;
        display: flex;
        gap: var(--s-1);
        padding: var(--s-1);
        border-radius: var(--r-pill);
        background: color-mix(in oklab, var(--dusk) 92%, transparent);
        backdrop-filter: blur(12px);
        box-shadow: var(--lift);
    }

    a {
        display: flex;
        align-items: center;
        gap: var(--s-2);
        padding: var(--s-2) var(--s-4);
        border-radius: var(--r-pill);
        color: var(--ink-dim);
        font-size: var(--fs-sm);
        text-decoration: none;
        transition:
            background-color 120ms var(--ease),
            color 120ms var(--ease);

        &:hover {
            color: var(--ink);
        }

        &[aria-current='page'] {
            background: var(--moon-soft);
            color: var(--moon);
        }
    }
</style>
