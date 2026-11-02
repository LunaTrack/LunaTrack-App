<script lang="ts">
    import { m } from '$lib/paraglide/messages'
    import { client } from '$lib/state/client.svelte'
    import { cameraWarning, leftOutLabel } from '$lib/state/status'
    import { Badge } from '$lib/ui'
    import CameraView from './CameraView.svelte'

    interface Props {
        /** Camera 0 to 2. */
        stream: number
        title: string
    }

    let { stream, title }: Props = $props()

    const stats = $derived(client.stats?.streams[stream] ?? null)
    const warning = $derived(cameraWarning(stats, client.session))
</script>

<section class="card">
    <header>
        <h2>{title}</h2>

        {#if warning !== null}
            <Badge tone="warn">{leftOutLabel(warning)}</Badge>
        {/if}
    </header>

    <CameraView {stream} label={title} />

    <dl>
        <dt>{m.tracking_stat_decoded_fps()}</dt>
        <dd class="num">{stats?.decodeFps.toFixed(1) ?? '-'}</dd>

        <dt>{m.tracking_stat_records()}</dt>
        <dd class="num">{stats?.recordsPerS.toFixed(0) ?? '-'}</dd>

        <dt>{m.tracking_stat_lost_chunks()}</dt>
        <dd class="num">{stats?.chunksLost ?? '-'}</dd>

        <dt>{m.tracking_stat_discarded()}</dt>
        <dd class="num">{stats?.framesDiscarded ?? '-'}</dd>
    </dl>

    <!-- Per-camera settings, such as exposure, will go here once the device supports them -->
</section>

<style>
    .card {
        display: grid;
        align-content: start;
        gap: var(--s-3);
        padding: var(--s-4);
        border-radius: var(--r-panel);
        background: var(--dusk);
    }

    header {
        display: flex;
        align-items: center;
        justify-content: space-between;
        /* At large text sizes the warning drops below the title instead of squeezing it */
        flex-wrap: wrap;
        gap: var(--s-1) var(--s-3);
    }

    h2 {
        font-size: var(--fs-xl);
        white-space: nowrap;
    }

    dl {
        display: grid;
        grid-template-columns: 1fr auto;
        gap: var(--s-1) var(--s-4);
        margin: 0;
        font-size: var(--fs-sm);
    }

    dt {
        color: var(--ink-dim);
    }

    dd {
        margin: 0;
        text-align: right;
    }
</style>
