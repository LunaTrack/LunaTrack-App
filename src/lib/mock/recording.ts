import type { RecorderStatus, RecordingState, ReplayStatus } from '../api/types'

type Args = Record<string, unknown>

/** Where the mock pretends recordings go. */
const FOLDER = 'C:\mock\recordings'

/** Bytes of one recorded frame: tag, stream, time and 224 x 224 pixels. */
const FRAME_BYTES = 1 + 1 + 8 + 224 * 224

/** Frames a second the mock pretends each camera gives. */
const MOCK_FPS = 60

/** How long the mock's replays last. */
const REPLAY_MS = 30_000

/**
 * Recording and replay handlers. Nothing is written or played: the status follows the clock, so the developer bar shows
 * a recording that grows and a replay that moves along.
 */
export function createRecordingHandlers(): Record<string, (args: Args) => unknown> {
    let recording: { status: RecorderStatus; startedAt: number } | null = null
    let replay: { status: ReplayStatus; startedAt: number } | null = null
    let count = 0

    const recorderNow = (): RecorderStatus | null => {
        if (recording === null) return null

        const { status, startedAt } = recording
        if (status.done) return status

        const elapsedMs = Math.min(Date.now() - startedAt, status.maxMs)
        const frames = Math.floor((elapsedMs / 1000) * MOCK_FPS)
        const counts = [0, 1, 2].map(camera => (status.cameras.includes(camera) ? frames : 0)) as [number, number, number]
        const now = {
            ...status,
            elapsedMs,
            frames: counts,
            bytes: counts.reduce((sum, n) => sum + n, 0) * FRAME_BYTES,
            done: elapsedMs >= status.maxMs
        }
        if (now.done) recording = { status: now, startedAt }

        return now
    }

    const replayNow = (): ReplayStatus | null => {
        if (replay === null) return null

        const { status, startedAt } = replay
        if (status.done) return status

        const played = Date.now() - startedAt
        const rounds = Math.floor(played / REPLAY_MS)
        const done = !status.looping && rounds > 0

        return { ...status, positionMs: done ? REPLAY_MS : played % REPLAY_MS, rounds, done }
    }

    const state = (): RecordingState => ({ recording: recorderNow(), replay: replayNow(), folder: FOLDER })

    return {
        get_recording_state: state,
        start_recording: args => {
            count += 1
            recording = {
                startedAt: Date.now(),
                status: {
                    path: `${FOLDER}\${String(args.name)}.ltrec`,
                    cameras: args.cameras as number[],
                    elapsedMs: 0,
                    maxMs: Number(args.maxSeconds) * 1000,
                    frames: [0, 0, 0],
                    dropped: 0,
                    bytes: 0,
                    done: false,
                    error: null
                }
            }

            return state()
        },
        stop_recording: () => {
            const now = recorderNow()
            if (recording !== null && now !== null) recording = { ...recording, status: { ...now, done: true } }

            return state()
        },
        start_replay: args => {
            replay = {
                startedAt: Date.now(),
                status: {
                    path: `${FOLDER}\rec-mock-${count}.ltrec`,
                    positionMs: 0,
                    durationMs: REPLAY_MS,
                    looping: Boolean(args.looping),
                    rounds: 0,
                    done: false,
                    error: null
                }
            }

            return state()
        },
        stop_replay: () => {
            const now = replayNow()
            if (replay !== null && now !== null) replay = { ...replay, status: { ...now, done: true } }

            return state()
        }
    }
}
