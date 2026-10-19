// The locale comes from the UI settings (see src/lib/i18n.ts), never from a URL or cookie,
// so the only strategies are the custom one and the base locale as fallback.
export default {
    outdir: './src/lib/paraglide',
    strategy: ['custom-uiSettings', 'baseLocale'],
    emitTsDeclarations: true
}
