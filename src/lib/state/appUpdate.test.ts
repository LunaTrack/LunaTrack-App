import { afterEach, describe, expect, it, vi } from 'vitest'
import { version as packageVersion } from '../../../package.json'
import capability from '../../../src-tauri/capabilities/default.json'
import cargo from '../../../src-tauri/Cargo.toml?raw'
import { version as tauriVersion } from '../../../src-tauri/tauri.conf.json'
import { fetchLatestVersion, isNewer, LATEST_RELEASE_API, RELEASE_PAGE, versionOf } from './appUpdate'

afterEach(() => vi.unstubAllGlobals())

describe('isNewer', () => {
    it('compares numbers and not text', () => {
        expect(isNewer('0.2.0', '0.1.0')).toBe(true)
        expect(isNewer('0.10.0', '0.9.9')).toBe(true)
        expect(isNewer('1.0.0', '0.9.0')).toBe(true)

        expect(isNewer('0.1.0', '0.1.0')).toBe(false)
        expect(isNewer('0.9.9', '0.10.0')).toBe(false)
    })

    it('puts a pre-release before the release of the same numbers', () => {
        expect(isNewer('0.2.0', '0.2.0-beta.1')).toBe(true)
        expect(isNewer('0.2.0-beta.1', '0.2.0')).toBe(false)
        expect(isNewer('0.2.0', '0.3.0-beta.1')).toBe(false)
    })

    it('announces nothing it cannot read', () => {
        expect(isNewer('nightly', '0.1.0')).toBe(false)
        expect(isNewer('0.2.0', '')).toBe(false)
    })
})

describe('versionOf', () => {
    it('reads the tag with or without a v', () => {
        expect(versionOf({ tag_name: 'v0.2.0' })).toBe('0.2.0')
        expect(versionOf({ tag_name: '0.2.0' })).toBe('0.2.0')
    })

    it('refuses an answer without a version', () => {
        for (const answer of [null, 'v0.2.0', {}, { tag_name: 2 }, { tag_name: 'firmware-3' }])
            expect(() => versionOf(answer), JSON.stringify(answer)).toThrow()
    })
})

describe('fetchLatestVersion', () => {
    it('asks for the newest release', async () => {
        const fetch = vi.fn().mockResolvedValue(Response.json({ tag_name: 'v0.2.0' }))
        vi.stubGlobal('fetch', fetch)

        expect(await fetchLatestVersion()).toBe('0.2.0')
        expect(fetch.mock.calls[0][0]).toBe(LATEST_RELEASE_API)
    })

    it('fails when there is no release', async () => {
        // GitHub answers 404 then, with a body that must not be read as a release
        vi.stubGlobal('fetch', vi.fn().mockResolvedValue(Response.json({ message: 'Not Found' }, { status: 404 })))

        await expect(fetchLatestVersion()).rejects.toThrow('404')
    })
})

describe('a release', () => {
    it('has the same version in every manifest', () => {
        // The app compares its crate version with the tag, while the installer is named after the one in tauri.conf.json
        const crateVersion = /^version = "([^"]+)"/m.exec(cargo)?.[1]

        expect(crateVersion).toBe(tauriVersion)
        expect(packageVersion).toBe(tauriVersion)
    })

    it('has a page the app may open', () => {
        const allowed = capability.permissions.flatMap(permission =>
            typeof permission === 'object' ? permission.allow.map(entry => entry.url) : []
        )

        expect(allowed.some(url => url.endsWith('/*') && RELEASE_PAGE.startsWith(url.slice(0, -1)))).toBe(true)
    })
})
