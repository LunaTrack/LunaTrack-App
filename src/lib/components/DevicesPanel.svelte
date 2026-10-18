<script lang="ts">
    import { connect, disconnect, forget, pair, probe, setAutoConnect } from '$lib/api/commands'
    import type { DeviceView } from '$lib/api/types'
    import { Action } from '$lib/state/action.svelte'
    import { client } from '$lib/state/client.svelte'

    const action = new Action()

    // The device whose inline pair form is open, and its key input.
    let pairingId = $state<string | null>(null)
    let key = $state('')

    function yesNo(value: boolean): string {
        return value ? 'yes' : 'no'
    }

    function lastSeen(device: DeviceView): string {
        return device.lastSeenUnixMs === null ? '-' : new Date(device.lastSeenUnixMs).toLocaleTimeString()
    }

    function openPair(device: DeviceView) {
        pairingId = device.deviceId
        key = ''
    }

    function cancelPair() {
        pairingId = null
        key = ''
    }

    async function submitPair(event: SubmitEvent) {
        event.preventDefault()
        if (pairingId === null) return

        const id = pairingId
        const secret = key

        // Clear the secret right away, whatever the outcome; the user retypes it on failure.
        key = ''

        const done = await action.run(async () => {
            await pair(id, secret)

            return true
        })
        if (done) pairingId = null
    }

    function onForget(device: DeviceView) {
        if (!confirm(`Forget ${device.name} (${device.deviceId})?`)) return

        action.run(() => forget(device.deviceId))
    }
</script>

<section>
    <h2>Devices</h2>

    <p>
        <button type="button" disabled={action.pending} onclick={() => action.run(probe)}>Probe</button>
        {#if action.pending}<span>Working...</span>{/if}
    </p>

    {#if action.error}
        <p role="alert">Error: {action.error}</p>
    {/if}

    {#if client.devices.length === 0}
        <p>No devices known. Probe to look for devices on the network.</p>
    {:else}
        <table>
            <thead>
                <tr>
                    <th>Name</th>
                    <th>Id</th>
                    <th>Address</th>
                    <th>Discovered</th>
                    <th>Active</th>
                    <th>Paired</th>
                    <th>Connected</th>
                    <th>Needs pairing</th>
                    <th>Auto-connect</th>
                    <th>Last seen</th>
                    <th>Actions</th>
                </tr>
            </thead>
            <tbody>
                {#each client.devices as device (device.deviceId)}
                    <tr>
                        <td>{device.name}</td>
                        <td><code>{device.deviceId}</code></td>
                        <td>{device.addr ?? '-'}</td>
                        <td>{yesNo(device.discovered)}</td>
                        <td>{yesNo(device.active)}</td>
                        <td>{yesNo(device.paired)}</td>
                        <td>{yesNo(device.connected)}</td>
                        <td>{yesNo(device.needsPairing)}</td>
                        <td>
                            <input
                                type="checkbox"
                                aria-label="Auto-connect {device.name}"
                                checked={device.autoConnect}
                                disabled={action.pending || !device.paired}
                                onchange={e => action.run(() => setAutoConnect(device.deviceId, e.currentTarget.checked))}
                            />
                        </td>
                        <td>{lastSeen(device)}</td>
                        <td>
                            <button
                                type="button"
                                disabled={action.pending || !device.discovered}
                                onclick={() => openPair(device)}
                            >
                                Pair
                            </button>
                            <button
                                type="button"
                                disabled={action.pending || !device.paired || device.connected}
                                onclick={() => action.run(() => connect(device.deviceId))}
                            >
                                Connect
                            </button>
                            <button
                                type="button"
                                disabled={action.pending || !device.connected}
                                onclick={() => action.run(disconnect)}
                            >
                                Disconnect
                            </button>
                            <button type="button" disabled={action.pending || !device.paired} onclick={() => onForget(device)}>
                                Forget
                            </button>
                        </td>
                    </tr>
                {/each}
            </tbody>
        </table>
    {/if}

    {#if pairingId !== null}
        <form onsubmit={submitPair}>
            <h3>Pair <code>{pairingId}</code></h3>
            <label>
                Device key (16 to 64 bytes)
                <input type="password" bind:value={key} autocomplete="off" required />
            </label>
            <button type="submit" disabled={action.pending || key.length === 0}>Pair</button>
            <button type="button" onclick={cancelPair}>Cancel</button>
        </form>
    {/if}
</section>
