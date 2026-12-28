<script lang="ts">
    import type { Snippet } from 'svelte'

    interface Props {
        /** What the screen shows, in SVG units from 0 0 to 196 344. */
        children: Snippet
    }

    let { children }: Props = $props()
</script>

<svg viewBox="0 0 220 380">
    <rect class="case" x="2" y="2" width="216" height="376" rx="28" />
    <rect class="screen" x="12" y="18" width="196" height="344" rx="16" />

    <g class="content" transform="translate(12 18)">{@render children()}</g>
</svg>

<style>
    .case {
        fill: var(--void);
        stroke: var(--twilight-hi);
        stroke-width: 3;
    }

    .screen {
        fill: var(--night);
    }

    .content {
        & :global(text) {
            fill: var(--ink);
            font-family: var(--font-body);
            font-size: 12px;
        }

        & :global(.row) {
            fill: var(--dusk);
        }

        & :global(.dim) {
            fill: var(--ink-dim);
        }

        /* What the user presses on this page of the guide */
        & :global(.target) {
            fill: var(--moon-soft);
            stroke: var(--moon);
            stroke-width: 1.5;
        }
    }
</style>
