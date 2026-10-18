<script lang="ts">
    import { tick } from 'svelte'
    import { client } from '$lib/state/client.svelte'

    let list: HTMLElement | undefined = $state()

    // Keep the newest line in view, but only when the user is already at the bottom.
    $effect(() => {
        void client.log.length

        const el = list
        if (!el) return

        const atBottom = el.scrollHeight - el.scrollTop - el.clientHeight < 24
        if (atBottom) tick().then(() => (el.scrollTop = el.scrollHeight))
    })
</script>

<section>
    <h2>Log</h2>

    <p>
        <button type="button" onclick={() => client.clearLog()}>Clear</button>
        {client.log.length} lines
    </p>

    <div bind:this={list} class="log">
        <table>
            <thead>
                <tr>
                    <th>Time</th>
                    <th>Level</th>
                    <th>Message</th>
                </tr>
            </thead>
            <tbody>
                {#each client.log as line, i (i)}
                    <tr>
                        <td>{new Date(line.tsUnixMs).toLocaleTimeString()}</td>
                        <td>{line.level}</td>
                        <td>{line.message}</td>
                    </tr>
                {/each}
            </tbody>
        </table>
    </div>
</section>

<style>
    .log {
        max-height: 20em;
        overflow-y: auto;
    }
</style>
