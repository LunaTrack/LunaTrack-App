<script lang="ts">
    import { m } from '$lib/paraglide/messages'
    import { Collapsible } from '$lib/ui'
    import GuideSheet from './GuideSheet.svelte'
    import Phone from './Phone.svelte'

    // Four characters of its own end the name of a tracker that was never renamed
    const NETWORK = 'LunaTrack-XXXX-Setup'
</script>

<GuideSheet>
    {#snippet figure()}
        <Phone>
            <text x="16" y="38" style:font-size="17px" style:font-weight="600">Wi-Fi</text>

            <rect class="row" x="10" y="56" width="176" height="40" rx="8" />
            <rect class="bar" x="22" y="72" width="84" height="8" rx="4" />

            <rect class="target" x="10" y="104" width="176" height="40" rx="8" />
            <text x="22" y="128" style:font-weight="600">{NETWORK}</text>

            <rect class="row" x="10" y="152" width="176" height="40" rx="8" />
            <rect class="bar" x="22" y="168" width="62" height="8" rx="4" />

            <rect class="row" x="10" y="226" width="176" height="62" rx="8" />
            <text class="dim" x="22" y="246" style:font-size="11px">{m.setup_phone_password()}</text>
            <text x="22" y="272" style:letter-spacing="2px">••••••••••••••</text>
        </Phone>
    {/snippet}

    <ol>
        <li><p>{m.setup_phone_open()}</p></li>
        <li>
            <p>{m.setup_phone_network()}</p>
            <code>{NETWORK}</code>
        </li>
        <li><p>{m.setup_phone_key()}</p></li>
    </ol>

    <p class="aside">{m.setup_phone_no_internet()}</p>

    <Collapsible>
        {#snippet title()}{m.setup_phone_no_label()}{/snippet}

        <div class="help">
            <p>{m.setup_phone_console()}</p>
            <p>{m.setup_phone_new_key()}</p>
        </div>
    </Collapsible>
</GuideSheet>

<style>
    .bar {
        fill: var(--twilight-hi);
    }
</style>
