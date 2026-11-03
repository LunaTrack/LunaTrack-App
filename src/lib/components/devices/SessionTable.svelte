<script lang="ts">
    import { untrack } from 'svelte'
    import { listSessions, revokeSession } from '$lib/api/commands'
    import type { SessionEntryView } from '$lib/api/types'
    import { m } from '$lib/paraglide/messages'
    import { getLocale } from '$lib/paraglide/runtime'
    import { Action } from '$lib/state/action.svelte'
    import { update } from '$lib/state/update.svelte'
    import { Badge, Button, ConfirmButton } from '$lib/ui'
    import { formatRelative, shortId } from './devices'

    const load = new Action()
    const revoke = new Action()

    let sessions = $state.raw<SessionEntryView[] | null>(null)

    const others = $derived(sessions?.some(session => !session.current) ?? false)
    const busy = $derived(load.pending || revoke.pending || update.active)

    async function refresh() {
        sessions = (await load.run(listSessions)) ?? sessions
    }

    /** Revoke one session, or all but the current one for null, and show what is left. */
    async function remove(sessionId: string | null) {
        await revoke.run(() => revokeSession(sessionId))
        await refresh()
    }

    // The device answers nothing else during an update, so the list waits for its end. Untracked: what the load itself
    // changes must not start the next one.
    const updating = $derived(update.active)

    $effect(() => {
        if (!updating) untrack(() => void refresh())
    })
</script>

<section class="group">
    <header>
        <h3>{m.sessions_heading()}</h3>

        <div class="actions">
            {#if others}
                <ConfirmButton
                    label={m.sessions_revoke_others()}
                    confirmLabel={m.sessions_revoke_others_confirm()}
                    disabled={busy}
                    onConfirm={() => remove(null)}
                />
            {/if}

            <Button size="sm" busy={load.pending} disabled={busy} onclick={refresh}>{m.sessions_refresh()}</Button>
        </div>
    </header>

    <p class="note">{m.sessions_note()}</p>

    {#if load.error}
        <p class="error" role="alert">{load.error}</p>
    {/if}

    {#if revoke.error}
        <p class="error" role="alert">{revoke.error}</p>
    {/if}

    {#if sessions !== null}
        <table>
            <thead>
                <tr>
                    <th scope="col">{m.sessions_col_id()}</th>
                    <th scope="col">{m.sessions_col_last()}</th>
                    <th scope="col"></th>
                </tr>
            </thead>

            <tbody>
                {#each sessions as session (session.sessionId)}
                    <tr>
                        <td class="id">{shortId(session.sessionId)}</td>
                        <td>{formatRelative(0, session.idleS * 1000, getLocale())}</td>
                        <td class="end">
                            {#if session.current}
                                <Badge>{m.sessions_this_pc()}</Badge>
                            {:else}
                                <ConfirmButton
                                    label={m.sessions_revoke()}
                                    confirmLabel={m.sessions_revoke_confirm()}
                                    disabled={busy}
                                    onConfirm={() => remove(session.sessionId)}
                                />
                            {/if}
                        </td>
                    </tr>
                {/each}
            </tbody>
        </table>
    {/if}
</section>

<style>
    .group {
        display: grid;
        gap: var(--s-3);
        padding-top: var(--s-4);
        border-top: 1px solid var(--twilight);
    }

    header {
        display: flex;
        align-items: center;
        justify-content: space-between;
        flex-wrap: wrap;
        gap: var(--s-2) var(--s-3);
    }

    h3 {
        color: var(--ink-dim);
        font-family: var(--font-body);
        font-size: var(--fs-sm);
        font-weight: 500;
        letter-spacing: 0;
    }

    .actions {
        display: flex;
        flex-wrap: wrap;
        gap: var(--s-2);
    }

    .note {
        color: var(--ink-dim);
        font-size: var(--fs-sm);
    }

    .error {
        color: var(--bad);
        font-size: var(--fs-sm);
    }

    table {
        width: 100%;
        border-collapse: collapse;
        font-size: var(--fs-sm);
    }

    th {
        color: var(--ink-dim);
        font-weight: 500;
        text-align: left;
    }

    th,
    td {
        padding: var(--s-2) var(--s-3) var(--s-2) 0;
    }

    .id {
        font-family: var(--font-code);
    }

    .end {
        padding-right: 0;
        text-align: right;
    }
</style>
