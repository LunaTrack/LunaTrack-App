import files from './included-files.json'

/** A file or library in the app that others made. The packages it is built from are in the installed `licenses/` folder. */
export interface IncludedFile {
    name: string
    license: string
    /** Where it comes from. */
    url: string
    /** The address of its licence text in the app. */
    text: string
    /** Whether it is installed as a DLL. Those bring licence files of their own, so scripts/gen_notices.mjs leaves them out. */
    dll?: boolean
}

export const INCLUDED_FILES: readonly IncludedFile[] = files

/** Read the licence of a file. */
export async function loadLicense({ name, text }: IncludedFile): Promise<string> {
    const response = await fetch(text)
    if (!response.ok) throw new Error(`the licence of ${name} answered with ${response.status}`)

    return response.text()
}
