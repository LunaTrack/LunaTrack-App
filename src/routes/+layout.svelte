<script lang="ts">
    import '../app.css'
    import { getCurrentWindow } from '@tauri-apps/api/window'
    import { onMount } from 'svelte'
    import { settings } from '$lib/state/settings.svelte'

    let { children } = $props()

    onMount(async () => {
        // Apply the stored look before showing the window so it never flashes the defaults.
        await settings.load()

        // The window starts hidden; the backend shows it anyway after a few seconds if this fails.
        await getCurrentWindow().show()
    })
</script>

{@render children()}
