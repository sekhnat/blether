<script lang="ts">
  import { modal } from '../lib/dialog';
  // "Set up your IRC" (spec ergonomics-and-history G18), offered by the built-in WeeChat with no
  // network yet; also "Add an IRC network" and "Edit <network>" from Settings → Networks, for
  // any connection: a network, a nick, how to sign in and the channels to join. Blether turns
  // them into WeeChat commands; passwords go to WeeChat's secure data only.
  import { invoke } from '@tauri-apps/api/core';
  import { onMount } from 'svelte';
  import { app } from '../lib/app.svelte';
  import { channelList, networkName } from '../lib/format';
  import type { IrcSetupForm, IrcSetupInfo, IrcSignIn } from '../lib/types';
  import Icon from './Icon.svelte';

  let info = $state<IrcSetupInfo | null>(null);
  let network = $state('libera');
  let host = $state('');
  let port = $state(6697);
  let tls = $state(true);
  let nick = $state('');
  let signIn = $state<IrcSignIn['kind']>('none');
  let username = $state('');
  let password = $state('');
  let channels = $state('');
  let autoconnect = $state(true);
  let logs = $state(true);
  // The local history (G19), off by default; offered here as the spec says.
  let keepHistory = $state(!!app.profile?.history);
  let first = $state<HTMLInputElement>();

  const s = $derived(app.ircSetup!);
  /** The network edited, if editing one. */
  const edit = app.ircSetup?.edit ?? null;
  /** Offered by a built-in WeeChat without networks (else from Settings → Networks). */
  const onboarding = !edit && app.profileById(app.ircSetup?.profileId ?? null)?.target.type === 'managed' && !app.profileById(app.ircSetup?.profileId ?? null)?.onboarded;
  if (edit) {
    const [h, p] = (edit.addresses[0] ?? '').split('/');
    network = 'other';
    host = h ?? '';
    port = Number(p) || 6667;
    tls = edit.tls;
    signIn = 'keep';
    username = edit.sasl_username;
    channels = edit.channels.join(', ');
    autoconnect = edit.autoconnect;
    logs = edit.logs;
  }

  onMount(async () => {
    info = await invoke<IrcSetupInfo>('irc_setup_info').catch(() => ({ presets: [], nick: '' }));
    nick = edit ? (edit.nicks[0] ?? info.nick) : info.nick;
    if (!info.presets.length) network = 'other';
    first?.focus();
  });
  const busy = $derived(!!s.waiting);
  const preset = $derived(info?.presets.find((p) => p.key === network));

  function form(): IrcSetupForm {
    const sign_in: IrcSignIn =
      signIn === 'nick_serv'
        ? { kind: 'nick_serv', password }
        : signIn === 'sasl'
          ? { kind: 'sasl', username: username.trim() || nick.trim(), password }
          : signIn === 'keep'
            ? { kind: 'keep' }
            : { kind: 'none' };
    return {
      name: edit ? edit.name : preset ? preset.key : networkName(host),
      host: preset ? preset.host : host.trim(),
      port: preset ? preset.port : Number(port),
      tls: preset ? true : tls,
      nick: nick.trim(),
      sign_in,
      channels: channelList(channels),
      autoconnect,
      logs,
    };
  }

  const ready = $derived(!!nick.trim() && (!!preset || !!host.trim()) && (signIn === 'none' || signIn === 'keep' || !!password));
  const title = edit ? `Edit ${edit.name}` : onboarding ? 'Set up your IRC' : 'Add an IRC network';
  const signIns = $derived<[IrcSignIn['kind'], string][]>([
    ...(edit ? ([['keep', 'As it is']] as [IrcSignIn['kind'], string][]) : []),
    ['none', 'No account'],
    ['nick_serv', 'NickServ password'],
    ['sasl', 'SASL account'],
  ]);

  function submit(e: Event) {
    e.preventDefault();
    if (!ready || busy) return;
    const p = app.profileById(s.profileId);
    if (onboarding && p && keepHistory !== !!p.history) app.setHistory(p.id, keepHistory).catch(() => {});
    app.runIrcSetup(form());
  }
</script>

<!-- svelte-ignore a11y_no_static_element_interactions -->
<div
  class="backdrop"
  onkeydown={(e) => {
    if (e.key === 'Escape' && !busy) {
      e.stopPropagation();
      app.closeIrcSetup(false);
    }
  }}
