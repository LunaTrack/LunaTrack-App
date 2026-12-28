<script lang="ts">
    import { crossfade, reveal } from '$lib/motion'
    import { m } from '$lib/paraglide/messages'
    import { FONT_SCALE_RANGE } from '$lib/state/settings'
    import { settings } from '$lib/state/settings.svelte'
    import { NumberStepper, Segmented, Switch } from '$lib/ui'
    import PalettePicker from './PalettePicker.svelte'
    import SettingGroup from './SettingGroup.svelte'
    import SettingRow from './SettingRow.svelte'

    let saveError = $state<string | null>(null)
    let paletteError = $state<string | null>(null)

    // The setting is a multiplier; the stepper shows whole percent.
    const percent = $derived(Math.round(settings.value.fontScale * 100))

    // A stepper, not a slider: resizing the text under a dragged thumb moves the thumb away from the pointer.
    async function setPercent(value: number) {
        saveError = await settings.update({ fontScale: value / 100 })
    }

    async function setPalette(palette: string) {
        paletteError = await settings.update({ palette })
    }
</script>

<SettingGroup title={m.settings_group_display()}>
    <SettingRow label={m.settings_text_size()}>
        {#snippet children()}
            <NumberStepper
                value={percent}
                min={FONT_SCALE_RANGE.min * 100}
                max={FONT_SCALE_RANGE.max * 100}
                step={5}
                suffix="%"
                aria-label={m.settings_text_size()}
                decreaseLabel={m.settings_text_size_smaller()}
                increaseLabel={m.settings_text_size_larger()}
                onCommit={setPercent}
            />
        {/snippet}
    </SettingRow>

    <SettingRow label={m.settings_reduce_motion()}>
        {#snippet children({ labelId })}
            <Switch
                checked={settings.value.reduceMotion}
                aria-labelledby={labelId}
                onCheckedChange={async reduceMotion => (saveError = await settings.update({ reduceMotion }))}
            />
        {/snippet}
    </SettingRow>

    {#if saveError}
        <p class="error" role="alert" transition:reveal>{saveError}</p>
    {/if}
</SettingGroup>

<SettingGroup title={m.settings_group_palette()}>
    <PalettePicker
        value={settings.value.palette}
        aria-label={m.settings_group_palette()}
        onValueChange={palette => crossfade(() => void setPalette(palette))}
    />

    {#if paletteError}
        <p class="error" role="alert" transition:reveal>{paletteError}</p>
    {/if}
</SettingGroup>

<SettingGroup title={m.settings_group_language()}>
    <SettingRow label={m.settings_language()}>
        {#snippet children()}
            <Segmented
                bind:value={() => settings.value.locale, locale => crossfade(() => void settings.update({ locale }))}
                aria-label={m.settings_language()}
                options={[
                    { value: 'en', label: m.settings_language_en() },
                    { value: 'ko', label: m.settings_language_ko() }
                ]}
            />
        {/snippet}
    </SettingRow>
</SettingGroup>

<style>
    .error {
        color: var(--bad);
        font-size: var(--fs-sm);
    }
</style>
