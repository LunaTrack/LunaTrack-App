/** What LunaTrack releases, in the order the user hears about it: the app, the tracker's firmware and the eye model. */
export const PRODUCTS = ['app', 'firmware', 'leap'] as const

export type Product = (typeof PRODUCTS)[number]

/** A version of each product, null where none is known. */
export type Versions = Record<Product, string | null>

export const NO_VERSIONS: Versions = { app: null, firmware: null, leap: null }

const REPOSITORIES: Record<Product, string> = {
    app: 'LunaTrack/LunaTrack-App',
    firmware: 'LunaTrack/LunaTrack-C5',
    leap: 'LunaTrack/LunaTrack-LEAP'
}

/** Where the user gets the newest release of a product. The capability must allow it. */
export const releasePage = (product: Product) => `https://github.com/${REPOSITORIES[product]}/releases/latest`

/** GitHub's answer about the newest release of a product; it leaves out drafts and pre-releases. */
export const latestReleaseApi = (product: Product) => `https://api.github.com/repos/${REPOSITORIES[product]}/releases/latest`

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
 * Whether a release is newer than what is in use.
 *
 * @param release Version of the release.
 * @param running Version in use.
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
 * The releases that are newer than what is in use.
 *
 * @param latest The newest releases.
 * @param running The versions in use.
 * @returns Their versions, null for a product that is up to date or unknown.
 */
export function newerThan(latest: Versions, running: Versions): Versions {
    const newer = (product: Product) => (isNewer(latest[product] ?? '', running[product] ?? '') ? latest[product] : null)

    return { app: newer('app'), firmware: newer('firmware'), leap: newer('leap') }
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
 * Ask GitHub for the version of a product's newest release.
 *
 * @param product The product.
 * @returns The version, or null when the firmware or the model has no release yet.
 * @throws If there is no connection or no answer in time, or no release of the app.
 */
export async function fetchLatestVersion(product: Product): Promise<string | null> {
    const response = await fetch(latestReleaseApi(product), {
        headers: { Accept: 'application/vnd.github+json' },
        cache: 'no-store',
        credentials: 'omit',
        referrerPolicy: 'no-referrer',
        signal: AbortSignal.timeout(ANSWER_TIMEOUT_MS)
    })

    // This app came from a release, so not finding one is a failure only there
    if (response.status === 404 && product !== 'app') return null

    if (!response.ok) throw new Error(`GitHub answered with status ${response.status}`)

    return versionOf(await response.json())
}
