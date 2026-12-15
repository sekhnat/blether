<script lang="ts">
  // Settings → Networks: the IRC networks of a connected WeeChat (`irc.server.*`), with their
  // state, and Connect, Disconnect, Join, Edit and Remove; Add a network.
  import { invoke } from '@tauri-apps/api/core';
  import { app } from '../../lib/app.svelte';
  import type { Network, SignInResult } from '../../lib/types';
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

  // The account tools of a network (NickServ, and checking its sign-in), one open at a time.
  let account = $state<string | null>(null);
  let accountName = $state('');
  let password = $state('');
  let newPassword = $state('');
  let email = $state('');
  let ghostNick = $state('');
  let answer = $state<{ title: string; result: SignInResult } | null>(null);

  function openAccount(n: Network) {
    account = account === n.name ? null : n.name;
    accountName = n.sasl_username;
    password = newPassword = email = '';
    ghostNick = n.nicks[0] ?? '';
    answer = null;
  }

  async function nickserv(n: Network, title: string, action: Record<string, unknown>) {
    answer = null;
    await act(n.name, async () => {
      const result = await invoke<SignInResult>('account_action', { profileId, server: n.name, action });
      answer = { title, result };
      password = newPassword = '';
    });
  }

  async function check(n: Network) {
    answer = null;
    await act(n.name, async () => {
      answer = { title: 'Sign-in', result: await invoke<SignInResult>('test_sign_in', { profileId, server: n.name }) };
    });
  }

  const checkText = (r: SignInResult, n: Network) =>
    r.ok === true
      ? `Signed in with SASL as ${n.sasl_username}.`
      : r.ok === false
        ? 'SASL refused the account or password: Edit… the network to change them.'
        : n.sign_in === 'sasl'
          ? 'The server said nothing of SASL in time.'
          : 'Reconnected. This network signs in without SASL (Edit… to choose it).';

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
              ? ` · joins ${n.channels.map((c) => c.split(' ')[0]).join(', ')}`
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
          <button class="btn" disabled={busy[n.name]} onclick={() => openAccount(n)} aria-expanded={account === n.name} data-network-account>Account…</button>
          <button class="btn" disabled={busy[n.name]} onclick={() => app.openIrcSetup(profileId, n)} data-network-edit>Edit…</button>
          <button class="btn danger" disabled={busy[n.name]} onclick={() => remove(n)} data-network-remove>Remove</button>
        </span>
      </div>
      {#if account === n.name}
        <div class="form" data-network-account-panel={n.name}>
          <h4 class="sub">Account on {n.name}</h4>
          {#if !on}
            <p class="hint">Connect {n.name} first: NickServ answers only while connected.</p>
          {:else}
            <div class="row stack">
              <span>Sign in<small>Tell NickServ your password (<code>IDENTIFY</code>); the account is the nick used now unless named.</small></span>
              <span class="buttons">
                <input class="text word" bind:value={accountName} placeholder="account" aria-label="Account" data-account-name />
                <input class="text word" type="password" bind:value={password} placeholder="password" aria-label="Password" data-account-password />
                <button
                  class="btn"
                  disabled={busy[n.name] || !password}
                  onclick={() => nickserv(n, 'NickServ', { kind: 'identify', account: accountName.trim() || null, password })}
                  data-account-identify>Sign in</button
                >
              </span>
            </div>
            <div class="row stack">
              <span>Register this nick<small>Make the nick used now an account (<code>REGISTER</code>); some networks need an email address.</small></span>
              <span class="buttons">
                <input class="text word" type="password" bind:value={newPassword} placeholder="new password" aria-label="New password" data-account-new-password />
                <input class="text word" type="email" bind:value={email} placeholder="email" aria-label="Email" data-account-email />
                <button
                  class="btn"
                  disabled={busy[n.name] || !newPassword}
                  onclick={() => nickserv(n, 'NickServ', { kind: 'register', password: newPassword, email: email.trim() || null })}
                  data-account-register>Register</button
                >
              </span>
            </div>
            <div class="row stack">
              <span>Take back a nick<small>Disconnect whoever uses your account's nick, an old connection of yours for example (<code>GHOST</code>).</small></span>
              <span class="buttons">
                <input class="text word" bind:value={ghostNick} placeholder="nick" aria-label="Nick to take back" data-account-ghost-nick />
                <button class="btn" disabled={busy[n.name] || !ghostNick.trim()} onclick={() => nickserv(n, 'NickServ', { kind: 'ghost', nick: ghostNick.trim() })} data-account-ghost
                  >Take back</button
                >
              </span>
            </div>
          {/if}
          <div class="row">
            <span>Check the sign-in<small>Reconnect {n.name} and see whether its account and password (SASL) are accepted.</small></span>
            <button class="btn" disabled={busy[n.name]} onclick={() => check(n)} data-account-check>Reconnect and check</button>
          </div>
          {#if answer}
            <div class="opt-help" role="status" data-account-answer>
              {#if answer.title === 'Sign-in'}<p data-account-check-result={String(answer.result.ok)}>{checkText(answer.result, n)}</p>{/if}
              {#each answer.result.messages as m, i (i)}<p><small>{m}</small></p>{/each}
              {#if answer.title === 'NickServ' && !answer.result.messages.length}<p>NickServ did not answer in time.</p>{/if}
            </div>
          {/if}
        </div>
      {/if}
    {/each}
    <div class="row">
      <span>Reconnect every network<small>As <code>/reconnect -all</code>, after a network trouble for example.</small></span>
      <button class="btn" onclick={() => act('*', () => invoke('reconnect_all', { profileId }))} disabled={busy['*']} data-networks-reconnect-all>Reconnect all</button>
    </div>
    <div class="row">
      <span>Add a network<small>Libera Chat, OFTC and others, or any IRC server: Blether sets it up in WeeChat without /server commands.</small></span>
      <button class="btn" onclick={() => app.openIrcSetup(profileId)} data-network-add>Add a network…</button>
    </div>
  {/if}
{/if}
