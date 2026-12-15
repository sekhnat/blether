<script lang="ts">
  // Settings → Relay: WeeChat's relay, which Blether and other clients connect to: its ports and
  // sockets (added, removed; never the one Blether uses), its password and TOTP (Blether's own
  // copy changed first, so it still gets in), the addresses let in, the TLS certificate, and the
  // clients connected now.
  import { invoke } from '@tauri-apps/api/core';
  import { app } from '../../lib/app.svelte';
  import type { Relay, RelayPort } from '../../lib/types';
  import WeechatPicker from './WeechatPicker.svelte';

  let profileId = $state<string | null>(null);
  let relay = $state<Relay | null>(null);
  let error = $state<string | null>(null);
  let busy = $state(false);
  let addForm = $state(false);
  let protocol = $state('api');
  let network = $state('');
  let tls = $state(false);
  let ip = $state('');
  let where = $state<'port' | 'socket'>('port');
  let port = $state('');
  let path = $state('');
  let passForm = $state(false);
  let pass = $state('');
  let pass2 = $state('');
  let totpSecret = $state<string | null>(null);
  let allowed = $state('');
  let cert = $state('');

  const profile = $derived(profileId ? app.profileById(profileId) : null);
  const remembers = $derived(!!profile && (profile.remember_password || profile.target.type === 'managed'));
  const servers = $derived(
    [...new Set(app.allMetas.filter((m) => app.owner[m.id] === profileId && m.plugin === 'irc' && m.kind === 'server' && m.server).map((m) => m.server!))].sort(),
  );

  async function load() {
    if (!profileId) return;
    try {
      relay = await invoke<Relay>('relay', { profileId });
      allowed = relay.allowed_ips;
      cert = relay.tls_cert_key;
    } catch (e) {
      error = String(e);
    }
  }
  $effect(() => {
    void profileId;
    relay = null;
    error = null;
    totpSecret = null;
    load();
  });

  async function run(what: () => Promise<unknown>): Promise<boolean> {
    busy = true;
    error = null;
    try {
      await what();
      await new Promise((r) => setTimeout(r, 150));
      await load();
      return true;
    } catch (e) {
      error = String(e);
      return false;
    } finally {
      busy = false;
    }
  }

  /** A port in words. */
  function describe(p: RelayPort): string {
    const kind = p.protocol === 'api' ? 'api (Blether, Glowing Bear…)' : p.protocol === 'weechat' ? 'weechat (weechat-android, Lith…)' : `IRC for ${p.protocol.slice(4)}`;
    const at = p.path ? `socket ${p.path}` : `port ${p.port}${p.name.startsWith('ipv4.') ? ', IPv4' : p.name.startsWith('ipv6.') ? ', IPv6' : ''}`;
    return `${kind}${p.tls ? ' over TLS' : ''} · ${at}`;
  }

  async function addPort() {
    const proto = protocol === 'irc' ? `irc.${network}` : protocol;
    const ok = await run(() =>
      invoke('add_relay_port', {
        profileId,
        port: { protocol: proto, tls, ip: ip || null, port: where === 'port' ? Number(port) || null : null, path: where === 'socket' ? path.trim() : null },
      }),
    );
    if (ok) {
      addForm = false;
      port = path = '';
    }
  }

  function removePort(p: RelayPort) {
    app.ask = {
      title: `Remove ${p.name}?`,
      message: `Clients that connect through it (${describe(p)}) are cut off.`,
      confirmLabel: 'Remove',
      danger: true,
      onConfirm: () => run(() => invoke('delete_relay_port', { profileId, name: p.name })),
    };
  }

  function changePassword() {
    if (pass !== pass2) {
      error = 'The two passwords differ.';
      return;
    }
    app.ask = {
      title: "Change the relay's password?",
      message:
        (remembers
          ? 'Blether first keeps the new password for this connection, so it gets in when it reconnects.'
          : 'Blether uses the new password until it quits; it asks for it next time.') + ' Every other client needs the new one to connect again.',
      confirmLabel: 'Change',
      onConfirm: async () => {
        if (await run(() => invoke('set_relay_password', { profileId, password: pass }))) {
          passForm = false;
          pass = pass2 = '';
        }
      },
    };
  }

  function setTotp(on: boolean) {
    app.ask = on
      ? {
          title: 'Turn on two-factor codes (TOTP)?',
          message:
            'Every client then gives a 6-digit code with the password. Blether keeps the new secret and makes its own codes; for other clients, add the secret shown next to an authenticator app.',
          confirmLabel: 'Turn on',
          onConfirm: () => run(async () => (totpSecret = await invoke<string | null>('set_relay_totp', { profileId, on: true }))),
        }
      : {
          title: 'Turn off two-factor codes?',
          message: 'Clients then connect with the password alone. Blether forgets the secret it kept.',
          confirmLabel: 'Turn off',
          danger: true,
          onConfirm: () => run(() => invoke('set_relay_totp', { profileId, on: false }).then(() => (totpSecret = null))),
        };
  }

  /** The clients connected now (by address) that a new allowed_ips would not let in again. */
  function shutOut(regex: string): string[] {
    if (!regex.trim() || !relay) return [];
    let re: RegExp;
    try {
      re = new RegExp(regex);
    } catch {
      return [];
    }
    return [...new Set(relay.clients.filter((c) => /[\d:]/.test(c.address) && !re.test(c.address)).map((c) => c.address))];
  }

  function saveAllowed() {
    const save = () => run(() => invoke('set_option', { profileId, name: 'relay.network.allowed_ips', value: allowed.trim() }));
    const out = shutOut(allowed);
    if (!out.length) return save();
    app.ask = {
      title: 'Shut out connected clients?',
      message: `Clients connected now from ${out.join(', ')} would not get in again, Blether perhaps among them.`,
      confirmLabel: 'Save anyway',
      danger: true,
      onConfirm: save,
    };
  }
