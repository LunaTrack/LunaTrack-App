<script lang="ts">
    import { untrack } from 'svelte'
    import { enterSetup, getDeviceInfo } from '$lib/api/commands'
    import type { DeviceInfoView } from '$lib/api/types'
    import { m } from '$lib/paraglide/messages'
    import { Action } from '$lib/state/action.svelte'
    import { bandWatch } from '$lib/state/bandWatch.svelte'
    import { client } from '$lib/state/client.svelte'
    import { captureOf, TARGET_GLOBAL, TARGET_STRING } from '$lib/state/config'
    import { config, ConfigDraft } from '$lib/state/config.svelte'
    import { encryption } from '$lib/state/encryption.svelte'
    import { settings } from '$lib/state/settings.svelte'
    import { update } from '$lib/state/update.svelte'
    import { Button, ConfirmButton } from '$lib/ui'
    import ConfigActions from './ConfigActions.svelte'
    import DeviceInfoGroup from './DeviceInfoGroup.svelte'
    import EncryptionGroup from './EncryptionGroup.svelte'
    import { DP, paramsOf } from './params'
    import ParamRows from './ParamRows.svelte'
    import SettingGroup from './SettingGroup.svelte'
    import SettingRow from './SettingRow.svelte'
    import UpdateGroup from './UpdateGroup.svelte'

    const store = config.device
    const draft = new ConfigDraft(store)
    const setup = new Action()
    const infoLoad = new Action()

    let info = $state.raw<DeviceInfoView | null>(null)

    const capture = $derived(captureOf(client.session))
    const connected = $derived(capture !== null)
    const ordinary = paramsOf('device', 'device', 'apply', false)
    const developer = paramsOf('device', 'device', 'apply', true)

    const target = (param: number) => (param === DP.DEVICE_NAME ? TARGET_STRING : TARGET_GLOBAL)

    // Changing the band drops the connection, so it is worth a second click.
    const applyConfirm = $derived(draft.edited(DP.WIFI_BAND, TARGET_GLOBAL) ? m.config_wifi_band_confirm() : null)

    /** The name of a `WIFI_BAND` value. */
    function bandName(band: number): string {
        return band === 0 ? '5 GHz' : band === 1 ? '2.4 GHz' : m.config_wifi_band_both()
    }

    /** Apply, and follow a band change, which is only over once the device answers again. */
    async function apply() {
        const to = draft.edited(DP.WIFI_BAND, TARGET_GLOBAL) ? draft.numeric(DP.WIFI_BAND, TARGET_GLOBAL) : null
        const from = store.numeric(DP.WIFI_BAND, TARGET_GLOBAL)

        const failure = await draft.apply()

        if (failure === null && to !== null) void bandWatch.begin(from, to)

        return failure
    }

    // A request asked for while another runs goes out after it, since the answer on its way may be too old.
    let loadAgain = false

    async function loadInfo() {
        if (infoLoad.pending) {
            loadAgain = true

            return
        }

        info = (await infoLoad.run(getDeviceInfo)) ?? info

        if (loadAgain) {
            loadAgain = false
            void loadInfo()
        }
    }

    // Each connection may be to another device or another image, and so is each new update phase.
    const phaseKind = $derived(update.phase?.kind)

    $effect(() => {
        void phaseKind

        // Untracked: what the load itself changes must not start the next one.
        if (connected) untrack(() => void loadInfo())
    })

    // Each connection ends what the last policy change had to say. Untracked: its result arrives while connected.
    const deviceId = $derived(client.session?.deviceId)

    $effect(() => {
        void deviceId

        if (connected) untrack(() => encryption.clear())
    })

    // Connecting while this page is open must load the values too.
    $effect(() => {
        if (connected) return store.acquire()
    })
</script>

{#if bandWatch.change !== null}
    {@const change = bandWatch.change}
    <div class="band" class:bad={change.phase === 'reverted' || change.phase === 'unknown'} role="status">
        {#if change.phase === 'waiting'}
            {m.config_band_waiting({ band: bandName(change.to) })}
        {:else if change.phase === 'switched'}
            {m.config_band_switched({ band: bandName(change.to) })}
        {:else if change.phase === 'reverted'}
            {m.config_band_reverted({ band: bandName(change.to), previous: bandName(change.from) })}
        {:else}
            {m.config_band_unknown({ band: bandName(change.to) })}
        {/if}

        {#if change.phase !== 'waiting'}
            <Button variant="quiet" size="sm" onclick={() => bandWatch.clear()}>{m.config_band_dismiss()}</Button>
        {/if}
    </div>
{/if}

<!-- An update goes through a restart, which must not hide how it is doing -->
{#if connected || update.phase !== null}
    <UpdateGroup {info} />
{/if}

{#if connected}
    <DeviceInfoGroup {info} load={infoLoad} refresh={loadInfo} />

    <SettingGroup title={m.config_device_group()}>
        <ParamRows
            domain="device"
            {store}
            params={ordinary}
            {target}
            read={(param, id) => draft.value(param, id)}
            write={(param, id, value) => draft.edit(param, id, value)}
            disabled={draft.pending}
            {capture}
        />
    </SettingGroup>

    <SettingGroup title={m.config_network_group()}>
        <SettingRow label={m.config_enter_setup()} hint={m.config_enter_setup_hint()}>
            {#snippet children()}
                <ConfirmButton
                    label={m.config_enter_setup()}
                    confirmLabel={m.config_enter_setup_confirm()}
                    disabled={setup.pending || update.active}
                    onConfirm={() => setup.run(enterSetup)}
                />
            {/snippet}
        </SettingRow>

        {#if setup.error}
            <p class="error" role="alert">{setup.error}</p>
        {/if}
    </SettingGroup>

    <EncryptionGroup />

    {#if settings.value.developerMode}
        <SettingGroup title={m.config_group_developer()}>
            <ParamRows
                domain="device"
                {store}
                params={developer}
                {target}
                read={(param, id) => draft.value(param, id)}
                write={(param, id, value) => draft.edit(param, id, value)}
                disabled={draft.pending}
                {capture}
            />
        </SettingGroup>
    {/if}

    <ConfigActions
        {store}
        {draft}
        saveKeys={[]}
        saveHint={m.config_save_device_hint()}
        {applyConfirm}
        {apply}
        floating
        disabled={update.active}
    />
{:else}
    <SettingGroup title={m.config_device_group()}>
        <p class="note">{m.config_device_not_connected()}</p>

        {#if encryption.failure !== null}
            <p class="error" role="alert">{encryption.failure}</p>
        {:else if encryption.reconnectFailure !== null}
            <p class="error" role="alert">{m.encryption_reconnect_failed({ error: encryption.reconnectFailure })}</p>
        {/if}
    </SettingGroup>
{/if}

<style>
    .note {
        color: var(--ink-dim);
        font-size: var(--fs-sm);
    }

    .band {
        display: flex;
        align-items: center;
        justify-content: space-between;
        gap: var(--s-3);
        padding: var(--s-3) var(--s-4);
        border-radius: var(--r-control);
        background: var(--twilight);
        font-size: var(--fs-sm);

        &.bad {
            color: var(--warn);
        }
    }

    .error {
        color: var(--bad);
        font-size: var(--fs-sm);
    }
</style>
