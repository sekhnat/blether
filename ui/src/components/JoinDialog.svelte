<script lang="ts">
  import { modal } from '../lib/dialog';
  // Join a channel of a network: typed (with its key, if it has one), or picked from the
  // network's channels (WeeChat's /list), searched by words in the name or topic.
  import { invoke } from '@tauri-apps/api/core';
  import { onDestroy, onMount } from 'svelte';
  import { app } from '../lib/app.svelte';
  import type { ChannelList } from '../lib/types';
  import Icon from './Icon.svelte';

  const { profileId, server } = app.joinOpen!;
  let channel = $state('');
  let key = $state('');
  let error = $state<string | null>(null);
  let busy = $state(false);
  let list = $state<ChannelList | null>(null);
  let listing = $state(false);
  let filter = $state('');
  let first = $state<HTMLInputElement>();
  /** The list buffer was opened here (closed again with the dialog). */
  const listName = `irc.list_${server}`;
  const hadList = app.allMetas.some((m) => m.name === listName && app.owner[m.id] === profileId);
  let pollTimer: ReturnType<typeof setTimeout> | undefined;
  let filterTimer: ReturnType<typeof setTimeout> | undefined;
  let closed = false;

  onMount(() => first?.focus());
  onDestroy(() => {
    closed = true;
    clearTimeout(pollTimer);
    clearTimeout(filterTimer);
    if (listing && !hadList) invoke('close_channel_list', { profileId, server }).catch(() => {});
  });

  function close() {
    app.joinOpen = null;
  }

  async function join(name: string, withKey: string | null) {
    busy = true;
    error = null;
    try {
      await app.joinChannel(profileId, server, name.trim(), withKey);
      close();
    } catch (e) {
      error = String(e);
    }
    busy = false;
  }

  function submit(e: Event) {
    e.preventDefault();
    if (channel.trim()) join(channel, key.trim() || null);
  }

  /** Ask for the list (again while the server is still sending it). */
  async function fetchList(refresh = false, tries = 0) {
    listing = true;
    try {
      list = await invoke<ChannelList>('channel_list', { profileId, server, filter, refresh });
      error = null;
      clearTimeout(pollTimer);
      if (list.loading && tries < 30 && !closed) pollTimer = setTimeout(() => fetchList(false, tries + 1), 1000);
    } catch (e) {
      error = String(e);
    }
  }

  function onFilter() {
    clearTimeout(filterTimer);
    filterTimer = setTimeout(() => fetchList(), 300);
  }

  const users = (n: number) => `${n} ${n === 1 ? 'user' : 'users'}`;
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
  <div class="dialog join" role="dialog" use:modal aria-label="Join a channel on {server}" data-join={server}>
    <form onsubmit={submit}>
      <h2><Icon name="plus" size={18} /> Join a channel on {server}</h2>
      <div class="fields">
        <label class="field grow"
          ><span>Channel</span><input class="input" bind:this={first} bind:value={channel} placeholder="#weechat" autocomplete="off" data-join-channel /></label
        >
        <label class="field key"><span>Key</span><input class="input" bind:value={key} placeholder="if it has one" autocomplete="off" data-join-key /></label>
      </div>
      {#if error}<p class="error" data-join-error>{error}</p>{/if}
      <footer>
        <button type="button" class="btn" onclick={close}>Cancel</button>
        <button type="submit" class="btn primary" disabled={busy || !channel.trim()} data-join-submit>Join</button>
      </footer>
    </form>

    <div class="browse">
      {#if !listing}
        <button class="btn" onclick={() => fetchList()} data-join-browse>Show the channels of {server}</button>
        <small>WeeChat asks the server for every channel (/list): on big networks that takes a few seconds.</small>
      {:else}
        <div class="search">
          <input class="input" type="search" bind:value={filter} oninput={onFilter} placeholder="Words in the name or topic" aria-label="Search channels" data-join-filter />
          <button class="icon-btn" onclick={() => fetchList(true)} title="Ask the server again" aria-label="Refresh"><Icon name="refresh" size={15} /></button>
        </div>
        {#if !list || list.loading}
          <p class="status" role="status">Waiting for the server's list…</p>
        {:else}
          <p class="status" data-join-count>
            {list.shown === list.total ? `${list.total} channels` : `${list.shown} of ${list.total} channels`}{list.shown > list.channels.length
              ? ` (the ${list.channels.length} biggest shown)`
              : ''}
          </p>
          <ul>
            {#each list.channels as c (c.name)}
              <li>
                <button class="chan" onclick={() => join(c.name, null)} disabled={busy} data-join-pick={c.name}>
                  <span class="name">{c.name}</span>
                  <span class="users">{users(c.users)}</span>
                  {#if c.topic}<span class="topic">{c.topic}</span>{/if}
                </button>
              </li>
            {/each}
          </ul>
        {/if}
      {/if}
    </div>
  </div>
</div>

<style>
  .join {
    width: min(560px, calc(100vw - 32px));
    max-height: 76vh;
    display: flex;
    flex-direction: column;
    padding: 18px 20px 16px;
  }
  h2 {
    display: flex;
    align-items: center;
    gap: 8px;
    margin: 0 0 10px;
    font-size: 1.15em;
  }
  .fields {
    display: flex;
    gap: 8px;
  }
  .field {
    display: flex;
    flex-direction: column;
    gap: 4px;
  }
  .field > span {
    font-size: 0.85em;
    font-weight: 600;
    color: var(--fg-muted);
  }
  .grow {
    flex: 1;
  }
  .key {
    width: 140px;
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
  }
  footer {
    display: flex;
    justify-content: flex-end;
    gap: 8px;
    margin-top: 12px;
  }
  .error {
    color: var(--danger);
    font-size: 0.9em;
  }
  .browse {
    margin-top: 14px;
    padding-top: 12px;
    border-top: 1px solid var(--border);
    display: flex;
    flex-direction: column;
    gap: 8px;
    min-height: 0;
  }
  .browse small,
  .status {
    color: var(--fg-faint);
    font-size: 0.85em;
    margin: 0;
  }
  .search {
    display: flex;
    gap: 6px;
    align-items: center;
  }
  .search .input {
    flex: 1;
  }
  ul {
    list-style: none;
    margin: 0;
    padding: 0;
    overflow-y: auto;
    min-height: 0;
  }
  .chan {
    width: 100%;
    display: grid;
    grid-template-columns: 1fr auto;
    gap: 2px 10px;
    text-align: left;
    padding: 6px 8px;
    border-radius: 7px;
  }
  .chan:hover {
    background: var(--bg-hover);
  }
  .name {
    font-weight: 600;
  }
  .users {
    color: var(--fg-faint);
    font-size: 0.85em;
  }
  .topic {
    grid-column: 1 / -1;
    color: var(--fg-muted);
    font-size: 0.85em;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
</style>
