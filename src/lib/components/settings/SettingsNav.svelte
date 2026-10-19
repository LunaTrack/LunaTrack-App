<script lang="ts">
    import { m } from '$lib/paraglide/messages'
    import { SECTIONS } from './sections'

    let { current }: { current: string } = $props()
</script>

<nav aria-label={m.settings_nav_label()}>
    {#each SECTIONS as section (section.slug)}
        <a href="/settings/{section.slug}" aria-current={section.slug === current ? 'page' : undefined}>
            <section.icon size="1.15em" aria-hidden="true" />
            {section.title()}
        </a>
    {/each}
</nav>

<style>
    nav {
        position: sticky;
        top: 0;
        display: grid;
        align-content: start;
        gap: var(--s-1);
    }

    a {
        display: flex;
        align-items: center;
        gap: var(--s-3);
        padding: var(--s-2) var(--s-3);
        border-radius: var(--r-control);
        color: var(--ink-dim);
        text-decoration: none;
        transition:
            background-color 120ms var(--ease),
            color 120ms var(--ease);

        &:hover {
            background: var(--dusk);
            color: var(--ink);
        }

        &[aria-current='page'] {
            background: var(--moon-soft);
            color: var(--moon);
        }
    }
</style>
