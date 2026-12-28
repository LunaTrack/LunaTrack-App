// Collects the licences of the packages and files that ship inside the app into one file for the installed `licenses/` folder.
//
//     pnpm notices
//
// `pnpm tauri build` runs it, so the file always matches what is being built, and it isn't committed. The app itself only shows
// what is in src/lib/included-files.json.
//
// It stops on a licence that is not in ACCEPTED and on a package that brings no licence text, so that a person looks at both.

import { execSync } from 'node:child_process'
import { mkdirSync, readdirSync, readFileSync, writeFileSync } from 'node:fs'
import { dirname, join } from 'node:path'
import process from 'node:process'
import { fileURLToPath } from 'node:url'

const ROOT = join(dirname(fileURLToPath(import.meta.url)), '..')

/** Beside the licences of the DLLs, which src-tauri/build.rs copies there. The whole folder is bundled. */
const OUTPUT = join(ROOT, 'src-tauri/runtime/licenses/THIRD-PARTY-NOTICES.txt')

/** The system the app is released for. Crates for others don't ship. */
const TARGET = 'x86_64-pc-windows-msvc'

/**
 * Licences that fit an Apache-2.0 app, each with the names that files with its text have. MPL-2.0 asks for the source, which is
 * where the addresses at the top of the file lead.
 */
const ACCEPTED = {
    'Apache-2.0': /apache/i,
    MIT: /mit/i,
    'MIT-0': /mit-?0/i,
    Unlicense: /unlicense/i,
    Zlib: /zlib/i,
    '0BSD': /0bsd/i,
    'BSD-3-Clause': /bsd/i,
    'CC0-1.0': /cc0/i,
    ISC: /isc/i,
    'MPL-2.0': /mpl/i,
    'Unicode-3.0': /unicode/i
}

/**
 * Which one is used of a choice. Apache-2.0 has no line of the author's in it, so all its packages share one text. BSD is ahead of
 * MIT for the one crate that offers both and only brings the text of the first.
 */
const PREFERRED = ['Apache-2.0', 'BSD-3-Clause', 'MIT']

const LICENCE_FILE = /^(licen[cs]e|copying|copyright|notice|unlicense)/i

/** Files that say more than the licence itself, and so are always needed. */
const EXTRA_FILE = /notice|third.?party/i

/** Texts for packages that don't bring their own. */
const MISSING_TEXTS = {
    // Made from the same repository as the crate
    '@tauri-apps/plugin-opener': () => crateFile('tauri-plugin-opener', 'LICENSE_MIT'),
    // The same repository and licence as its sibling
    'alloc-stdlib': () => crateFile('alloc-no-stdlib', 'LICENSE'),
    // The plain MPL-2.0, which has no line of the author's
    selectors: () => crateFile('cssparser', 'LICENSE'),
    'webview2-com': () => join(ROOT, 'scripts/notices/webview2-com.txt'),
    'webview2-com-macros': () => join(ROOT, 'scripts/notices/webview2-com.txt'),
    'webview2-com-sys': () => join(ROOT, 'scripts/notices/webview2-com.txt')
}

/** Listed as runtime packages, but nothing of them ends up in the app: types, and what only the Svelte compiler uses. */
const BUILD_ONLY =
    /^(@types\/.*|@pixiv\/types-.*|@jridgewell\/.*|@sveltejs\/acorn-typescript|acorn|aria-query|axobject-query|esrap|is-reference|locate-character|magic-string|zimmerframe)$/

/** Build tools that also put code of their own into the app. */
const BUILD_WITH_RUNTIME = ['@inlang/paraglide-js', '@sveltejs/kit']

const metadata = JSON.parse(run(`cargo metadata --format-version 1 --locked --filter-platform ${TARGET}`))
const problems = []

const apache = apacheText()
const files = JSON.parse(readFileSync(join(ROOT, 'src/lib/included-files.json'), 'utf8'))

const groups = [
    { title: 'Files', items: files.filter(({ dll }) => !dll).map(includedFile) },
    { title: 'Rust crates', items: crates().map(notice).sort(byName) },
    { title: 'JavaScript packages', items: npmPackages().map(notice).sort(byName) }
]

