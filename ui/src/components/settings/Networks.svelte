<script lang="ts">
  // Settings → Networks: the IRC networks of a connected WeeChat (`irc.server.*`), with their
  // state, and Connect, Disconnect, Join, Edit and Remove; Add a network.
  import { invoke } from '@tauri-apps/api/core';
  import { app } from '../../lib/app.svelte';
  import type { Network } from '../../lib/types';
  import WeechatPicker from './WeechatPicker.svelte';

  let profileId = $state<string | null>(null);
  let networks = $state<Network[] | null>(null);
  let error = $state<string | null>(null);
  let busy = $state<Record<string, boolean>>({});

  async function load() {
    if (!profileId) return;
    error = null;
    try {
      networks = await invoke<Network[]>('networks', { profileId });
    } catch (e) {
      error = String(e);
    }
  }
  $effect(() => {
    void profileId;
    networks = null;
    load();
  });
  // Again after the network dialog closes (added or changed).
  let dialogWasOpen = false;
  $effect(() => {
    const open = !!app.ircSetup;
    if (dialogWasOpen && !open) load();
    dialogWasOpen = open;
  });

  /** A network is connected while its server buffer has a nick (live, from the buffers). */
  function connected(name: string): boolean {
    return app.allMetas.some(
      (m) => app.owner[m.id] === profileId && m.plugin === 'irc' && m.kind === 'server' && m.server === name && !!m.local_variables.nick,
    );
  }

  async function act(name: string, what: () => Promise<unknown>) {
    busy = { ...busy, [name]: true };
    error = null;
    try {
      await what();
    } catch (e) {
      error = String(e);
    }
    busy = { ...busy, [name]: false };
  }

  function remove(n: Network) {
    app.ask = {
      title: `Remove ${n.name}?`,
      message: `WeeChat disconnects from ${n.name} and forgets it: its address, nick, channels and the passwords Blether kept for it in WeeChat's secured data. Its buffers close.`,
      confirmLabel: 'Remove',
      danger: true,
      onConfirm: () => act(n.name, () => invoke('remove_network', { profileId, name: n.name }).then(() => setTimeout(load, 300))),
    };
  }

  const signInText = (n: Network) => (n.sign_in === 'sasl' ? `SASL as ${n.sasl_username}` : n.sign_in === 'nick_serv' ? 'Server password' : 'No account');
</script>

<WeechatPicker bind:profileId />
{#if profileId}
  {#if error}<p class="note error" data-networks-error>{error}</p>{/if}
  {#if networks === null && !error}
    <p class="hint">Asking WeeChat…</p>
  {:else if networks}
    {#if !networks.length}
      <p class="hint" data-networks-empty>This WeeChat has no IRC network yet.</p>
    {/if}
    {#each networks as n (n.name)}
      {@const on = connected(n.name)}
      <div class="row network" data-network-row={n.name}>
        <span
          ><b>{n.name}</b> <span class="state" class:on data-network-state>{on ? 'Connected' : 'Not connected'}</span><small
            >{n.addresses.join(', ') || 'No address'}{n.tls ? ' · TLS' : ''} · {n.nicks[0] ?? 'no nick'} · {signInText(n)}{n.channels.length
              ? ` · joins ${n.channels.join(', ')}`
              : ''}{n.autoconnect ? ' · connects when WeeChat starts' : ''}</small
          ></span
        >
        <span class="buttons">
          {#if on}
            <button class="btn" disabled={busy[n.name]} onclick={() => (app.joinOpen = { profileId: profileId!, server: n.name })} data-network-join>Join…</button>
            <button class="btn" disabled={busy[n.name]} onclick={() => act(n.name, () => invoke('connect_network', { profileId, name: n.name, connect: false }))} data-network-disconnect
              >Disconnect</button
            >
          {:else}
            <button class="btn" disabled={busy[n.name]} onclick={() => act(n.name, () => invoke('connect_network', { profileId, name: n.name, connect: true }))} data-network-connect
              >Connect</button
            >
          {/if}
          <button class="btn" disabled={busy[n.name]} onclick={() => app.openIrcSetup(profileId, n)} data-network-edit>Edit…</button>
          <button class="btn danger" disabled={busy[n.name]} onclick={() => remove(n)} data-network-remove>Remove</button>
        </span>
      </div>
    {/each}
    <div class="row">
      <span>Add a network<small>Libera Chat, OFTC and others, or any IRC server: Blether sets it up in WeeChat without /server commands.</small></span>
      <button class="btn" onclick={() => app.openIrcSetup(profileId)} data-network-add>Add a network…</button>
    </div>
  {/if}
{/if}
