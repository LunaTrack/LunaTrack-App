<script lang="ts">
    import { untrack } from 'svelte'
    import { listSessions, revokeSession } from '$lib/api/commands'
    import type { SessionEntryView } from '$lib/api/types'
    import { m } from '$lib/paraglide/messages'
    import { getLocale } from '$lib/paraglide/runtime'
    import { Action } from '$lib/state/action.svelte'
    import { update } from '$lib/state/update.svelte'
    import { Badge, Button, ConfirmButton, Panel } from '$lib/ui'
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
        // A failed revoke is news for a moment; the list is read again either way
        await revoke.runToast(() => revokeSession(sessionId))
        await refresh()
    }

    // The device answers nothing else during an update, so the list waits for its end. Untracked: what the load itself
    // changes must not start the next one.
    const updating = $derived(update.active)

    $effect(() => {
        if (!updating) untrack(() => void refresh())
    })
</script>

<Panel>
    {#snippet heading()}{m.sessions_heading()}{/snippet}

    {#snippet aside()}
        <div class="actions">
            {#if others}
                <ConfirmButton
                    label={m.sessions_revoke_others()}
                    question={m.sessions_revoke_others_confirm()}
                    action={m.sessions_revoke()}
                    disabled={busy}
                    onConfirm={() => remove(null)}
                />
            {/if}

            <Button variant="secondary" size="sm" busy={load.pending} disabled={busy} onclick={refresh}
                >{m.sessions_refresh()}</Button
            >
        </div>
    {/snippet}

    {#if load.error}
        <p class="error" role="alert">{load.error}</p>
    {/if}

    {#if sessions !== null}
        <table>
            <thead>
                <tr>
                    <th scope="col">{m.sessions_col_pc()}</th>
                    <th scope="col">{m.sessions_col_id()}</th>
                    <th scope="col">{m.sessions_col_last()}</th>
                    <th scope="col"></th>
                </tr>
            </thead>

            <tbody>
                {#each sessions as session (session.sessionId)}
                    <tr>
                        <td>{session.pcName || m.sessions_unknown_pc()}</td>
                        <td class="id">{shortId(session.sessionId)}</td>
                        <td>{formatRelative(0, session.idleS * 1000, getLocale())}</td>
                        <td class="end">
                            {#if session.current}
                                <Badge>{m.sessions_this_pc()}</Badge>
                            {:else}
                                <ConfirmButton
                                    label={m.sessions_revoke()}
                                    question={m.sessions_revoke_confirm({ name: session.pcName || shortId(session.sessionId) })}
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
</Panel>

<style>
    .actions {
        display: flex;
        flex-wrap: wrap;
        justify-content: flex-end;
        gap: var(--s-2);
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
