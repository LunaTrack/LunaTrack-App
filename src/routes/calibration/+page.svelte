<script lang="ts">
    import Page from '$lib/components/shell/Page.svelte'
    import { m } from '$lib/paraglide/messages'
</script>

<Page>
    <p class="note">{m.calibration_placeholder()}</p>
</Page>

<style>
    .note {
        color: var(--ink-dim);
    }
</style>
