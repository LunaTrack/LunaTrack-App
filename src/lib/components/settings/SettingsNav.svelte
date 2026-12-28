<script lang="ts">
    import { m } from '$lib/paraglide/messages'
    import { glide } from '$lib/ui/glide'
    import { SECTIONS } from './sections'

    let { current }: { current: string } = $props()
</script>

<nav aria-label={m.settings_nav_label()} {@attach glide("[aria-current='page']")}>
    {#each SECTIONS as section (section.slug)}
        <a href="/settings/{section.slug}" aria-current={section.slug === current ? 'page' : undefined}>
            <section.icon size="1.15em" aria-hidden="true" />
            {section.title()}
        </a>
    {/each}
</nav>

<style>
    nav {
        display: grid;
        align-content: start;
        gap: var(--s-1);
    }

    /* Rows are as tall as the rail's, so the two lists read as one family */
    a {
        display: flex;
        align-items: center;
        gap: var(--s-3);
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
</style>
