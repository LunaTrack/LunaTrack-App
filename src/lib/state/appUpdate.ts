/** Where the user gets the newest release. The capability must allow it. */
export const RELEASE_PAGE = 'https://github.com/LunaTrack/LunaTrack-App/releases/latest'

/** GitHub's answer about the newest release; it leaves out drafts and pre-releases. */
export const LATEST_RELEASE_API = 'https://api.github.com/repos/LunaTrack/LunaTrack-App/releases/latest'

/** How long GitHub may take to answer. */
const ANSWER_TIMEOUT_MS = 10_000

interface Version {
    /** Major, minor and patch. */
    numbers: number[]
    /** It comes before the release of the same numbers, such as `1.2.0-beta.1`. */
    preRelease: boolean
}

/** Read a version such as `1.2.0` or `1.2.0-beta.1`; null for anything else. */
function parseVersion(text: string): Version | null {
    const match = /^(\d+)\.(\d+)\.(\d+)(-[0-9A-Za-z.-]+)?(\+[0-9A-Za-z.-]+)?$/.exec(text)

    return match && { numbers: match.slice(1, 4).map(Number), preRelease: match[4] !== undefined }
}

/**
 * Whether a release is newer than the running app.
 *
 * @param release Version of the release.
 * @param running Version of the app.
 * @returns False also when one of them is not a version.
 */
export function isNewer(release: string, running: string): boolean {
    const [next, current] = [parseVersion(release), parseVersion(running)]

    if (next === null || current === null) return false

    for (let index = 0; index < next.numbers.length; index++) {
        const difference = next.numbers[index] - current.numbers[index]

        if (difference !== 0) return difference > 0
    }

    // The same numbers: only the finished release is newer than what came before it
    return current.preRelease && !next.preRelease
}

/**
 * The version in GitHub's answer about a release, whose tag is the version with or without a `v`.
 *
 * @param release The answer.
 * @returns The version without the `v`.
 * @throws If the answer has no tag that is a version.
 */
export function versionOf(release: unknown): string {
    const tag = typeof release === 'object' && release !== null && 'tag_name' in release ? release.tag_name : null
    const version = typeof tag === 'string' ? tag.replace(/^v/, '') : ''

    if (parseVersion(version) === null) throw new Error(`the newest release has no version: ${String(tag)}`)

    return version
}

/**
 * Ask GitHub for the version of the newest release.
 *
 * @throws If there is no connection, no release or no answer in time.
 */
export async function fetchLatestVersion(): Promise<string> {
    const response = await fetch(LATEST_RELEASE_API, {
        headers: { Accept: 'application/vnd.github+json' },
        cache: 'no-store',
        credentials: 'omit',
        referrerPolicy: 'no-referrer',
        signal: AbortSignal.timeout(ANSWER_TIMEOUT_MS)
    })

    if (!response.ok) throw new Error(`GitHub answered with status ${response.status}`)

    return versionOf(await response.json())
}
