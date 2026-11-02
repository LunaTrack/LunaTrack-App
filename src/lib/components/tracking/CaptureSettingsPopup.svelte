<script lang="ts">
    import ConfigActions from '$lib/components/settings/ConfigActions.svelte'
    import { paramsOf } from '$lib/components/settings/params'
    import ParamRows from '$lib/components/settings/ParamRows.svelte'
    import { m } from '$lib/paraglide/messages'
    import { client } from '$lib/state/client.svelte'
    import { captureOf, PARAM_WILDCARD, TARGET_GLOBAL } from '$lib/state/config'
    import { config, ConfigDraft } from '$lib/state/config.svelte'
    import { settings } from '$lib/state/settings.svelte'
    import { Dialog } from '$lib/ui'

    let { open = $bindable() }: { open: boolean } = $props()

    const store = config.capture
    const draft = new ConfigDraft(store)

    const capture = $derived(captureOf(client.session))
    const params = $derived([
        ...paramsOf('capture', 'capture', 'apply', false),
        ...(settings.value.developerMode ? paramsOf('capture', 'capture', 'apply', true) : [])
    ])

    $effect(() => store.acquire())
</script>

<Dialog wide bind:open title={m.config_capture_title()}>
    <div class="form">
        <ParamRows
            domain="capture"
            {store}
            {params}
            target={() => TARGET_GLOBAL}
            read={(param, target) => draft.value(param, target)}
            write={(param, target, value) => draft.edit(param, target, value)}
            disabled={draft.pending}
            {capture}
        />

        <ConfigActions
            {store}
            {draft}
            saveKeys={[{ param: PARAM_WILDCARD, target: TARGET_GLOBAL }]}
            saveHint={m.config_save_global_hint()}
        />
    </div>
</Dialog>

<style>
    .form {
        display: grid;
        gap: var(--s-4);
        color: var(--ink);
    }
</style>
