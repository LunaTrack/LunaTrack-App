<script lang="ts">
    import { setSimFaults, startEmbeddedSim, stopEmbeddedSim } from '$lib/api/commands'
    import { NO_FAULTS, type SimFaults, type SimStarted } from '$lib/api/types'
    import { Action } from '$lib/state/action.svelte'
    import { app } from '$lib/state/app.svelte'

    const action = new Action()

    let keyInput = $state('')
    let started = $state<SimStarted | null>(null)
    let copied = $state(false)
    // The form edits a complete copy, so the inputs always bind to defined values.
    let faults = $state<Required<SimFaults>>({ ...NO_FAULTS })

    const rateFields: { field: Exclude<keyof SimFaults, 'silent'>; label: string }[] = [
        { field: 'dropRate', label: 'Drop rate' },
        { field: 'duplicateRate', label: 'Duplicate rate' },
        { field: 'reorderRate', label: 'Reorder rate' },
        { field: 'crcCorruptRate', label: 'CRC corrupt rate' },
        { field: 'bitFlipRate', label: 'Bit flip rate' },
        { field: 'dropControlReplyRate', label: 'Drop control reply rate' }
    ]

    async function onStart() {
        const result = await action.run(() => startEmbeddedSim(keyInput.trim() === '' ? null : keyInput))
        if (result) {
            started = result
            copied = false
        }
    }

    async function onStop() {
        const done = await action.run(async () => {
            await stopEmbeddedSim()

            return true
        })
        if (done) started = null
    }

    async function copyKey() {
        if (!started) return

        try {
            await navigator.clipboard.writeText(started.key)
            copied = true
        } catch {
            action.error = 'Could not copy to the clipboard'
        }
    }
</script>

{#if app.buildInfo?.embeddedSim}
    <section>
        <h2>Embedded simulator</h2>

        <p>
            <label>
                Key (optional, empty generates one)
                <input type="text" bind:value={keyInput} autocomplete="off" />
            </label>
            <button type="button" disabled={action.pending} onclick={onStart}>Start sim</button>
            <button type="button" disabled={action.pending} onclick={onStop}>Stop sim</button>
            {#if action.pending}<span>Working...</span>{/if}
        </p>

        {#if action.error}
            <p role="alert">Error: {action.error}</p>
        {/if}

        {#if started}
            <p>
                Key: <code>{started.key}</code>
                <button type="button" onclick={copyKey}>Copy</button>
                {#if copied}<span>Copied</span>{/if}
            </p>
            <p>Control address: <code>{started.controlAddr}</code></p>
        {/if}

        <form
            onsubmit={e => {
                e.preventDefault()
                action.run(() => setSimFaults({ ...faults }))
            }}
        >
            <h3>Faults</h3>
            {#each rateFields as { field, label } (field)}
                <p>
                    <label>
                        {label} (0 to 1)
                        <input type="number" min="0" max="1" step="0.01" bind:value={faults[field]} />
                    </label>
                </p>
            {/each}
            <p>
                <label>
                    <input type="checkbox" bind:checked={faults.silent} />
                    Silent (ignore all control packets)
                </label>
            </p>
            <button type="submit" disabled={action.pending}>Apply</button>
        </form>
    </section>
{/if}