</script>

<WeechatPicker bind:profileId />
{#if profileId}
  <p class="hint">WeeChat's relay, which Blether and other clients connect to (<code>/relay</code>).</p>
  {#if error}<p class="note error" data-relay-error>{error}</p>{/if}
  {#if !relay}
    <p class="hint">Asking WeeChat…</p>
  {:else}
    <h4 class="sub">Ports and sockets</h4>
    {#each relay.ports as p (p.name)}
      <div class="row" data-relay-port={p.name}>
        <span><b>{p.name}</b>{#if p.ours}<span class="ours" data-relay-ours> Blether uses this one</span>{/if}<small>{describe(p)}</small></span>
        <button
          class="btn danger"
          disabled={busy || p.ours}
          title={p.ours ? 'Blether is connected through it' : undefined}
          onclick={() => removePort(p)}
          data-relay-port-remove>Remove</button
        >
      </div>
    {/each}
    {#if addForm}
      <div class="form" data-relay-add-form>
        <label class="row">
          <span>Protocol<small>What clients speak on it.</small></span>
          <select class="text" bind:value={protocol} data-relay-protocol>
            <option value="api">api: Blether, Glowing Bear…</option>
            <option value="weechat">weechat: weechat-android, Lith…</option>
            <option value="irc">IRC: an IRC client, through one of WeeChat's networks</option>
          </select>
        </label>
        {#if protocol === 'irc'}
          <label class="row">
            <span>Network</span>
            <select class="text" bind:value={network} data-relay-network>
              {#each servers as s (s)}<option value={s}>{s}</option>{/each}
            </select>
          </label>
        {/if}
        <label class="row">
          <span>Where</span>
          <select class="text" bind:value={where} data-relay-where>
            <option value="port">A TCP port</option>
            <option value="socket">A UNIX socket (this computer only)</option>
          </select>
        </label>
        {#if where === 'port'}
          <label class="row">
            <span>Port</span>
            <input class="text num" type="number" min="1" max="65535" bind:value={port} placeholder="9001" data-relay-port-number />
          </label>
          <label class="row">
            <span>Addresses</span>
            <select class="text" bind:value={ip} data-relay-ip>
              <option value="">IPv4 and IPv6</option>
              <option value="ipv4">IPv4 only</option>
              <option value="ipv6">IPv6 only</option>
            </select>
          </label>
        {:else}
          <label class="row">
            <span>Socket path</span>
            <input class="text" bind:value={path} placeholder="%h/relay_socket" data-relay-path />
          </label>
        {/if}
        <label class="row">
          <span>TLS<small>Encrypted, with the certificate below.</small></span>
          <input type="checkbox" bind:checked={tls} data-relay-tls />
        </label>
        <div class="row">
          <span></span>
          <span class="buttons">
            <button class="btn" onclick={() => (addForm = false)}>Cancel</button>
            <button
              class="btn"
              disabled={busy || (where === 'port' ? !(Number(port) > 0) : !path.trim()) || (protocol === 'irc' && !network)}
              onclick={addPort}
              data-relay-add-save>Add</button
            >
          </span>
        </div>
      </div>
    {:else}
      <div class="row">
        <span>Add a port<small>For another client, or another way in.</small></span>
        <button class="btn" onclick={() => (addForm = true)} data-relay-add>Add…</button>
      </div>
    {/if}

    <h4 class="sub">Signing in</h4>
    <div class="row" data-relay-password={String(relay.password)}>
      <span
        >Password<small
          >{relay.password ? 'Set' : 'None'}{relay.password_secured ? ", kept in WeeChat's secured data (it stays there)" : ''}.</small
        ></span
      >
      <button class="btn" disabled={busy} onclick={() => (passForm = !passForm)} data-relay-password-change>Change…</button>
    </div>
    {#if passForm}
      <div class="form" data-relay-password-form>
        <label class="row"><span>New password</span><input class="text" type="password" bind:value={pass} autocomplete="new-password" data-relay-new-password /></label>
        <label class="row"><span>Again</span><input class="text" type="password" bind:value={pass2} autocomplete="new-password" data-relay-new-password-again /></label>
        <div class="row">
          <span></span>
          <span class="buttons">
            <button class="btn" onclick={() => (passForm = false)}>Cancel</button>
            <button class="btn" disabled={busy || !pass} onclick={changePassword} data-relay-password-save>Change</button>
          </span>
        </div>
      </div>
    {/if}
    <div class="row" data-relay-totp={String(relay.totp)}>
      <span
        >Two-factor codes (TOTP)<small
          >{relay.totp
            ? `On: clients give a 6-digit code with the password.${profile?.has_totp_secret ? ' Blether makes its own.' : ''}`
            : 'Off: the password alone.'}</small
        ></span
      >
      <input type="checkbox" checked={relay.totp} disabled={busy} onclick={(e) => (e.preventDefault(), setTotp(!relay!.totp))} aria-label="Two-factor codes" data-relay-totp-switch />
    </div>
    {#if totpSecret}
      <div class="opt-help" data-relay-totp-secret>
        <p>The secret, for an authenticator app (other clients): <code>{totpSecret}</code></p>
        <button class="btn" onclick={() => navigator.clipboard.writeText(totpSecret ?? '').catch(() => {})}>Copy</button>
      </div>
    {/if}
    <label class="row">
      <span>Addresses let in<small>A regular expression (<code>^(127\.0\.0\.1|192\.168\.1\.)</code>); empty: any.</small></span>
      <span class="buttons">
        <input class="text" bind:value={allowed} placeholder="any" data-relay-allowed />
        <button class="btn" disabled={busy || allowed === relay.allowed_ips} onclick={saveAllowed} data-relay-allowed-save>Save</button>
      </span>
    </label>

    <h4 class="sub">TLS</h4>
    <label class="row">
      <span>Certificate and key<small>A PEM file with both, for the TLS ports (<code>%h/ssl/relay.pem</code>).</small></span>
      <span class="buttons">
        <input class="text" bind:value={cert} data-relay-cert />
        <button
          class="btn"
          disabled={busy || cert === relay.tls_cert_key}
          onclick={() => run(() => invoke('set_option', { profileId, name: 'relay.network.tls_cert_key', value: cert.trim() }))}
          data-relay-cert-save>Save</button
        >
      </span>
    </label>
    <div class="row">
      <span>Reload the certificate<small>After it was renewed (<code>/relay tlscertkey</code>).</small></span>
      <button class="btn" disabled={busy} onclick={() => run(() => invoke('reload_relay_certificate', { profileId }))} data-relay-cert-reload>Reload</button>
    </div>

    <h4 class="sub">Connected now</h4>
    {#if !relay.clients.length}<p class="hint">No client.</p>{/if}
    {#each relay.clients as c, i (i)}
      <div class="row" data-relay-client><span>{c.address}<small>{c.protocol}</small></span></div>
    {/each}
  {/if}
{/if}

<style>
  .ours {
    font-size: 0.8em;
    color: var(--ok, var(--accent));
    margin-left: 6px;
  }
</style>
