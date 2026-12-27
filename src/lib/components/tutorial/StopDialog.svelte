<script lang="ts">
    import { m } from '$lib/paraglide/messages'
    import { tutorial } from '$lib/state/tutorial.svelte'
    import { Button, Dialog } from '$lib/ui'
</script>

<!-- Closing it any other way than Skip goes on with the tutorial -->
<Dialog bind:open={tutorial.asking} title={m.tutorial_stop_title()}>
    <p>{m.tutorial_stop_body()}</p>

    {#snippet actions()}
        <Button onclick={() => (tutorial.asking = false)}>{m.common_cancel()}</Button>
        <Button variant="primary" onclick={() => tutorial.stop()}>{m.tutorial_stop_confirm()}</Button>
    {/snippet}
</Dialog>
