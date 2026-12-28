<script lang="ts">
    interface Props {
        /** A message in which `**` stands around what matters most. */
        text: string
    }

    let { text }: Props = $props()

    // Every second part was between the marks
    const parts = $derived(text.split('**'))
</script>

{#each parts as part, index (index)}{#if index % 2 === 1}<strong>{part}</strong>{:else}{part}{/if}{/each}
