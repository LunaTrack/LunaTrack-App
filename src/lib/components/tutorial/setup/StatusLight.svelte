<script lang="ts">
    interface Props {
        color: 'blue' | 'amber' | 'green' | 'purple' | 'red'
        /** How the light behaves, in the firmware's own timing. */
        pattern?: 'steady' | 'pulse' | 'blink' | 'breathe'
    }

    let { color, pattern = 'steady' }: Props = $props()
</script>

<!-- The text beside it names the colour and the pattern, so without motion it is simply lit -->
<span class="light {color} {pattern}" aria-hidden="true"></span>

<style>
    .light {
        display: block;
        flex: none;
        width: 1.1rem;
        height: 1.1rem;
        border-radius: 50%;
        background: var(--light);
        box-shadow: 0 0 0.9rem color-mix(in oklab, var(--light) 60%, transparent);

        &.blue {
            --light: var(--info);
        }

        &.amber {
            --light: var(--warn);
        }

        &.green {
            --light: var(--ok);
        }

        &.purple {
            --light: var(--moon);
        }

        &.red {
            --light: var(--bad);
        }

        &.pulse {
            animation: swell 2s linear infinite;
        }

        &.breathe {
            animation: swell 5s ease-in-out infinite;
        }

        &.blink {
            animation: blink 1s step-end infinite;
        }
    }

    @keyframes swell {
        0%,
        100% {
            opacity: 0.12;
        }

        50% {
            opacity: 1;
        }
    }

    @keyframes blink {
        0% {
            opacity: 1;
        }

        50% {
            opacity: 0.12;
        }
    }
</style>
