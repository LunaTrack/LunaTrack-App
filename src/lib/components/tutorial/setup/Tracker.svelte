<script lang="ts">
    interface Props {
        /** The colour of its status light, as a CSS value; null while the tracker is off. */
        light: string | null
        /** Units of the picture per millimetre of the real tracker. */
        scale: number
    }

    let { light, scale }: Props = $props()
</script>

<!--
    The front of the tracker, 84.5 by 63.1 mm: the case with two ears and the three lugs that hold it on the headset. The
    outline is as thick as in the rest of the picture at any scale.
-->
<g transform="scale({scale})" stroke-width={2 / scale}>
    <!-- The power switch, on the side of the USB socket -->
    <rect class="shape" x="-2" y="40" width="4" height="7" rx="1" />

    <path
        class="shape"
        d="M0 18.5 a4 4 0 0 1 4 -4 V11.1 a1.5 1.5 0 0 1 1.5 -1.5 H16.6 a1.5 1.5 0 0 1 1.5 1.5 V14.5
            H25.1 V1.5 a1.5 1.5 0 0 1 1.5 -1.5 H31.6 a1.5 1.5 0 0 1 1.5 1.5 V14.5
            H39.7 V1.5 a1.5 1.5 0 0 1 1.5 -1.5 H44.2 a1.5 1.5 0 0 1 1.5 1.5 V14.5
            H52.3 V1.5 a1.5 1.5 0 0 1 1.5 -1.5 H58.8 a1.5 1.5 0 0 1 1.5 1.5 V14.5
            H66.4 V11.1 a1.5 1.5 0 0 1 1.5 -1.5 H79 a1.5 1.5 0 0 1 1.5 1.5 V14.5
            a4 4 0 0 1 4 4 V59.1 a4 4 0 0 1 -4 4 H4 a4 4 0 0 1 -4 -4 Z"
    />

    <!-- The camera for the face -->
    <circle class="lens" cx="41.4" cy="38.7" r="3.4" />

    {#if light !== null}
        <circle class="halo" cx="28" cy="23" r="6" style:fill={light} />
        <circle cx="28" cy="23" r="3" style:fill={light} />
    {/if}
</g>

<style>
    /* A picture on a raised ground sets its own fill */
    .shape {
        fill: var(--tracker, var(--twilight));
        stroke: var(--ink-faint);
    }

    .lens {
        fill: var(--void);
    }

    .halo {
        opacity: 0.25;
    }
</style>
