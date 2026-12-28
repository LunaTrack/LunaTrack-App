<script lang="ts">
    import { m } from '$lib/paraglide/messages'
    import GuideSheet from './GuideSheet.svelte'
    import Phone from './Phone.svelte'
</script>

<!-- The tracker's own page is in English only, so its buttons are quoted as they are -->
<GuideSheet>
    {#snippet figure()}
        <Phone>
            <rect class="row" x="10" y="12" width="176" height="26" rx="13" />
            <text x="98" y="29" text-anchor="middle">lunatrack.local</text>

            <text x="12" y="70" style:font-size="16px" style:font-weight="600">Connect</text>

            <text class="dim" x="12" y="96" style:font-size="11px">Network name</text>
            <rect class="row" x="10" y="104" width="176" height="32" rx="8" />
            <rect class="bar" x="22" y="116" width="76" height="8" rx="4" />

            <text class="dim" x="12" y="160" style:font-size="11px">Password</text>
            <rect class="row" x="10" y="168" width="176" height="32" rx="8" />
            <text x="22" y="189" style:letter-spacing="2px">••••••••</text>

            <rect class="target" x="10" y="226" width="176" height="34" rx="8" />
            <text x="98" y="247" text-anchor="middle">Test connection</text>

            <rect class="target" x="10" y="270" width="176" height="34" rx="8" />
            <text x="98" y="291" text-anchor="middle" style:font-weight="600">Save and restart</text>
        </Phone>
    {/snippet}

    <ol>
        <li>
            <p>{m.setup_wifi_open()}</p>
            <code>http://lunatrack.local/</code>
            <p>{m.setup_wifi_fallback()}</p>
            <code>http://192.168.4.1/</code>
        </li>
        <li><p>{m.setup_wifi_choose()}</p></li>
        <li><p>{m.setup_wifi_save()}</p></li>
    </ol>

    <p class="aside">{m.setup_wifi_no_internet()}</p>
    <p class="aside">{m.setup_wifi_band()}</p>
</GuideSheet>

<style>
    .bar {
        fill: var(--twilight-hi);
    }
</style>