if (problems.length > 0) {
    console.error(problems.join('\n'))
    process.exit(1)
}

const content = asText(groups)

mkdirSync(dirname(OUTPUT), { recursive: true })
writeFileSync(OUTPUT, content)

console.log(
    `Third-party notices: ${groups.map(({ title, items }) => `${items.length} ${title}`).join(', ')},`,
    `${Math.round(content.length / 1000)} KB`
)

/** The crates that the app is built from, its own left out. */
function crates() {
    const packages = new Map(metadata.packages.map(item => [item.id, item]))
    const nodes = new Map(metadata.resolve.nodes.map(node => [node.id, node]))

    const found = new Set()
    const open = [metadata.packages.find(item => item.name === 'lunatrack').id]

    while (open.length > 0) {
        const id = open.pop()
        if (found.has(id)) continue
        found.add(id)

        // `kind` is null for an ordinary dependency, unlike those of tests and build scripts
        for (const { pkg, dep_kinds } of nodes.get(id).deps) if (dep_kinds.some(({ kind }) => kind === null)) open.push(pkg)
    }

    return [...found]
        .map(id => packages.get(id))
        .filter(item => item.source !== null)
        .map(({ name, version, license, manifest_path }) => ({ name, version, license, folder: dirname(manifest_path) }))
}

/** The JavaScript packages in the app. A few of them may have been left out of the bundle by the compiler. */
function npmPackages() {
    const runtime = Object.values(JSON.parse(run('pnpm licenses list --prod --json')))
        .flat()
        .filter(({ name }) => !BUILD_ONLY.test(name))
        .flatMap(({ name, versions, license, paths }) =>
            versions.map((version, i) => ({ name, version, license, folder: paths[i] }))
        )

    const tools = BUILD_WITH_RUNTIME.map(name => {
        const folder = join(ROOT, 'node_modules', name)
        const { version, license } = JSON.parse(readFileSync(join(folder, 'package.json'), 'utf8'))

        return { name, version, license, folder }
    })

    return [...runtime, ...tools]
}

/** A package with the licence it is used under and the texts that go with it. */
function notice({ name, version, license, folder }) {
    const used = choose(name, license)

    return { title: `${name} ${version}`, license: used.join(' AND '), texts: textsOf(name, used, folder) }
}

function includedFile({ name, license, url, text }) {
    return { title: name, license, url, texts: [readFileSync(join(ROOT, 'static', text), 'utf8')] }
}

/**
 * Pick one licence of every choice.
 *
 * @param license Such as "MIT", "MIT OR Apache-2.0", or "(MIT OR Apache-2.0) AND Unicode-3.0".
 * @returns The licences that all apply. A problem is noted for each that nobody has accepted yet.
 */
function choose(name, license) {
    const parts = (license ?? 'none').replaceAll(/\s*\/\s*/g, ' OR ').split(' AND ')

    // Without brackets, "A OR B AND C" means something else than what is read here
    if (parts.length > 1 && parts.some(part => part.includes(' OR ') && !/^\(.*\)$/.test(part)))
        problems.push(`${name}: cannot read the licence (${license})`)

    return parts.map(part => {
        const choices = part.replaceAll(/[()]/g, '').trim().split(' OR ')
        const accepted = [...PREFERRED, ...choices].find(id => choices.includes(id) && id in ACCEPTED)

        if (!accepted) problems.push(`${name}: licence is not accepted yet (${license})`)

        return accepted
    })
}

