<script lang="ts">
    import ChevronRight from '@lucide/svelte/icons/chevron-right'
    import { m } from '$lib/paraglide/messages'
    import { tutorial } from '$lib/state/tutorial.svelte'
    import { setupPageOf } from '$lib/tutorial/setup'
    import { Collapsible } from '$lib/ui'
    import StatusLight from './StatusLight.svelte'
</script>

<!-- What the light shows decides where to go on, so those two rows are buttons -->
<div class="states">
    <button type="button" class="state" onclick={() => (tutorial.setupPage = setupPageOf('phone'))}>
        <StatusLight color="amber" pattern="pulse" />
        <span class="what">
            <span class="name">{m.setup_light_amber()}</span>
            <span class="meaning">{m.setup_light_amber_text()}</span>
        </span>
        <span class="next">{m.setup_phone()}<ChevronRight size="1em" aria-hidden="true" /></span>
    </button>

    <button type="button" class="state" onclick={() => (tutorial.setupPage = setupPageOf('find'))}>
        <StatusLight color="green" pattern="breathe" />
        <span class="what">
            <span class="name">{m.setup_light_green()}</span>
            <span class="meaning">{m.setup_light_green_text()}</span>
        </span>
        <span class="next">{m.setup_find()}<ChevronRight size="1em" aria-hidden="true" /></span>
    </button>

    <div class="state">
        <StatusLight color="blue" pattern="blink" />
        <span class="what">
            <span class="name">{m.setup_light_blue()}</span>
            <span class="meaning">{m.setup_light_blue_text()}</span>
        </span>
    </div>
</div>

<div class="more">
    <Collapsible>
        {#snippet title()}{m.setup_light_other()}{/snippet}

        <div class="others">
            <StatusLight color="purple" pattern="pulse" />
            <p>{m.setup_light_purple()}</p>

            <StatusLight color="red" pattern="blink" />
            <p>{m.setup_light_red()}</p>
        </div>
    </Collapsible>

    <Collapsible>
        {#snippet title()}{m.setup_light_change()}{/snippet}

        <p class="change">{m.setup_light_change_text()}</p>
    </Collapsible>
</div>

<style>
    .states {
        display: grid;
        gap: var(--s-2);
        max-width: 48rem;
    }

    .state {
        display: flex;
        align-items: center;
        gap: var(--s-5);
        padding: var(--s-4) var(--s-5);
        border: 0;
        border-radius: var(--r-panel);
        background: var(--dusk);
        text-align: left;
    }

    button.state:hover {
        background: var(--twilight);
    }

    .what {
        display: grid;
        flex: 1;
        gap: var(--s-1);
    }

    .name {
        font-weight: 500;
    }

    .meaning {
        color: var(--ink-dim);
    }

    .next {
        display: flex;
        align-items: center;
        gap: var(--s-1);
        color: var(--moon);
        white-space: nowrap;
    }

    .more {
        display: grid;
        gap: var(--s-2);
        max-width: 48rem;
        margin-top: var(--s-5);
    }

    .others {
        display: grid;
        grid-template-columns: auto minmax(0, 1fr);
        align-items: center;
        gap: var(--s-3) var(--s-4);
        padding-left: var(--s-6);
        color: var(--ink-dim);
    }

    .change {
        padding-left: var(--s-6);
        color: var(--ink-dim);
    }
</style>