>
  <div class="dialog setup" role="dialog" use:modal aria-label={title} data-irc-setup data-irc-edit={edit?.name}>
  <form onsubmit={submit}>
    <h2><Icon name="globe" size={18} /> {title}</h2>
    <p class="explain">
      {edit
        ? 'Blether changes the network in WeeChat and connects to it again. Channels added are joined then.'
        : onboarding
          ? 'The built-in WeeChat has no IRC network yet. Choose one and Blether sets it up in WeeChat.'
          : 'Choose a network and Blether sets it up in WeeChat, then connects to it.'}
    </p>

    <fieldset disabled={busy}>
      {#if !edit}<div class="field">
        <span>Network</span>
        <div class="tiles" role="radiogroup" aria-label="Network">
          {#each info?.presets ?? [] as p (p.key)}
            <button type="button" class:on={network === p.key} role="radio" aria-checked={network === p.key} onclick={() => (network = p.key)} data-network={p.key}
              >{p.label}</button
            >
          {/each}
          <button type="button" class:on={network === 'other'} role="radio" aria-checked={network === 'other'} onclick={() => (network = 'other')} data-network="other"
            >Other…</button
          >
        </div>
      </div>{/if}
      {#if network === 'other'}
        <div class="row">
          <label class="field grow"><span>Server</span><input class="input" bind:value={host} placeholder="irc.example.org" data-irc-host /></label>
          <label class="field port"><span>Port</span><input class="input" type="number" min="1" max="65535" bind:value={port} data-irc-port /></label>
        </div>
        <label class="check"><input type="checkbox" bind:checked={tls} data-irc-tls /> Encrypted connection (TLS)</label>
      {/if}
      <label class="field"><span>Nick</span><input class="input" bind:this={first} bind:value={nick} autocomplete="off" data-irc-nick /></label>
      <div class="field">
        <span>Sign in</span>
        <div class="tiles" role="radiogroup" aria-label="Sign in">
          {#each signIns as [v, label] (v)}
            <button type="button" class:on={signIn === v} role="radio" aria-checked={signIn === v} onclick={() => (signIn = v)} data-sign-in={v}
              >{label}</button
            >
          {/each}
        </div>
      </div>
      {#if signIn === 'sasl'}
        <label class="field"><span>Account</span><input class="input" bind:value={username} placeholder={nick} autocomplete="off" /></label>
      {/if}
      {#if signIn !== 'none' && signIn !== 'keep'}
        <label class="field"
          ><span>Password</span><input class="input" type="password" bind:value={password} autocomplete="off" data-irc-password />
          <small>Kept in WeeChat's secure data, not by Blether.</small></label
        >
      {/if}
      <label class="field"><span>Channels to join</span><input class="input" bind:value={channels} placeholder="#weechat, #linux" data-irc-channels /></label>
      <label class="check"><input type="checkbox" bind:checked={autoconnect} /> Connect when WeeChat starts</label>
      <label class="check"><input type="checkbox" bind:checked={logs} /> Keep channel logs in WeeChat</label>
      {#if onboarding}
        <label class="check"
          ><input type="checkbox" bind:checked={keepHistory} data-irc-history /> Keep a history of messages on this computer too (for reading
          offline)</label
        >
      {/if}
    </fieldset>

    {#if s.error}<p class="error" data-irc-setup-error>{s.error}</p>{/if}
    {#if s.waiting}
      <p class="status" role="status" data-irc-setup-status>
        {s.slow ? 'No welcome from the server yet. WeeChat says why in the server buffer.' : 'Connecting…'}
      </p>
    {/if}
    <footer>
      {#if s.waiting}
        <button type="button" class="btn" onclick={() => app.showIrcSetupServer()} data-irc-setup-show>See the server buffer</button>
      {:else}
        {#if onboarding}
          <button type="button" class="btn" onclick={() => app.closeIrcSetup(true)} data-irc-setup-skip title="Don't offer this again (it stays in Settings → Networks)"
            >Skip</button
          >
        {:else}
          <button type="button" class="btn" onclick={() => app.closeIrcSetup(false)} data-irc-setup-skip>Cancel</button>
        {/if}
        <button type="submit" class="btn primary" disabled={!ready} data-irc-setup-connect>{edit ? 'Save and reconnect' : 'Connect'}</button>
      {/if}
    </footer>
  </form>
  </div>
</div>

<style>
  .setup {
    width: min(520px, calc(100vw - 32px));
    padding: 18px 20px 16px;
  }
  h2 {
    display: flex;
    align-items: center;
    gap: 8px;
    margin: 0 0 6px;
    font-size: 1.15em;
  }
  .explain {
    margin: 0 0 12px;
    color: var(--fg-muted);
    font-size: 0.92em;
  }
  fieldset {
    border: 0;
    margin: 0;
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: 10px;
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
  .field small {
    color: var(--fg-faint);
    font-size: 0.82em;
  }
  .row {
    display: flex;
    gap: 8px;
  }
  .grow {
    flex: 1;
  }
  .port {
    width: 96px;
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
  .tiles {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
  }
  .tiles button {
    padding: 5px 12px;
    border-radius: 8px;
    border: 1px solid var(--border);
    background: var(--bg-elev-2);
    color: var(--fg-muted);
    font-size: 0.9em;
  }
  .tiles button.on {
    border-color: var(--accent);
    background: var(--accent-soft);
    color: var(--fg);
  }
  .check {
    display: flex;
    align-items: center;
    gap: 8px;
    font-size: 0.92em;
  }
  .error {
    color: var(--danger);
    font-size: 0.9em;
  }
  .status {
    color: var(--fg-muted);
    font-size: 0.9em;
  }
  footer {
    display: flex;
    justify-content: flex-end;
    gap: 8px;
    margin-top: 14px;
  }
</style>
