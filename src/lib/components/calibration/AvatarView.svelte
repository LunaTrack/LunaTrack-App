<script lang="ts">
    import { asset } from '$app/paths'
    import { openAvatar, type RemoteAvatar } from '$lib/avatar/client'
    import { approachPose, avatarPose, restPose } from '$lib/avatar/mapping'
    import { m } from '$lib/paraglide/messages'
    import { avatarFeed } from '$lib/state/avatarFeed'
    import { DEFAULT_EYE } from '$lib/state/calibration'
    import { calibration } from '$lib/state/calibration.svelte'

    interface Props {
        /** Keep the last picture and take no more values. */
        paused?: boolean
    }

    let { paused = false }: Props = $props()

    const MODEL = '/models/FacialPreviewFemale.vrm'

    /** The longest step the easing takes, so a view that was hidden for a while does not jump. */
    const MAX_STEP_SEC = 0.1

    let canvas = $state<HTMLCanvasElement>()
    let width = $state(0)
    let height = $state(0)
    let scene = $state.raw<RemoteAvatar>()
    let failed = $state(false)

    // The pose outlasts a pause, so resuming moves on from the picture on screen
    const pose = restPose()

    $effect(() => {
        if (!canvas) return

        const opened = openAvatar(canvas, asset(MODEL))
        let gone = false

        opened.ready.then(
            () => {
                if (!gone) scene = opened
            },
            error => {
                console.warn('avatar failed to load', error)
                failed = true
            }
        )

        return () => {
            gone = true
            opened.close()
            scene = undefined
        }
    })

    // A new size clears the canvas, so a paused view draws again at once
    $effect(() => {
        if (!scene) return

        scene.resize(width, height)
        scene.draw(pose)
    })

    $effect(() => {
        const drawing = scene
        if (!drawing || paused) return

        const release = avatarFeed.hold()
        let last = performance.now()

        let request = requestAnimationFrame(function step(now) {
            const gaze = calibration.calibration?.eye.gazeFullScaleDeg ?? DEFAULT_EYE.gazeFullScaleDeg

            approachPose(pose, avatarPose(avatarFeed.names, avatarFeed.values, gaze), Math.min((now - last) / 1000, MAX_STEP_SEC))
            last = now

            drawing.draw(pose)
            request = requestAnimationFrame(step)
        })

        return () => {
            cancelAnimationFrame(request)
            release()
        }
    })

    // The pointer that is dragging, and where it was last
    let drag: { id: number; x: number; y: number; shifts: boolean } | undefined

    function grab(event: PointerEvent & { currentTarget: HTMLCanvasElement }) {
        event.currentTarget.setPointerCapture(event.pointerId)
        drag = { id: event.pointerId, x: event.clientX, y: event.clientY, shifts: event.button !== 0 || event.shiftKey }
    }

    function move(event: PointerEvent) {
        if (drag?.id !== event.pointerId) return

        const dx = event.clientX - drag.x
        const dy = event.clientY - drag.y
        const shifts = drag.shifts
        drag = { ...drag, x: event.clientX, y: event.clientY }

        if (shifts) scene?.shift(dx, dy)
        else scene?.turn(dx, dy)
    }

    function wheel(event: WheelEvent) {
        event.preventDefault()
        scene?.zoom(event.deltaY)
    }
</script>

<div class="view" bind:clientWidth={width} bind:clientHeight={height}>
    <!-- Mirrored, so that looking to one side moves the avatar's eyes to the same side of the screen -->
    <canvas
        bind:this={canvas}
        aria-label={m.calib_preview_avatar()}
        title={m.calib_preview_controls()}
        onpointerdown={grab}
        onpointermove={move}
        onlostpointercapture={() => (drag = undefined)}
        ondblclick={() => scene?.resetView()}
        oncontextmenu={event => event.preventDefault()}
        onwheel={wheel}
    ></canvas>

    {#if failed}
        <p role="alert">{m.calib_preview_failed()}</p>
    {:else if !scene}
        <p role="status">{m.calib_preview_loading()}</p>
    {/if}
</div>

<style>
    .view {
        position: relative;
        width: 100%;
        height: 100%;
        overflow: hidden;
    }

    canvas {
        position: absolute;
        inset: 0;
        width: 100%;
        height: 100%;
        transform: scaleX(-1);
        cursor: grab;
        touch-action: none;

        &:active {
            cursor: grabbing;
        }
    }

    p {
        position: absolute;
        inset: 0;
        display: grid;
        place-items: center;
        padding: var(--s-3);
        color: var(--ink-dim);
        font-size: var(--fs-xs);
        text-align: center;
    }
</style>
