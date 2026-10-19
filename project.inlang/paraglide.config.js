// The locale comes from the UI settings (see src/lib/i18n.ts), never from a URL or cookie,
// so the only strategies are the custom one and the base locale as fallback.
export default {
    outdir: './src/lib/paraglide',
    strategy: ['custom-uiSettings', 'baseLocale'],
    // The Vite plugin defaults to locale-modules in dev while the CLI (pnpm check) writes message-modules;
    // both share the outdir, so mixing them left the dev server importing files the CLI had removed.
    outputStructure: 'message-modules',
    emitTsDeclarations: true
}
