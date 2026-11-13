<script lang="ts">
    import { m } from '$lib/paraglide/messages'
    import type { StreamStatsView } from '$lib/api/types'
    import { client } from '$lib/state/client.svelte'
    import SettingBlock from './SettingBlock.svelte'
    import SettingGroup from './SettingGroup.svelte'

    const stats = $derived(client.stats)

    // One row per figure and one column per camera reads better than twelve narrow columns.
    const rows: { label: () => string; value: (s: StreamStatsView) => string }[] = [
        { label: () => m.stats_records(), value: s => s.recordsPerS.toFixed(1) },
        { label: () => m.stats_decode_fps(), value: s => s.decodeFps.toFixed(1) },
        { label: () => m.stats_decoded(), value: s => String(s.framesDecoded) },
        { label: () => m.stats_discarded(), value: s => String(s.framesDiscarded) },
        { label: () => m.stats_window_decoded(), value: s => String(s.windowDecoded) },
        { label: () => m.stats_window_discarded(), value: s => String(s.windowDiscarded) },
        { label: () => m.stats_forwarded(), value: s => String(s.framesForwarded) },
        { label: () => m.stats_superseded(), value: s => String(s.framesSuperseded) },
        { label: () => m.stats_chunks_lost(), value: s => String(s.chunksLost) },
        { label: () => m.stats_duplicates(), value: s => String(s.duplicates) },
        { label: () => m.stats_stale(), value: s => String(s.stale) }
    ]
</script>

<SettingGroup title={m.stats_heading()}>
    {#if stats}
        <SettingBlock>
            <table>
                <thead>
                    <tr>
                        <th></th>
                        {#each stats.streams as s (s.stream)}
                            <th scope="col">{m.stats_camera({ number: s.stream + 1 })}</th>
                        {/each}
                    </tr>
                </thead>

                <tbody>
                    {#each rows as row, index (index)}
                        <tr>
                            <th scope="row">{row.label()}</th>

                            {#each stats.streams as s (s.stream)}
                                <td class="num">{row.value(s)}</td>
                            {/each}
                        </tr>
                    {/each}
                </tbody>
            </table>
        </SettingBlock>

        <SettingBlock>
            <dl>
                <dt>{m.stats_ping()}</dt>
                <dd class="num">
                    {stats.control.pingRttMs === null ? '-' : m.stats_ping_value({ ms: stats.control.pingRttMs.toFixed(1) })}
                </dd>

                <dt>{m.stats_restarts()}</dt>
                <dd class="num">{stats.control.restarts}</dd>

                <dt>{m.stats_last_restart()}</dt>
                <dd>{stats.control.lastRestartReason ?? '-'}</dd>

                <dt>{m.stats_bad_datagrams()}</dt>
                <dd class="num">{stats.badDatagrams}</dd>

                <dt>{m.stats_foreign_datagrams()}</dt>
                <dd class="num">{stats.foreignDatagrams}</dd>
            </dl>
        </SettingBlock>
    {:else}
        <SettingBlock>
            <p class="none">{m.stats_none()}</p>
        </SettingBlock>
    {/if}
</SettingGroup>

<style>
    table {
        width: 100%;
        border-collapse: collapse;
        font-size: var(--fs-sm);
    }

    th,
    td {
        padding: var(--s-1) 0;
        font-weight: 400;
        text-align: right;
    }

    thead th {
        color: var(--ink-faint);
        font-size: var(--fs-xs);
    }

    tbody th {
        color: var(--ink-dim);
        text-align: left;
    }

    dl {
        display: grid;
        grid-template-columns: max-content minmax(0, 1fr);
        gap: var(--s-1) var(--s-6);
        margin: 0;
        font-size: var(--fs-sm);
    }

    dt {
        color: var(--ink-dim);
    }

    dd {
        margin: 0;
    }

    .none {
        color: var(--ink-dim);
    }
</style>
