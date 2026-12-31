<script lang="ts">
    import eye from '$lib/assets/crop-examples/eye.webp'
    import face from '$lib/assets/crop-examples/face.webp'
    import { m } from '$lib/paraglide/messages'
    import { FACE_STREAM } from '$lib/state/frames.svelte'

    interface Props {
        /** Camera 0 to 2. */
        camera: number
    }

    let { camera }: Props = $props()

    const isFace = $derived(camera === FACE_STREAM)
</script>

<!-- A rendered person, not a recording. The frames lie side by side in one picture: the eye looks from one side to the other,
     which shows what level means, and the mouth opens, which shows the room the chin needs. The right eye is the left one
     mirrored. -->
<div
    class={['example', camera === 1 && 'mirrored', isFace && 'face']}
    role="img"
    aria-label={m.config_crop_example()}
    style:background-image="url({isFace ? face : eye})"
></div>

<style>
    .example {
        /* How many frames the picture has, and the one that stands still without motion */
        --frames: 25;
        --rest: 50%;

        aspect-ratio: 1;
        border-radius: var(--r-control);
        background-color: var(--void);
        background-position: var(--rest) 0;
        background-size: calc(var(--frames) * 100%) 100%;
        animation: play 1.8s steps(var(--frames), jump-none) infinite alternate;
    }

    .face {
        --frames: 19;
        --rest: 0%;
    }

    .mirrored {
        scale: -1 1;
    }

    /* Both ends are held for a moment. The renders themselves start and end slowly. */
    @keyframes play {
        0%,
        15% {
            background-position: 0 0;
        }

        85%,
        100% {
            background-position: 100% 0;
        }
    }
</style>
