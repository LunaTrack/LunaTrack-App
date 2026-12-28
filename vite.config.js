import { defineConfig } from 'vitest/config'
import { sveltekit } from '@sveltejs/kit/vite'
import { paraglideVitePlugin } from '@inlang/paraglide-js'
// @ts-expect-error type error without @types/node package
import process from 'node:process'
const host = process.env.TAURI_DEV_HOST

// https://vite.dev/config/
export default defineConfig(() => ({
    plugins: [
        sveltekit(),
        // Compiles messages/*.json into src/lib/paraglide on every build, dev run and test run
        paraglideVitePlugin({ project: './project.inlang' })
    ],

    test: {
        include: ['src/**/*.test.ts']
    },

    // SvelteKit gives the dependency scan no entry points, so without these every
    // package import is found only as the page loads, and each find re-bundles and
    // reloads the page.
    optimizeDeps: {
        entries: ['src/**/*.{svelte,ts}', '!src/**/*.test.ts', '!src/lib/paraglide/**']
    },

    // Vite options tailored for Tauri development and only applied in `tauri dev` or `tauri build`
    //
    // 1. prevent Vite from obscuring rust errors
    clearScreen: false,
    // 2. tauri expects a fixed port, fail if that port is not available
    server: {
        port: 1420,
        strictPort: true,
        // The app shows these files of the repository root as they are, and the dev server only serves what is listed
        fs: { allow: ['LICENSE', 'SAFETY.md', 'SAFETY.ko.md', 'docs/guide'] },
        host: host || '127.0.0.1',
        hmr: host
            ? {
                  protocol: 'ws',
                  host,
                  port: 1421
              }
            : undefined,
        watch: {
            // 3. tell Vite to ignore watching `src-tauri`, the other Rust crates and the
            //    workspace `target/` (tens of GB); crawling it stalls the dev server
            ignored: ['**/src-tauri/**', '**/crates/**', '**/target/**']
        }
    }
}))
