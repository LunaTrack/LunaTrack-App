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
        result = null

        try {
            const [reply] = await op()
            result = describe(rawRegValue(Number(reply?.value)))
        } catch (reason) {
            const failure = toConfigError(reason)
            error = failure.reason === 'DENIED' ? m.config_raw_denied() : failure.text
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
        <Segmented
            bind:value={page}
            {disabled}
            aria-label={m.config_raw_page()}
            options={[
                { value: '0', label: m.config_raw_page_n({ page: 0 }) },
                { value: '1', label: m.config_raw_page_n({ page: 1 }) }
            ]}
        />

        <span class="byte">
            <TextInput
                bind:value={register}
                {disabled}
                placeholder={m.config_raw_register()}
                aria-label={m.config_raw_register()}
            />
        </span>

        <span class="byte">
            <TextInput bind:value {disabled} placeholder={m.config_raw_value()} aria-label={m.config_raw_value()} />
        </span>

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

    {#if error !== null}
        <p class="error" role="alert">{error}</p>
    {/if}
</div>

<style>
    .form {
        display: grid;
        gap: var(--s-2);
    }

    .title {
        display: flex;
        align-items: center;
        gap: var(--s-2);
        color: var(--warn);
    }

    .fields {
        display: flex;
        flex-wrap: wrap;
        align-items: center;
        gap: var(--s-2);
    }

    .byte {
        width: 6.5rem;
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
    }
</style>
