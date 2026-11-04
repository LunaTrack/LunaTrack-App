<script lang="ts">
    import TriangleAlert from '@lucide/svelte/icons/triangle-alert'
    import { readConfig, setConfig, toConfigError } from '$lib/api/commands'
    import { m } from '$lib/paraglide/messages'
    import { packRawReg, rawRegValue } from '$lib/state/config'
    import { Button, Segmented, TextInput } from '$lib/ui'
    import { CP } from './params'

    let { camera, disabled = false }: { camera: number; disabled?: boolean } = $props()

    let page = $state('0')
    let register = $state('')
    let value = $state('')
    let busy = $state(false)
    let result = $state<string | null>(null)
    let error = $state<string | null>(null)
    let denied = $state(false)

    /** A hexadecimal byte, or null if the text is not one. */
    function byte(text: string): number | null {
        const parsed = /^[0-9a-f]{1,2}$/i.test(text.trim()) ? parseInt(text, 16) : null

        return parsed
    }

    const registerByte = $derived(byte(register))
    const valueByte = $derived(byte(value))

    function hex(number: number): string {
        return `0x${number.toString(16).toUpperCase().padStart(2, '0')}`
    }

    /** One access; the device needs `DEBUG_ENABLE` for either direction. */
    async function access(op: () => Promise<{ value: unknown }[]>, describe: (value: number) => string) {
        busy = true
        error = null
        denied = false
        result = null

        try {
            const [reply] = await op()
            result = describe(rawRegValue(Number(reply?.value)))
        } catch (reason) {
            const failure = toConfigError(reason)

            if (failure.reason === 'DENIED') denied = true
            else error = failure.text
        } finally {
            busy = false
        }
    }

    function read() {
        if (registerByte === null) return

        const packed = packRawReg({ page: Number(page), register: registerByte, value: 0 })

        void access(
            () => readConfig('capture', [{ param: CP.RAW_REG, target: camera, value: packed }]),
            read => m.config_raw_read_result({ value: hex(read) })
        )
    }

    function write() {
        if (registerByte === null || valueByte === null) return

        const packed = packRawReg({ page: Number(page), register: registerByte, value: valueByte })

        void access(
            () => setConfig('capture', [{ param: CP.RAW_REG, target: camera, value: packed }]),
            written => m.config_raw_write_result({ value: hex(written) })
        )
    }
</script>

<div class="form">
    <p class="title">
        <TriangleAlert size="1em" aria-hidden="true" />
        {m.config_raw_reg()}
    </p>

    <div class="fields">
        <div class="page">
            <Segmented
                bind:value={page}
                {disabled}
                aria-label={m.config_raw_page()}
                options={[
                    { value: '0', label: m.config_raw_page_n({ page: 0 }) },
                    { value: '1', label: m.config_raw_page_n({ page: 1 }) }
                ]}
            />
        </div>

        <TextInput bind:value={register} {disabled} placeholder={m.config_raw_register()} aria-label={m.config_raw_register()} />

        <TextInput bind:value {disabled} placeholder={m.config_raw_value()} aria-label={m.config_raw_value()} />

        <Button variant="secondary" disabled={disabled || busy || registerByte === null} onclick={read}>
            {m.config_raw_read()}
        </Button>

        <Button variant="secondary" disabled={disabled || busy || registerByte === null || valueByte === null} onclick={write}>
            {m.config_raw_write()}
        </Button>
    </div>

    <p class="hint">{m.config_raw_hint()}</p>

    {#if result !== null}
        <p class="result num">{result}</p>
    {/if}

    {#if denied}
        <p class="error" role="alert">
            <a href="/devices?tab=configuration">{m.config_raw_denied_action()}</a>
            {m.config_raw_denied_where()}
        </p>
    {/if}

    {#if error !== null}
        <p class="error" role="alert">{error}</p>
    {/if}
</div>

<style>
    .form {
        container-type: inline-size;
        display: grid;
        gap: var(--s-2);
    }

    .title {
        display: flex;
        align-items: center;
        gap: var(--s-2);
        color: var(--warn);
    }

    /* Narrow: the page, then the two bytes, then the two actions, each pair sharing its line evenly */
    .fields {
        display: grid;
        grid-template-columns: repeat(2, minmax(0, 1fr));
        align-items: center;
        gap: var(--s-2);
    }

    .page {
        grid-column: 1 / -1;
    }

    .page :global(.lt-segmented) {
        display: flex;
    }

    .page :global(.lt-segment) {
        flex: 1;
    }

    /* Wide enough for everything on one line, where the bytes take what the rest leaves */
    @container (min-width: 40rem) {
        .fields {
            grid-template-columns: auto repeat(2, minmax(0, 1fr)) auto auto;
        }

        .page {
            grid-column: auto;
        }
    }

    .hint {
        color: var(--ink-faint);
        font-size: var(--fs-sm);
    }

    .result {
        font-size: var(--fs-sm);
    }

    .error {
        color: var(--bad);
        font-size: var(--fs-sm);

        & a {
            color: inherit;
            text-decoration: underline;
        }
    }
</style>
