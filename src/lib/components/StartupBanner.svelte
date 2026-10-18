<script lang="ts">
    import { app } from '$lib/state/app.svelte'
</script>

{#if app.startupError}
    <section role="alert">
        <h2>The network client did not start</h2>
        <p>{app.startupError}</p>
        <p>Device commands are unavailable until the app is restarted.</p>
    </section>
{/if}
