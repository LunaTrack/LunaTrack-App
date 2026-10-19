<script lang="ts">
    import { untrack } from 'svelte'
    import { debounce } from '$lib/debounce'
    import { m } from '$lib/paraglide/messages'
    import type { UiSettings } from '$lib/api/types'
    import { FONT_SCALE_RANGE } from '$lib/state/settings'
    import { settings } from '$lib/state/settings.svelte'
    import { Segmented, Slider, Switch } from '$lib/ui'
    import SettingGroup from './SettingGroup.svelte'
    import SettingRow from './SettingRow.svelte'

    /** Quiet time while dragging before the choice is written to disk. */
    const SAVE_DELAY_MS = 200

    // The slider works in whole percent; the setting is a multiplier.
    let percent = $state(Math.round(settings.value.fontScale * 100))

    let saveError = $state<string | null>(null)

    const save = debounce(async (patch: Partial<UiSettings>) => {
        saveError = await settings.update(patch)
    }, SAVE_DELAY_MS)

    // The text resizes while the slider moves, but the disk only sees where it stopped.
    $effect(() => {
        const fontScale = percent / 100
        if (fontScale === untrack(() => settings.value.fontScale)) return

        settings.preview({ fontScale })
        save({ fontScale })
    })

    // Leaving the page mid-drag must not lose the last value.
    $effect(() => () => save.flush())
</script>

<SettingGroup title={m.settings_group_display()}>
    <SettingRow label={m.settings_text_size()} hint={m.settings_text_size_hint()}>
        {#snippet children()}
            <div class="slider">
                <Slider
                    bind:value={() => percent, v => (percent = Array.isArray(v) ? v[0] : v)}
                    min={FONT_SCALE_RANGE.min * 100}
                    max={FONT_SCALE_RANGE.max * 100}
                    step={5}
                    format={value => `${value}%`}
                    aria-label={m.settings_text_size()}
                />
            </div>

            <span class="num value" aria-hidden="true">{percent}%</span>
        {/snippet}
    </SettingRow>

    <SettingRow label={m.settings_reduce_motion()} hint={m.settings_reduce_motion_hint()}>
        {#snippet children({ labelId })}
            <Switch
                checked={settings.value.reduceMotion}
                aria-labelledby={labelId}
                onCheckedChange={async reduceMotion => (saveError = await settings.update({ reduceMotion }))}
            />
        {/snippet}
    </SettingRow>

    {#if saveError}
        <p class="error" role="alert">{saveError}</p>
    {/if}
</SettingGroup>

<SettingGroup title={m.settings_group_language()}>
    <SettingRow label={m.settings_language()} hint={m.settings_language_hint()}>
        {#snippet children()}
            <Segmented
                bind:value={() => settings.value.locale, locale => void settings.update({ locale })}
                aria-label={m.settings_language()}
                options={[
                    { value: 'en', label: m.settings_language_en() },
                    { value: 'ko', label: m.settings_language_ko(), disabled: true }
                ]}
            />
        {/snippet}
    </SettingRow>
</SettingGroup>

<style>
    .slider {
        width: 12rem;
    }

    .value {
        min-width: 3.2ch;
        text-align: right;
    }

    .error {
        color: var(--bad);
        font-size: var(--fs-sm);
    }
</style>
