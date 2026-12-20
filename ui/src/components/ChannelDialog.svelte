<script lang="ts">
  import { modal } from '../lib/dialog';
  // A channel's settings (right-click a channel → Channel settings…, or the header's gear): its
  // topic, modes, key and limit, joining it when the network connects, inviting someone, and its
  // lists of bans, exceptions and invite exceptions. All as WeeChat's own commands, in the
  // channel's buffer; the server refuses what only operators may change.
  import { invoke } from '@tauri-apps/api/core';
  import { onMount } from 'svelte';
  import { app } from '../lib/app.svelte';
  import type { ChannelInfo, ListEntry } from '../lib/types';
  import Icon from './Icon.svelte';

  type ListMode = 'b' | 'e' | 'I';
  type Change =
    | { kind: 'topic'; text: string }
    | { kind: 'mode'; letter: string; on: boolean }
    | { kind: 'key'; key: string | null }
    | { kind: 'limit'; limit: number | null }
    | { kind: 'list'; mode: ListMode; mask: string; add: boolean }
    | { kind: 'invite'; nick: string }
    | { kind: 'autojoin'; on: boolean };

  const { profileId, server, channel, bufferId } = app.channelSettings!;
  let info = $state<ChannelInfo | null>(null);
  let error = $state<string | null>(null);
  let done = $state<string | null>(null);
  let busy = $state(false);
  let topic = $state('');
  let key = $state('');
  let limit = $state('');
  let invitee = $state('');
  let listMode = $state<ListMode>('b');
  let lists = $state<Partial<Record<ListMode, ListEntry[] | 'loading' | string>>>({});
  let newMask = $state('');

  const SWITCHES: { letter: string; label: string; help: string }[] = [
    { letter: 'i', label: 'Invite only', help: 'People join only when invited (or on the invite exceptions).' },
    { letter: 'm', label: 'Moderated', help: 'Only voiced people and operators speak.' },
    { letter: 'n', label: 'No messages from outside', help: 'Only people in the channel send messages to it.' },
    { letter: 't', label: 'Only operators change the topic', help: '' },
    { letter: 's', label: 'Secret', help: 'Not listed by /list or /whois.' },
  ];
  const LISTS: { mode: ListMode; label: string; help: string }[] = [
    { mode: 'b', label: 'Bans', help: 'Who cannot join or speak.' },
    { mode: 'e', label: 'Exceptions', help: 'Who a ban does not apply to.' },
    { mode: 'I', label: 'Invite exceptions', help: 'Who joins without an invitation when it is invite only.' },
  ];

  const current = $derived(lists[listMode]);
  const listHelp = $derived(LISTS.find((l) => l.mode === listMode)?.help ?? '');
  const meta = $derived(app.allMetas.find((m) => m.id === bufferId));
  /** The modes now: live from WeeChat's buffer (its `modes`), else as read. */
  const modes = $derived(meta ? meta.modes.replace(/^\+/, '').split(' ')[0] : (info?.modes ?? ''));
  const myPrefix = $derived.by(() => {
    const nick = meta?.local_variables.nick;
    return app.store.buffers[bufferId]?.nicklist.nicks.find((n) => n.name === nick)?.prefix.trim() ?? '';
  });
  const operator = $derived(['@', '&', '~', '%'].some((p) => myPrefix.includes(p)));

  type Field = 'topic' | 'key' | 'limit';
  /** Read the channel again; only the fields named are set from it (others may be being typed). */
  async function load(fields: Field[] = ['topic', 'key', 'limit']) {
    try {
      info = await invoke<ChannelInfo>('channel_info', { profileId, server, channel });
      if (fields.includes('topic')) topic = info.topic;
      if (fields.includes('key')) key = info.key ?? '';
      if (fields.includes('limit')) limit = info.limit ? String(info.limit) : '';
    } catch (e) {
      error = String(e);
    }
  }
  onMount(() => load());

  async function change(c: Change, what: string, reload = true) {
    busy = true;
    error = null;
    done = null;
    try {
      await invoke('change_channel', { profileId, server, channel, change: c, key: info?.key ?? null });
      done = what;
      if (reload) {
        // The server answers, then WeeChat updates the buffer.
        await new Promise((r) => setTimeout(r, 600));
        await load(c.kind === 'topic' || c.kind === 'key' || c.kind === 'limit' ? [c.kind] : []);
      }
    } catch (e) {
      error = String(e);
    }
    busy = false;
  }

  async function showList(mode: ListMode) {
    listMode = mode;
    lists = { ...lists, [mode]: 'loading' };
    try {
      lists = { ...lists, [mode]: await invoke<ListEntry[]>('channel_mode_list', { profileId, server, channel, mode }) };
    } catch (e) {
      lists = { ...lists, [mode]: String(e) };
    }
  }

  async function changeList(mask: string, add: boolean) {
    await change({ kind: 'list', mode: listMode, mask, add }, add ? `${mask} added` : `${mask} removed`, false);
    if (!error) {
      if (add) newMask = '';
      await new Promise((r) => setTimeout(r, 400));
      await showList(listMode);
    }
  }

  function close() {
    app.channelSettings = null;
  }
