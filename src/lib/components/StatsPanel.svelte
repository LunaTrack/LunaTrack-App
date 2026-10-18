<script lang="ts">
    import { client } from '$lib/state/client.svelte'

    const stats = $derived(client.stats)
</script>

<section>
    <h2>Statistics</h2>

    {#if stats}
        <table>
            <thead>
                <tr>
                    <th>Stream</th>
                    <th>Records/s</th>
                    <th>Chunks lost</th>
                    <th>Duplicates</th>
                    <th>Stale</th>
                    <th>Decoded</th>
                    <th>Discarded</th>
                    <th>Window decoded</th>
                    <th>Window discarded</th>
                    <th>Decode fps</th>
                    <th>Forwarded</th>
                    <th>Superseded</th>
                </tr>
            </thead>
            <tbody>
                {#each stats.streams as s (s.stream)}
                    <tr>
                        <td>{s.stream}</td>
                        <td>{s.recordsPerS.toFixed(1)}</td>
                        <td>{s.chunksLost}</td>
                        <td>{s.duplicates}</td>
                        <td>{s.stale}</td>
                        <td>{s.framesDecoded}</td>
                        <td>{s.framesDiscarded}</td>
                        <td>{s.windowDecoded}</td>
                        <td>{s.windowDiscarded}</td>
                        <td>{s.decodeFps.toFixed(1)}</td>
                        <td>{s.framesForwarded}</td>
                        <td>{s.framesSuperseded}</td>
                    </tr>
                {/each}
            </tbody>
        </table>

        <h3>Control</h3>
        <dl>
            <dt>Ping RTT</dt>
            <dd>{stats.control.pingRttMs === null ? '-' : `${stats.control.pingRttMs.toFixed(1)} ms`}</dd>
            <dt>Restarts</dt>
            <dd>{stats.control.restarts}</dd>
            <dt>Last restart reason</dt>
            <dd>{stats.control.lastRestartReason ?? '-'}</dd>
            <dt>Bad datagrams</dt>
            <dd>{stats.badDatagrams}</dd>
            <dt>Foreign datagrams</dt>
            <dd>{stats.foreignDatagrams}</dd>
        </dl>
    {:else}
        <p>No statistics yet.</p>
    {/if}
</section>
