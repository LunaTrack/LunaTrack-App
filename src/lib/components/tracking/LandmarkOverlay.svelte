<script lang="ts">
    import type { LandmarkPoint } from '$lib/api/landmarks'
    import { landmarks } from '$lib/state/landmarks'

    interface Props {
        /** Camera 0 to 2. */
        camera: number
        /** Whether to draw; the subscription is held only while this is true. */
        visible: boolean
    }

    let { camera, visible }: Props = $props()

    // Set only when the landmarks change, at most 30 times a second.
    let points = $state.raw<LandmarkPoint[] | null>(null)
    // The quality gate dropped this frame's gaze, so the app holds the last good one.
    let refused = $state(false)

    $effect(() => {
        if (!visible) return

        const release = landmarks.hold()
        let seen = -1
        let handle = 0

        const watch = () => {
            handle = requestAnimationFrame(watch)

            const version = landmarks.version(camera)
            if (version === seen) return

            seen = version
            points = landmarks.points(camera)
            refused = landmarks.refused(camera)
        }
        handle = requestAnimationFrame(watch)

        return () => {
            cancelAnimationFrame(handle)
            release()
            points = null
        }
    })

    // LEAP's points 0 to 5 go round the eye; 6 is the pupil.
    const outline = $derived(
        points === null
            ? ''
            : points
                  .slice(0, 6)
                  .map(([x, y]) => `${x},${y}`)
                  .join(' ')
    )
    const pupil = $derived(points?.[6] ?? null)
</script>

{#if visible && points !== null}
    <!-- The points are on 0..1 of the crop, which the picture under this fills -->
    <svg class="landmarks" class:refused viewBox="0 0 1 1" preserveAspectRatio="none" aria-hidden="true">
        <polygon class="outline" points={outline} />
        {#if pupil !== null}
            <line class="pupil" x1={pupil[0]} y1={pupil[1]} x2={pupil[0]} y2={pupil[1]} />
        {/if}
    </svg>
{/if}

<style>
    .landmarks {
        position: absolute;
        inset: 0;
        width: 100%;
        height: 100%;
        overflow: visible;
        pointer-events: none;
    }

    .outline {
        fill: none;
        stroke: var(--info);
        stroke-width: 1.5px;
        stroke-linejoin: round;
        vector-effect: non-scaling-stroke;
    }

    /* A zero-length line with a round cap stays a circle however the stretched picture is scaled */
    .pupil {
        stroke: var(--info);
        stroke-width: 7px;
        stroke-linecap: round;
        vector-effect: non-scaling-stroke;
    }

    .refused :is(.outline, .pupil) {
        stroke: var(--warn);
    }
</style>