</script>

<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
<div
  class="backdrop"
  onclick={(e) => e.target === e.currentTarget && close()}
  onkeydown={(e) => {
    if (e.key === 'Escape') {
      e.stopPropagation();
      close();
    }
  }}
>
  <div class="dialog channel-settings" role="dialog" use:modal aria-label="Settings of {channel} on {server}" data-channel-settings={channel}>
    <header>
      <h2><Icon name="settings" size={18} /> {channel} <small>on {server}</small></h2>
      <button class="icon-btn" onclick={close} aria-label="Close" data-channel-close><Icon name="x" /></button>
    </header>
    <div class="body">
      {#if !operator}
        <p class="note" data-channel-not-op>You are not an operator here: the server refuses most changes.</p>
      {/if}
      {#if error}<p class="error" data-channel-error>{error}</p>{/if}
      {#if done}<p class="done" role="status" data-channel-done>{done}</p>{/if}

      <section>
        <h3>Topic</h3>
        <div class="line">
          <input class="input grow" bind:value={topic} placeholder="No topic" aria-label="Topic" data-channel-topic />
          <button class="btn" disabled={busy || topic === (info?.topic ?? '')} onclick={() => change({ kind: 'topic', text: topic }, 'Topic changed')} data-channel-topic-save
            >Save</button
          >
        </div>
      </section>

      <section>
        <h3>Modes</h3>
        {#each SWITCHES as s (s.letter)}
          <label class="switch" data-channel-mode={s.letter}>
            <input
              type="checkbox"
              checked={modes.includes(s.letter)}
              disabled={busy}
              onchange={(e) => change({ kind: 'mode', letter: s.letter, on: e.currentTarget.checked }, `${s.label}: ${e.currentTarget.checked ? 'on' : 'off'}`)}
            />
            <span>{s.label} <code>+{s.letter}</code>{#if s.help}<small>{s.help}</small>{/if}</span>
          </label>
        {/each}
        <div class="line" data-channel-key-row>
          <span class="label">Key <code>+k</code><small>{info?.key ? 'People need it to join.' : modes.includes('k') ? 'Set (the server did not say which).' : 'None: anyone joins.'}</small></span>
          <input class="input" bind:value={key} placeholder="secret" aria-label="Key" data-channel-key />
          <button class="btn" disabled={busy || !key.trim() || key === info?.key} onclick={() => change({ kind: 'key', key: key.trim() }, 'Key set')} data-channel-key-set>Set</button>
          {#if modes.includes('k')}
            <button class="btn" disabled={busy} onclick={() => change({ kind: 'key', key: null }, 'Key removed')} data-channel-key-remove>Remove</button>
          {/if}
        </div>
        <div class="line" data-channel-limit-row>
          <span class="label">Limit <code>+l</code><small>{info?.limit ? `At most ${info.limit} people.` : 'No limit.'}</small></span>
          <input class="input num" type="number" min="1" bind:value={limit} placeholder="50" aria-label="Limit" data-channel-limit />
          <button
            class="btn"
            disabled={busy || !(Number(limit) >= 1) || Number(limit) === info?.limit}
            onclick={() => change({ kind: 'limit', limit: Math.floor(Number(limit)) }, 'Limit set')}
            data-channel-limit-set>Set</button
          >
          {#if modes.includes('l')}
            <button class="btn" disabled={busy} onclick={() => change({ kind: 'limit', limit: null }, 'Limit removed')} data-channel-limit-remove>Remove</button>
          {/if}
        </div>
      </section>

      <section>
        <h3>Joining</h3>
        <label class="switch" data-channel-autojoin>
          <input
            type="checkbox"
            checked={!!info?.autojoin}
            disabled={busy || !info}
            onchange={(e) => change({ kind: 'autojoin', on: e.currentTarget.checked }, e.currentTarget.checked ? `Joined when ${server} connects` : `Not joined when ${server} connects`)}
          />
          <span>Join when {server} connects<small>WeeChat's list of channels for the network (<code>/autojoin</code>).</small></span>
        </label>
        <div class="line">
          <span class="label">Invite<small>Ask someone to join.</small></span>
          <input class="input" bind:value={invitee} placeholder="nick" aria-label="Nick to invite" data-channel-invitee />
          <button
            class="btn"
            disabled={busy || !invitee.trim()}
            onclick={async () => {
              await change({ kind: 'invite', nick: invitee.trim() }, `${invitee.trim()} invited`, false);
              if (!error) invitee = '';
            }}
            data-channel-invite>Invite</button
          >
        </div>
      </section>

      <section>
        <h3>Lists</h3>
        <div class="tabs" role="tablist">
          {#each LISTS as l (l.mode)}
            <button role="tab" class:on={listMode === l.mode} aria-selected={listMode === l.mode} onclick={() => showList(l.mode)} data-channel-list-tab={l.mode}
              >{l.label}</button
            >
          {/each}
        </div>
        <p class="hint">{listHelp}</p>
        {#if current === undefined}
          <button class="btn" onclick={() => showList(listMode)} data-channel-list-show>Ask the server</button>
        {:else if current === 'loading'}
          <p class="hint" role="status">Asking the server… (WeeChat waits a moment between messages to it)</p>
        {:else if typeof current === 'string'}
          <p class="error">{current}</p>
        {:else}
          {#if !current.length}<p class="hint" data-channel-list-empty>Empty.</p>{/if}
          <ul>
            {#each current as entry (entry.mask)}
              <li data-channel-list-entry={entry.mask}>
                <span><code>{entry.mask}</code><small>{entry.about}</small></span>
                <button class="btn" disabled={busy} onclick={() => changeList(entry.mask, false)} data-channel-list-remove>Remove</button>
              </li>
            {/each}
          </ul>
        {/if}
        <div class="line">
          <input class="input grow" bind:value={newMask} placeholder="nick!user@host, * for any text" aria-label="Mask to add" data-channel-list-mask />
          <button class="btn" disabled={busy || !newMask.trim()} onclick={() => changeList(newMask.trim(), true)} data-channel-list-add>Add</button>
        </div>
      </section>
    </div>
  </div>
</div>

<style>
  .channel-settings {
    width: min(600px, calc(100vw - 32px));
    max-height: 84vh;
    display: flex;
    flex-direction: column;
    padding: 0;
  }
  header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: 14px 16px 10px 20px;
    border-bottom: 1px solid var(--border);
  }
  h2 {
    display: flex;
    align-items: center;
    gap: 8px;
    margin: 0;
    font-size: 1.15em;
  }
  h2 small {
    font-weight: 400;
    color: var(--fg-faint);
  }
  .body {
    overflow-y: auto;
    padding: 6px 20px 18px;
  }
  section {
    padding: 8px 0 10px;
    border-bottom: 1px solid var(--border);
  }
  section:last-child {
    border-bottom: none;
  }
  h3 {
    margin: 6px 0 8px;
    font-size: 0.8em;
    text-transform: uppercase;
    letter-spacing: 0.04em;
    color: var(--fg-muted);
  }
  .line {
    display: flex;
    align-items: center;
    gap: 8px;
    margin: 6px 0;
    flex-wrap: wrap;
  }
  .label {
    flex: 1;
    min-width: 160px;
  }
  small {
    display: block;
    color: var(--fg-faint);
    font-size: 0.85em;
  }
  .switch {
    display: flex;
    gap: 10px;
    align-items: flex-start;
    padding: 5px 0;
  }
  .switch input {
    margin-top: 3px;
  }
  .input {
    height: 32px;
    padding: 0 10px;
    border-radius: 8px;
    border: 1px solid var(--border);
    background: var(--bg-input);
    color: var(--fg);
    font: inherit;
    min-width: 0;
    width: 180px;
  }
  .input.num {
    width: 90px;
  }
  .grow {
    flex: 1;
  }
  .tabs {
    display: flex;
    gap: 4px;
    margin-bottom: 4px;
  }
  .tabs button {
    padding: 5px 10px;
    border-radius: 7px;
    color: var(--fg-muted);
  }
  .tabs button.on {
    background: var(--bg-elev-2);
    color: var(--fg);
    font-weight: 600;
  }
  ul {
    list-style: none;
    margin: 0;
    padding: 0;
  }
  li {
    display: flex;
    justify-content: space-between;
    align-items: center;
    gap: 8px;
    padding: 5px 0;
  }
  .hint {
    color: var(--fg-faint);
    font-size: 0.88em;
    margin: 4px 0;
  }
  .note {
    margin: 10px 0 0;
    padding: 8px 10px;
    border-radius: 8px;
    background: var(--bg-elev-2);
    font-size: 0.9em;
  }
  .error {
    color: var(--danger);
    font-size: 0.9em;
  }
  .done {
    color: var(--fg-muted);
    font-size: 0.9em;
  }
</style>
