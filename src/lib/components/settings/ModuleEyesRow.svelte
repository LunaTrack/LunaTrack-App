<script lang="ts">
    import { enableVrcftEyes, getVrcftModule } from '$lib/api/commands'
    import type { VrcftModule } from '$lib/api/types'
    import { reveal } from '$lib/motion'
    import { m } from '$lib/paraglide/messages'
    import { Action } from '$lib/state/action.svelte'
    import { Badge, Button } from '$lib/ui'
    import SettingBlock from './SettingBlock.svelte'
    import SettingRow from './SettingRow.svelte'

    interface Props {
        /** Whether eye data goes to the module, so that it matters here. */
        needed: boolean
    }

    let { needed }: Props = $props()

    const action = new Action()

    let module = $state.raw<VrcftModule | null>(null)

    // Turned on here. The row then stays until the page closes, since VRCFaceTracking still has to restart
    let turnedOn = $state(false)

    const off = $derived(module?.eyes === false)

    // Also when the window comes back, since the module may have been installed or changed meanwhile
    $effect(() => {
        if (needed) void refresh()
    })

    async function refresh() {
        try {
            module = await getVrcftModule()
        } catch (error) {
            console.warn('could not read the settings of the Babble module', error)
        }
    }

    async function turnOn() {
        const next = await action.run(enableVrcftEyes)
        if (!next) return

        module = next
        turnedOn = true
    }
</script>

<svelte:window onfocus={() => needed && refresh()} />

{#if needed && (off || turnedOn)}
    <div class="setting" transition:reveal>
        <SettingBlock>
            <SettingRow label={m.track_module_eyes()} hint={off ? m.track_module_eyes_off() : m.track_module_eyes_restart()}>
                {#snippet children({ labelId })}
                    {#if off}
                        <Button busy={action.pending} aria-describedby={labelId} onclick={turnOn}>
                            {m.track_module_eyes_enable()}
                        </Button>
                    {:else}
                        <Badge tone="ok">{m.track_module_eyes_on()}</Badge>
                    {/if}
                {/snippet}
            </SettingRow>

            {#if action.error}
                <p class="error" role="alert" transition:reveal>{action.error}</p>
            {/if}
        </SettingBlock>
    </div>
{/if}

<style>
    .error {
        color: var(--bad);
        font-size: var(--fs-sm);
        user-select: text;
    }
</style>
