<script lang="ts">
    interface Props {
        text: string
    }

    let { text }: Props = $props()
</script>

<!-- As it was written: its line breaks are part of it -->
<pre>{text}</pre>

<style>
    pre {
        margin: 0;
        padding: var(--s-4);
        border-radius: var(--r-control);
        background: var(--void);
        color: var(--ink);
        font-family: var(--font-code);
        font-size: var(--fs-xs);
        line-height: 1.5;
        white-space: pre-wrap;
        overflow-wrap: anywhere;
        user-select: text;
    }
</style>
