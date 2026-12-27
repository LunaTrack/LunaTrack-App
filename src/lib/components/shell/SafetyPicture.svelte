<script lang="ts">
    import Tracker from '$lib/components/tutorial/setup/Tracker.svelte'

    interface Props {
        /** What the picture is about: the LED near the eye, stopping when it gets hot, or the brightness limit. */
        about: 'led' | 'stop' | 'limit'
    }

    let { about }: Props = $props()
</script>

<!-- One flat picture of the safety notice, in the style of the setup guide -->
<svg viewBox="0 0 368 186" aria-hidden="true">
    {#if about === 'led'}
        <!-- The eye looks a little towards the LED, as it does with the real one, and catches its light -->
        <path class="eye" d="M40 93 C78 45 150 45 188 93 C150 141 78 141 40 93 Z" />
        <circle class="iris" cx="130" cy="93" r="28" />
        <circle class="pupil" cx="135" cy="93" r="13" />
        <circle class="glint" cx="143" cy="85" r="5" />

        <!-- Dotted, since nobody sees this light -->
        <path class="light" d="M258 75 C250 87 250 99 258 111 M238 65 C224 83 224 103 238 121 M218 55 C200 79 200 107 218 131" />

        <path class="lamp" d="M288 79 A14 14 0 0 0 288 107 Z" />
        <rect class="part" x="287" y="71" width="38" height="44" rx="7" />
    {:else if about === 'stop'}
        <g transform="translate(150 62)"><Tracker light={null} scale={1.75} /></g>

        <path class="heat" d="M190 48 c-7 -8 7 -14 0 -24 M224 48 c-7 -8 7 -14 0 -24 M258 48 c-7 -8 7 -14 0 -24" />

        <!-- Its cable is out. It comes from beyond the picture, however wide that is. -->
        <path class="cable" d="M-200 150 H46" />
        <rect class="plug" x="44" y="135" width="42" height="30" rx="7" />
        <rect class="metal" x="85" y="142" width="20" height="16" rx="2" />
        <path class="spark" d="M118 133 l11 -9 M122 150 h14 M118 167 l11 9" />
    {:else}
        <!-- The brightness ends at the lock -->
        <circle class="sun" cx="66" cy="70" r="7" />
        <path
            class="rays"
            d="M66 52 v-4 M66 92 v-4 M48 70 h-4 M88 70 h-4 M53 57 l-3 -3 M82 86 l-3 -3 M53 83 l-3 3 M82 54 l-3 3"
        />

        <rect class="track" x="44" y="104" width="280" height="22" rx="11" />
        <rect class="level" x="44" y="104" width="176" height="22" rx="11" />
        <path class="beyond" d="M260 115 H312" />

        <path class="shackle" d="M205 78 V62 a15 15 0 0 1 30 0 V78" />
        <path class="stop" d="M220 118 V140" />
        <rect class="lock" x="194" y="76" width="52" height="42" rx="8" />
        <circle class="keyhole" cx="220" cy="94" r="5" />
        <path class="keyway" d="M220 96 V105" />
    {/if}
</svg>

<style>
    svg {
        /* Things stand out from the picture's ground, which is --twilight itself */
        --thing: color-mix(in oklab, var(--twilight-hi), var(--ink-faint) 25%);
        --tracker: var(--thing);

        display: block;
        width: 100%;
        height: 100%;
        overflow: visible;
    }

    path {
        fill: none;
        stroke-linecap: round;
        stroke-linejoin: round;
    }

    /* An eye is white with a dark pupil in every palette */
    .eye {
        fill: var(--eye-white);
        stroke: var(--ink-faint);
        stroke-width: 2.5;
    }

    /* The palette's own accent, but always about halfway between the white and the pupil */
    .iris {
        fill: oklch(from var(--moon) 0.7 min(c * 2, 0.12) h);
    }

    .pupil {
        fill: var(--eye-dark);
    }

    .glint {
        fill: var(--eye-white);
    }

    .light {
        stroke: var(--star);
        stroke-width: 4;
        stroke-dasharray: 0.1 9;
    }

    .lamp,
    .level {
        fill: var(--star);
    }

    .part {
        fill: var(--thing);
        stroke: var(--ink-faint);
        stroke-width: 2.5;
    }

    .heat {
        stroke: var(--warn);
        stroke-width: 4.5;
    }

    .cable {
        stroke: var(--ink-faint);
        stroke-width: 7;
        stroke-linecap: butt;
    }

    .plug {
        fill: var(--ink-faint);
    }

    .metal,
    .sun {
        fill: var(--ink-dim);
    }

    .spark {
        stroke: var(--star);
        stroke-width: 4;
    }

    .rays {
        stroke: var(--ink-dim);
        stroke-width: 3.5;
    }

    .track {
        fill: var(--void);
    }

    .beyond {
        stroke: var(--ink-faint);
        stroke-width: 4;
        stroke-dasharray: 0.1 10;
    }

    .shackle {
        stroke: var(--moon);
        stroke-width: 6;
    }

    .stop {
        stroke: var(--moon);
        stroke-width: 4;
    }

    .lock {
        fill: var(--moon);
    }

    .keyhole {
        fill: var(--night);
    }

    .keyway {
        stroke: var(--night);
        stroke-width: 4;
    }
</style>
