<script lang="ts">
    import ConfigActions from '$lib/components/settings/ConfigActions.svelte'
    import { m } from '$lib/paraglide/messages'
    import type { DeviceForm } from './deviceForm'

    interface Props {
        form: DeviceForm
        disabled: boolean
    }

    let { form, disabled }: Props = $props()
</script>

<!-- Both form tabs end in this bar, which stays in view while a long form scrolls under it -->
<div class="bar">
    <ConfigActions
        store={form.store}
        draft={form.draft}
        applyConfirm={form.applyConfirm}
        apply={form.apply}
        applyLabel={m.config_save_settings()}
        unsaved={form.unsaved}
        {disabled}
    />
</div>

<style>
    .bar {
        position: sticky;
        bottom: var(--s-4);
        z-index: 1;
        margin-top: auto;
        padding: var(--s-4);
        border-radius: var(--r-panel);
        background: var(--twilight);
        box-shadow: var(--lift);
    }
</style>
