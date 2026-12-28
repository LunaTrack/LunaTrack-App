<script lang="ts">
    import BookOpen from '@lucide/svelte/icons/book-open'
    import type { ComponentProps } from 'svelte'
    import type { GuideId } from '$lib/guides'
    import { m } from '$lib/paraglide/messages'
    import { guide } from '$lib/state/guide.svelte'
    import { Button } from '$lib/ui'

    interface Props extends Omit<ComponentProps<typeof Button>, 'icon' | 'children' | 'onclick'> {
        /** The guide it opens. */
        id: GuideId
    }

    let { id, variant = 'quiet', ...rest }: Props = $props()

    const label = $derived({ safety: m.first_full, models: m.guide_models, vrcft: m.guide_vrcft }[id]())
</script>

<Button {variant} onclick={() => guide.open(id)} {...rest}>
    {#snippet icon()}
        <BookOpen size="1.1em" aria-hidden="true" />
    {/snippet}

    {label}
</Button>
