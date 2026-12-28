<script lang="ts">
    import Emphasis from '$lib/components/tutorial/Emphasis.svelte'
    import { m } from '$lib/paraglide/messages'
    import GuideSheet from './GuideSheet.svelte'
    import Tracker from './Tracker.svelte'
</script>

<GuideSheet>
    {#snippet figure()}
        <svg viewBox="0 0 320 252">
            <!-- From the USB socket on the left side of the tracker to a charger -->
            <path class="cable" d="M50 152 C 4 152, 4 226, 52 226 H 180" />
            <rect class="metal" x="70" y="146" width="20" height="12" rx="2" />
            <rect class="plug" x="44" y="141" width="30" height="22" rx="5" />

            <rect class="plug" x="178" y="206" width="54" height="40" rx="8" />
            <path class="pins" d="M234 218 H 248 M234 234 H 248" />

            <g transform="translate(86 8)"><Tracker light="var(--info)" scale={2.6} /></g>
        </svg>
    {/snippet}

    <ol>
        <li><p><Emphasis text={m.setup_power_connect()} /></p></li>
        <li><p>{m.setup_power_light()}</p></li>
    </ol>

    <p class="aside">{m.setup_power_splitter()}</p>
    <p class="aside">{m.setup_power_stuck()}</p>
</GuideSheet>

<style>
    .cable {
        fill: none;
        stroke: var(--ink-faint);
        stroke-width: 6;
    }

    .metal {
        fill: var(--ink-dim);
    }

    .pins {
        stroke: var(--ink-dim);
        stroke-width: 5;
        stroke-linecap: round;
    }

    .plug {
        fill: var(--ink-faint);
    }
</style>
