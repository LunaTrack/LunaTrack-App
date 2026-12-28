<script lang="ts">
    import ArrowLeft from '@lucide/svelte/icons/arrow-left'
    import { tick } from 'svelte'
    import { INCLUDED_FILES, loadLicense, type IncludedFile } from '$lib/notices'
    import { m } from '$lib/paraglide/messages'
    import { Button, Dialog } from '$lib/ui'
    import LicenseText from './LicenseText.svelte'

    interface Props {
        open: boolean
    }

    let { open = $bindable() }: Props = $props()

    // The one being read with its licence, and the row it was opened from, which takes the focus back
    let shown = $state.raw<IncludedFile | null>(null)
    let text = $state<string | null>(null)
    let row: HTMLElement | null = null
    let reader = $state<HTMLElement>()

    // Each time it opens, it starts with the list
    $effect.pre(() => {
        if (open) shown = null
    })

    async function read(file: IncludedFile, button: HTMLElement) {
        // Before it is shown, so that the dialog doesn't open an empty page first
        text = await loadLicense(file).catch(() => null)
        row = button
        shown = file

        await tick()
        reader?.focus()
    }

    async function back() {
        shown = null

        await tick()
        row?.focus()
    }
</script>

<Dialog bind:open title={shown ? shown.name : m.notices_title()} wide>
    <div class="notices">
        <!-- It stays while a licence is over it, which keeps the dialog at one size -->
        <div class="list" class:covered={shown} inert={shown !== null}>
            <ul>
                {#each INCLUDED_FILES as file (file.name)}
                    <li>
                        <button type="button" onclick={event => read(file, event.currentTarget)}>
                            <span class="name">{file.name}</span>
                            <span class="license">{file.license}</span>
                        </button>
                    </li>
                {/each}
            </ul>

            <p class="rest">{m.notices_rest()}</p>
        </div>

        {#if shown}
            <!-- svelte-ignore a11y_no_noninteractive_tabindex: the focus makes the arrow keys scroll the text -->
            <div class="reader" tabindex="0" role="region" aria-label={shown.name} bind:this={reader}>
                <p class="source">{shown.license}<br />{shown.url}</p>

                {#if text === null}
                    <p>{m.notices_failed()}</p>
                {:else}
                    <LicenseText {text} />
                {/if}
            </div>
        {/if}
    </div>

    {#snippet actions()}
        {#if shown}
            <div class="back">
                <Button variant="quiet" onclick={back}>
                    {#snippet icon()}
                        <ArrowLeft size="1.1em" aria-hidden="true" />
                    {/snippet}

                    {m.notices_back()}
                </Button>
            </div>
        {/if}

        <Button onclick={() => (open = false)}>{m.dialog_close()}</Button>
    {/snippet}
</Dialog>

<style>
    .notices {
        display: grid;
    }

    .list,
    .reader {
        grid-area: 1 / 1;
        min-width: 0;
    }

    .list.covered {
        visibility: hidden;
    }

    ul {
        margin: 0;
        padding: 0;
        list-style: none;
    }

    li button {
        display: flex;
        align-items: baseline;
        gap: var(--s-2);
        width: 100%;
        padding: var(--s-2) var(--s-3);
        border: 0;
        border-radius: var(--r-control);
        background: none;
        color: var(--ink);
        text-align: left;

        &:hover {
            background: var(--twilight);
        }
    }

    .name {
        overflow-wrap: anywhere;
    }

    .license {
        margin-left: auto;
        color: var(--ink-faint);
        font-size: var(--fs-sm);
        text-align: right;
    }

    .rest {
        margin: var(--s-4) 0 0;
        padding: 0 var(--s-3);
        color: var(--ink-faint);
        font-size: var(--fs-sm);
    }

    /* As high as the list, whatever is in it */
    .reader {
        contain: size;
        display: grid;
        grid-template-columns: minmax(0, 1fr);
        align-content: start;
        gap: var(--s-3);
        padding-right: var(--s-2);
        overflow-y: auto;

        &:focus-visible {
            outline-offset: -2px;
        }
    }

    .source {
        overflow-wrap: anywhere;
        user-select: text;
    }

    .back {
        margin-right: auto;
    }
</style>