/** The licence texts of a package, without those of licences that it isn't used under. */
function textsOf(name, used, folder) {
    if (MISSING_TEXTS[name]) return [readFileSync(MISSING_TEXTS[name](), 'utf8')]

    const own = used.filter(id => id !== 'Apache-2.0')
    const shared = own.length < used.length ? [apache] : []

    const others = Object.entries(ACCEPTED).filter(([id, pattern]) => !own.includes(id) && !own.some(it => pattern.test(it)))

    const chosen = readdirSync(folder, { withFileTypes: true })
        .filter(entry => entry.isFile() && LICENCE_FILE.test(entry.name) && !entry.name.endsWith('.spdx'))
        .map(entry => entry.name)
        .filter(file => EXTRA_FILE.test(file) || (own.length > 0 && !others.some(([, pattern]) => pattern.test(file))))
        .sort()

    if (own.length > 0 && chosen.length === 0) problems.push(`${name}: no licence text, add one to MISSING_TEXTS`)

    const texts = chosen.map(file => readFileSync(join(folder, file), 'utf8'))

    // The Apache License can also be in a file that isn't named after it
    return [...shared, ...texts.filter(text => shared.length === 0 || !/^\s*Apache License\s+Version 2\.0/.test(text))]
}

/** The terms of the Apache License, from the app's own copy but without its line of copyright. */
function apacheText() {
    const [terms, rest] = readFileSync(join(ROOT, 'LICENSE'), 'utf8').split('END OF TERMS AND CONDITIONS')
    if (rest === undefined) throw new Error('LICENSE is not the Apache License')

    return `${terms}END OF TERMS AND CONDITIONS`
}

/** Everything in one text to read in an editor, with each licence text only once. */
function asText(groups) {
    const line = '-'.repeat(80)
    const texts = new Map()

    // Copies that only differ in their line breaks count as the same
    const numberOf = text => {
        const key = text.replaceAll(/\s+/g, ' ').replaceAll('http://', 'https://')
        if (!texts.has(key)) texts.set(key, text)

        return `[${[...texts.keys()].indexOf(key) + 1}]`
    }

    const list = groups.flatMap(({ title, items }) => [
        title,
        '',
        ...items.map(({ title, license, url, texts }) => {
            const parts = texts.map(splitMit)
            const numbers = [...new Set(parts.map(({ terms }) => numberOf(terms)))].join(' ')
            const owners = parts.flatMap(({ owners }) => owners).map(owner => `\n      ${owner}`)

            return `  ${title}${url ? `, ${url}` : ''}: ${license} ${numbers}${owners.join('')}`
        }),
        ''
    ])

    return [
        'LunaTrack contains the software and files of others that are listed here. The numbers lead to their licence texts below.',
        'ONNX Runtime, DirectML and OpenVR have files of their own in this folder.',
        '',
        'The source of a Rust crate is at https://crates.io/crates/NAME/VERSION, and that of a JavaScript package at',
        'https://www.npmjs.com/package/NAME/v/VERSION. Where a package offers a choice of licences, the one named here is used.',
        '',
        ...list,
        ...[...texts.values()].map((text, i) => `${line}\n[${i + 1}]\n${line}\n\n${text}\n`)
    ].join('\n')
}

/**
 * Take the lines of copyright out of an MIT licence. The rest is the same for most packages, so it is needed only once.
 *
 * @returns Those lines and the terms, or everything as the terms when it is another licence or has more in it.
 */
function splitMit(text) {
    const whole = tidy(text)
    const [, head, terms] =
        /^(?:(?:the )?mit license.*\n[\s=]*)?((?:.*\n)*?)(permission is hereby granted[^]*)$/i.exec(whole) ?? []

    const owners = (head ?? '').split('\n').filter(row => row !== '')
    if (owners.length === 0 || !owners.every(row => /copyright|\(c\)/i.test(row))) return { owners: [], terms: whole }

    return { owners, terms: `MIT License\n\n${terms}` }
}

/** Unix line ends, and no empty lines around it. */
function tidy(text) {
    return text
        .replace(/^\uFEFF/, '')
        .split(/\r?\n/)
        .map(row => row.trimEnd())
        .join('\n')
        .replace(/^\n+|\n+$/g, '')
}

/** The path of a file in another crate of the app. */
function crateFile(name, file) {
    return join(dirname(metadata.packages.find(item => item.name === name).manifest_path), file)
}

function byName(a, b) {
    return a.title < b.title ? -1 : a.title > b.title ? 1 : 0
}

function run(command) {
    return execSync(command, { cwd: ROOT, encoding: 'utf8', maxBuffer: 1 << 28, stdio: ['ignore', 'pipe', 'inherit'] })
}
