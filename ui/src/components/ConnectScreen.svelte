<script lang="ts">
  import { invoke } from '@tauri-apps/api/core';
  import { app } from '../lib/app.svelte';
  import { chooseOpenPath } from '../lib/dialogs';
  import { formatFingerprint } from '../lib/format';
  import { ANDROID, platformText } from '../lib/platform';
  import type { Backend, CertProblem, ManagedStatus, Problem, Profile, Target } from '../lib/types';
  import Icon from './Icon.svelte';

  type Kind = 'remote' | 'ssh' | 'unix' | 'managed';
  const KINDS: [Kind, string, string, string][] = [
    ['remote', 'globe', 'Remote relay', 'WeeChat on a server, over HTTPS'],
    ['ssh', 'terminal', 'Over SSH', 'Tunnel to a relay through ssh'],
    ['unix', 'socket', 'Local socket', 'An existing unix.api relay'],
    ['managed', 'laptop', 'Built-in WeeChat', 'Blether runs WeeChat for you, even while it is closed'],
  ];
  /** What this platform can connect to: Android has no local WeeChat or relay socket (its SSH
   *  tunnel is Blether's own, blether-ssh), nor has a Flatpak's sandbox. */
  const kinds = KINDS.filter(([k]) => !(ANDROID || app.sandboxed) || k === 'remote' || k === 'ssh');
  /** Where saved passwords and secrets go: the keyring, else a file (asked once a form or
   *  question needs it); Android: the app's Keystore-protected storage. */
  let storage = $state<Backend | null>(null);
  const STORE = $derived(ANDROID ? 'on this device' : storage === 'file' ? 'in a file' : 'in your keyring');

  let editing = $state<Profile | null>(null);
  let creating = $state(app.settings.profiles.length === 0);
  $effect(() => {
    // Asked for the form, and for a two-factor question (it says where the secret would go).
    const asks = problems.some((p) => p.problem.type === 'totp_required' || p.problem.type === 'totp_invalid');
    if ((creating || asks) && !ANDROID && storage === null) {
      invoke<Backend>('secret_storage').then(
        (b) => (storage = b),
        () => {},
      );
    }
  });
  let kind = $state<Kind>('remote');
  let name = $state('');
  let url = $state('');
  let proxy = $state('');
  let path = $state('');
  let destination = $state('');
  let sshPort = $state('');
  let remoteSocket = $state('');
  let remotePort = $state('9000');
  let sshOptions = $state('');
  // Android: the key Blether keeps (its public line) and the server's confirmed host key.
  let publicKey = $state<string | null>(null);
  let hostKey = $state('');
  let importing = $state(false);
  let keyText = $state('');
  let keyPassphrase = $state('');
  let keyError = $state<string | null>(null);
  let copied = $state(false);
  // The answers to each connection's problem, by profile id: one panel's never shows in
  // another's.
  /** The new fingerprint of a changed certificate was checked (S3). */
  let checkedNewCert = $state<Record<string, boolean>>({});
  let forgetSsh = $state(false);
  let password = $state('');
  let rememberPassword = $state(true);
  let askedPassword = $state<Record<string, string>>({});
  let totpSecret = $state('');
  let busy = $state(false);
  let error = $state<string | null>(null);
  let totpCode = $state<Record<string, string>>({});
  /** What went wrong answering a connection's problem. */
  let problemError = $state<Record<string, string>>({});
  let managed = $state<ManagedStatus | null>(null);
  let autostart = $state(true);

  /** The connections with a problem to show (a password to type, a certificate to trust…). */
  const problems = $derived(
    app.conns.flatMap((c) => {
      const p = app.profileById(c.profileId);
      return p && c.status.problem ? [{ profile: p, problem: c.status.problem }] : [];
    }),
  );
  /** The connections on their way, with nothing to show yet. */
  const pending = $derived(app.conns.filter((c) => (c.status.state === 'connecting' || c.status.state === 'reconnecting') && !c.store.order.length));
  /** A profile's open connection. */
  const connOf = (id: string) => app.conns.find((c) => c.profileId === id) ?? null;

  $effect(() => {
    if (kind === 'managed' && !managed) app.managedStatus().then((s) => (managed = s));
  });

  /** Forget the /secure passphrase saved for the connection edited (at once). */
  async function forgetSecure() {
    if (!editing) return;
    try {
      editing = await app.forgetSecurePassphrase(editing.id);
    } catch (e) {
      error = String(e);
    }
  }

  function startNew() {
    editing = null;
    creating = true;
    kind = 'remote';
    name = url = proxy = path = destination = sshPort = remoteSocket = password = totpSecret = sshOptions = '';
    remotePort = '9000';
    rememberPassword = true;
    forgetSsh = false;
    error = null;
    publicKey = null;
    hostKey = keyText = keyPassphrase = '';
    importing = false;
    keyError = null;
  }

  function edit(p: Profile) {
    editing = p;
    creating = true;
    error = null;
    name = p.name;
    password = totpSecret = '';
    rememberPassword = p.remember_password;
    forgetSsh = false;
    const t = p.target;
    kind = t.type;
    if (t.type === 'remote') {
      url = t.url;
      proxy = t.proxy ?? '';
    }
    if (t.type === 'unix') path = t.path;
    if (t.type === 'ssh') {
      destination = t.destination;
      sshPort = t.port ? String(t.port) : '';
      remoteSocket = t.remote_socket ?? '';
      remotePort = t.remote_port ? String(t.remote_port) : '9000';
      sshOptions = (t.options ?? []).join(', ');
      publicKey = t.public_key ?? null;
      hostKey = t.host_key ?? '';
    }
  }

  function target(): Target {
    switch (kind) {
      case 'remote': {
        const u = /^[a-z]+:\/\//i.test(url.trim()) ? url.trim() : `https://${url.trim()}`;
        const prev = editing?.target.type === 'remote' ? editing.target.pinned_cert : null;
        return {
          type: 'remote',
          url: u,
          pinned_cert: prev && editing?.target.type === 'remote' && editing.target.url === u ? prev : null,
          proxy: proxy.trim() || null,
        };
      }
      case 'unix':
        return { type: 'unix', path: path.trim() };
      case 'ssh':
        return {
          type: 'ssh',
          destination: destination.trim(),
          port: sshPort.trim() ? sshPortNumber(sshPort) : null,
          remote_socket: remoteSocket.trim() || null,
          remote_port: remoteSocket.trim() ? null : Number(remotePort) || 9000,
          options: sshOptions
            .split(/[,\n]/)
            .map((o) => o.trim())
            .filter(Boolean),
          host_key: hostKey.trim() || null,
          public_key: publicKey,
        };
      case 'managed':
        return { type: 'managed', dir: null };
    }
  }

  /** The SSH port typed: a whole number from 1 to 65535. */
  function sshPortNumber(text: string): number {
    const t = text.trim();
    const n = Number(t);
    if (!/^\d+$/.test(t) || n < 1 || n > 65535) throw new Error('The SSH port is a number from 1 to 65535.');
    return n;
  }

  function defaultName(): string {
    switch (kind) {
      case 'remote':
        return url.replace(/^[a-z]+:\/\//i, '').replace(/\/.*$/, '') || 'WeeChat';
      case 'ssh':
        return destination || 'WeeChat over SSH';
      case 'unix':
        return 'Local socket';
      case 'managed':
        return 'Built-in WeeChat';
    }
  }

  async function save(connectAfter: boolean) {
    error = null;
    busy = true;
    try {
      let profile: Profile;
      if (kind === 'managed') {
        profile = await app.managedSetup(autostart);
      } else {
        const needsPassword = rememberPassword && !(editing?.remember_password ?? false);
        if (needsPassword && !password) throw new Error('A relay password is required.');
        profile = await app.saveProfile(
          { id: editing?.id, name: name.trim() || defaultName(), target: target(), remember_password: rememberPassword },
          rememberPassword ? password || null : null,
          totpSecret.trim() || null,
          forgetSsh,
        );
      }
      // A password that is not remembered is still used for this connection.
      const typed = !rememberPassword && password ? password : undefined;
      creating = false;
      editing = null;
      password = '';
      if (connectAfter) await app.connect(profile.id, { password: typed });
    } catch (e) {
      error = e instanceof Error ? e.message : String(e);
    } finally {
      busy = false;
    }
  }

  function remove(p: Profile) {
    app.ask = {
      title: `Remove ${p.name}?`,
      message: `The connection and the passwords and secrets saved for it are removed from Blether. WeeChat itself is not changed.`,
      confirmLabel: 'Remove',
      danger: true,
      onConfirm: async () => {
        error = null;
        try {
          await app.deleteProfile(p.id);
          if (!app.settings.profiles.length) startNew();
        } catch (e) {
          error = `${p.name} was not removed: ${e instanceof Error ? e.message : String(e)}`;
        }
      },
    };
  }

  async function newKey() {
    keyError = null;
    try {
      publicKey = await invoke<string>('ssh_new_key');
    } catch (e) {
      keyError = String(e);
    }
  }
  async function importKey(path: string | null = null) {
    keyError = null;
    try {
      publicKey = await invoke<string>('ssh_import_key', { text: path ? null : keyText, path, passphrase: keyPassphrase || null });
      importing = false;
      keyText = keyPassphrase = '';
    } catch (e) {
      keyError = String(e);
    }
  }
  async function chooseKeyFile() {
    const path = await chooseOpenPath('SSH private key');
    if (path) await importKey(path);
  }
  async function copyKey() {
    if (!publicKey) return;
    await navigator.clipboard.writeText(publicKey).catch(() => {});
    copied = true;
    clearTimeout(copiedTimer);
    copiedTimer = setTimeout(() => (copied = false), 2000);
  }
  let copiedTimer: ReturnType<typeof setTimeout> | undefined;
  $effect(() => () => clearTimeout(copiedTimer));

  async function trustHostKey(failedProfile: Profile, problem: Problem) {
    if (problem.type !== 'unknown_host_key') return;
    delete problemError[failedProfile.id];
    try {
      await invoke('trust_host_key', { profileId: failedProfile.id, fingerprint: problem.fingerprint });
    } catch (e) {
      problemError[failedProfile.id] = `The host key was not kept: ${String(e)}`;
      return;
    }
    // Connects again, as Connect does: back to the buffers.
    app.connectOpen = false;
  }

  async function trust(failedProfile: Profile, problem: Problem) {
    if (problem.type !== 'untrusted_certificate') return;
    const replace = problem.pinned !== null;
    const id = failedProfile.id;
    if (replace && !checkedNewCert[id]) return;
    delete checkedNewCert[id];
    delete problemError[id];
    try {
      await app.trustCertificate(id, problem.fingerprint, replace);
    } catch (e) {
      problemError[id] = `The certificate was not kept: ${String(e)}`;
      return;
    }
    await app.connect(id);
  }

  /** Why a certificate seen for the first time is not trusted. */
  const untrustedWhy = (reason: CertProblem) =>
    ({
      untrusted: 'presented a certificate that is not signed by a trusted authority',
      expired: 'presented a certificate that has expired',
      name_mismatch: 'presented a certificate issued for another name',
    })[reason];

  async function submitPassword(e: Event, failedProfile: Profile) {
    e.preventDefault();
    const pw = askedPassword[failedProfile.id];
    if (!pw) return;
    delete askedPassword[failedProfile.id];
    await app.connect(failedProfile.id, { password: pw });
  }

  async function submitTotp(e: Event, failedProfile: Profile) {
    e.preventDefault();
    const code = totpCode[failedProfile.id] ?? '';
    if (!/^\d{6}$/.test(code)) return;
    delete totpCode[failedProfile.id];
    await app.connect(failedProfile.id, { totpCode: code });
  }

  function describe(t: Target): string {
    switch (t.type) {
      case 'remote':
        return t.proxy ? `${t.url} via ${t.proxy}` : t.url;
      case 'unix':
        return t.path;
      case 'ssh':
        return `ssh ${t.destination} → ${t.remote_socket ?? `localhost:${t.remote_port ?? 9000}`}`;
      case 'managed':
        return 'Built-in WeeChat (weechat-headless run by Blether)';
    }
  }

  const icon = (t: Target) => ({ remote: 'globe', unix: 'socket', ssh: 'terminal', managed: 'laptop' })[t.type];
</script>

{#snippet problemPanel(failedProfile: Profile, problem: Problem)}
      <div class="problem" data-problem-for={failedProfile.name}>
        {#if problemError[failedProfile.id]}<p class="bad" data-problem-error>{problemError[failedProfile.id]}</p>{/if}
        {#if problem.type === 'untrusted_certificate' && problem.pinned}
          <div class="ptitle danger" data-cert-changed><Icon name="shield" /> Certificate changed</div>
          <p>
            <strong>{failedProfile.name}</strong> presented a different certificate from the one you trusted. This happens when the
            certificate was renewed or replaced on the server, but also when someone intercepts the connection. Do not continue
            unless you know the certificate changed.
          </p>
          <p class="hint">Trusted until now:</p>
          <code class="fp old">{formatFingerprint(problem.pinned)}</code>
          <p class="hint">Presented now:</p>
          <code class="fp">{formatFingerprint(problem.fingerprint)}</code>
          <p class="hint">On the server: <code>openssl x509 -in relay.pem -noout -fingerprint -sha256</code></p>
          <label class="check">
            <input type="checkbox" bind:checked={checkedNewCert[failedProfile.id]} data-cert-checked /> I compared the new fingerprint with the server's
          </label>
          <div class="actions">
            <button class="btn" onclick={() => app.disconnect(failedProfile.id)}>Cancel</button>
            <button class="btn danger" disabled={!checkedNewCert[failedProfile.id]} onclick={() => trust(failedProfile, problem)} data-cert-replace
              >Replace and connect</button
            >
          </div>
        {:else if problem.type === 'untrusted_certificate'}
          <div class="ptitle"><Icon name="shield" /> Unverified certificate</div>
          <p>
            <strong>{failedProfile.name}</strong> {untrustedWhy(problem.reason)}. If you set up this relay with a self-signed
            certificate, compare its SHA-256 fingerprint before trusting it:
          </p>
          <code class="fp">{formatFingerprint(problem.fingerprint)}</code>
          <p class="hint">On the server: <code>openssl x509 -in relay.pem -noout -fingerprint -sha256</code></p>
          <div class="actions">
            <button class="btn" onclick={() => app.disconnect(failedProfile.id)}>Cancel</button>
            <button class="btn primary" onclick={() => trust(failedProfile, problem)}>Trust and connect</button>
          </div>
        {:else if problem.type === 'unknown_host_key'}
          <div class="ptitle"><Icon name="shield" /> Confirm the SSH server</div>
          <p>
            This is the first connection to <strong>{failedProfile.target.type === 'ssh' ? failedProfile.target.destination : failedProfile.name}</strong>.
            Check that its host key is this one, for example with <code>ssh-keygen -lf /etc/ssh/ssh_host_ed25519_key.pub</code> on
            the server:
          </p>
          <code class="fp" data-host-key>{problem.fingerprint}</code>
          <p class="hint">Blether remembers it and refuses the connection if the server's key ever changes.</p>
          <div class="actions">
            <button class="btn" onclick={() => app.disconnect(failedProfile.id)}>Cancel</button>
            <button class="btn primary" onclick={() => trustHostKey(failedProfile, problem)} data-trust-host-key>It matches: connect</button>
          </div>
        {:else if problem.type === 'password_required'}
          <div class="ptitle"><Icon name="key" /> Relay password</div>
          <p>
            <strong>{failedProfile.name}</strong> does not remember its password. It is kept in memory until you disconnect or
            quit Blether.
          </p>
          <form onsubmit={(e) => submitPassword(e, failedProfile)} class="totp password-ask">
            <!-- svelte-ignore a11y_autofocus -->
            <input class="input" type="password" autocomplete="off" bind:value={askedPassword[failedProfile.id]} autofocus />
            <button class="btn primary" disabled={!askedPassword[failedProfile.id]}>Connect</button>
          </form>
        {:else if problem.type === 'totp_invalid' && failedProfile.has_totp_secret}
          <div class="ptitle danger"><Icon name="key" /> Two-factor code rejected</div>
          <p>
            The code generated from the stored TOTP secret was not accepted. Check that the secret matches
            <code>relay.network.totp_secret</code> and that {platformText("this computer's clock")} is correct.
          </p>
          <div class="actions"><button class="btn" onclick={() => edit(failedProfile)}>Edit connection</button></div>
        {:else if problem.type === 'totp_required' || problem.type === 'totp_invalid'}
          <div class="ptitle"><Icon name="key" /> Two-factor code</div>
          {#if problem.type === 'totp_invalid'}
            <p class="bad">That code was not accepted. Codes change every 30 seconds — enter the current one.</p>
          {:else}
            <p>This relay requires a one-time code from your authenticator app.</p>
          {/if}
          <form onsubmit={(e) => submitTotp(e, failedProfile)} class="totp">
            <!-- svelte-ignore a11y_autofocus -->
            <input class="input" inputmode="numeric" maxlength="6" placeholder="123456" bind:value={totpCode[failedProfile.id]} autofocus />
            <button class="btn primary" disabled={!/^\d{6}$/.test(totpCode[failedProfile.id] ?? '')}>Connect</button>
          </form>
          <p class="hint">To skip this, edit the connection and store the TOTP secret {STORE}.</p>
        {:else if problem.type === 'auth'}
          <div class="ptitle danger"><Icon name="key" /> Authentication failed</div>
          <p>{problem.message || 'The relay rejected the password.'}</p>
          <div class="actions"><button class="btn" onclick={() => edit(failedProfile)}>Edit connection</button></div>
        {:else if problem.type === 'unsupported_version'}
          <div class="ptitle danger"><Icon name="info" /> WeeChat is too old</div>
          <p>The relay speaks API {problem.version}. Blether needs WeeChat 4.10 or newer with the <code>api</code> relay.</p>
        {:else if problem.type === 'no_common_hash_algo'}
          <div class="ptitle danger"><Icon name="info" /> No common password algorithm</div>
          <p>
            Plain-text passwords are only sent over TLS or local sockets. Allow a hashed algorithm on the server:
            <code>/set relay.network.password_hash_algo "*"</code>
          </p>
        {:else if problem.type === 'setup'}
          <div class="ptitle danger"><Icon name="info" /> Could not start the connection</div>
          <p class="mono">{problem.message}</p>
          <div class="actions"><button class="btn" onclick={() => app.connect(failedProfile.id)}>Retry</button></div>
        {/if}
      </div>
{/snippet}

<div class="screen">
  <div class="card">
    <div class="brand">
      <div class="logo"><span>#</span></div>
      <div>
        <h1>Blether</h1>
        <p>{ANDROID ? 'A modern client for WeeChat' : 'A modern desktop for WeeChat'}</p>
      </div>
      {#if app.connected}
        <button class="icon-btn close" onclick={() => (app.connectOpen = false)} aria-label="Close"><Icon name="x" /></button>
      {/if}
    </div>

    {#if !creating}
      {#each problems as { profile, problem } (profile.id)}
        {@render problemPanel(profile, problem)}
      {/each}
      {#each pending as c (c.profileId)}
        <div class="progress" data-connecting={app.profileById(c.profileId)?.name}>
          <span class="spinner"></span>
          <div>
            <strong>{c.status.state === 'reconnecting' ? 'Reconnecting' : 'Connecting'} to {app.profileById(c.profileId)?.name ?? 'WeeChat'}…</strong>
            {#if c.status.message}<small>{c.status.message}</small>{/if}
          </div>
          <button class="btn" onclick={() => app.disconnect(c.profileId)}>Cancel</button>
        </div>
      {/each}
    {/if}

    {#if !creating}
      <div class="section-head">
        <h2>Connections</h2>
        <button class="btn" onclick={startNew}><Icon name="plus" size={16} /> New</button>
      </div>
      <ul class="profiles">
        {#each app.settings.profiles as p (p.id)}
          {@const conn = connOf(p.id)}
          <li>
            <span class="picon"><Icon name={icon(p.target)} /></span>
            <span class="pmeta">
              <strong>{p.name}</strong>
              <small>{describe(p.target)}</small>
            </span>
            <button class="icon-btn" onclick={() => edit(p)} title="Edit"><Icon name="settings" size={16} /></button>
            <button class="icon-btn" onclick={() => remove(p)} title="Remove"><Icon name="trash" size={16} /></button>
            {#if conn?.status.state === 'connected'}
              <button class="btn" onclick={() => app.disconnect(p.id)} data-disconnect><Icon name="power" size={15} /> Disconnect</button>
            {:else if conn && conn.status.state !== 'failed'}
              <button class="btn" onclick={() => app.disconnect(p.id)} data-disconnect>Cancel</button>
            {:else}
              <button class="btn primary" onclick={() => app.connect(p.id)} data-connect>{conn ? 'Retry' : 'Connect'}</button>
            {/if}
          </li>
        {/each}
      </ul>
    {:else}
      <div class="section-head">
        <h2>{editing ? `Edit ${editing.name}` : 'Add a WeeChat'}</h2>
        {#if app.settings.profiles.length}
          <button class="btn" onclick={() => (creating = false)}>Back</button>
        {/if}
      </div>
      {#if !editing && kinds.length > 1}
        <div class="kinds">
          {#each kinds as [k, ic, title, sub] (k)}
            <button class="kind" class:on={kind === k} onclick={() => (kind = k)}>
              <Icon name={ic} size={20} />
              <strong>{title}</strong>
              <small>{sub}</small>
            </button>
          {/each}
        </div>
      {/if}

      <form
        class="form"
        onsubmit={(e) => {
          e.preventDefault();
          save(true);
        }}
      >
        {#if kind === 'managed'}
          <p class="explain">
            Blether sets up its own <code>weechat-headless</code> in
            <code>{managed?.dir ?? '~/.local/share/blether/weechat'}</code>, running as the systemd user service
            <code>{managed?.unit ?? 'blether-weechat'}</code>. It listens only on a private UNIX socket, with a random password kept in your keyring.
            WeeChat keeps you connected to IRC while this window is closed. Its networks, options, scripts and the service itself are in
            Settings.
          </p>
          {#if managed}
            <ul class="facts">
              <li>WeeChat: <strong>{managed.weechat_version ?? 'not installed'}</strong></li>
              <li>Profile: <strong>{managed.provisioned ? 'ready' : 'will be created'}</strong></li>
              <li>Service: <strong>{managed.active ? 'running' : managed.unit_installed ? 'stopped' : 'not installed'}</strong></li>
            </ul>
          {/if}
          <label class="check"><input type="checkbox" bind:checked={autostart} /> Start WeeChat automatically when I log in</label>
          {#if managed && !managed.weechat_version}
            <p class="warn">Install WeeChat first, for example <code>sudo pacman -S weechat</code>.</p>
          {/if}
        {:else}
          {#if kind === 'remote'}
            <label class="field">
              <span>Relay address</span>
              <input class="input" placeholder="https://chat.example.org:9001" bind:value={url} required />
              <small>
                On the server: <code>/relay add tls.api 9001</code> (or <code>api</code> behind a TLS proxy). Behind a reverse proxy,
                include its path: <code>https://example.org/weechat</code>.
              </small>
            </label>
            <label class="field">
              <span>Proxy (optional)</span>
              <input class="input" placeholder="socks5h://127.0.0.1:9050" bind:value={proxy} data-proxy />
              <small>
                Reach the relay through a SOCKS5 or HTTP proxy, such as Tor: <code>socks5h://</code> lets the proxy resolve names,
                <code>socks5://</code> resolves them here, <code>http://</code> uses CONNECT. Link previews and uploads go through it
                too while this connection is used. Empty: directly.
              </small>
            </label>
          {:else if kind === 'ssh'}
            <div class="grid2">
              <label class="field">
                <span>SSH host</span>
                <input
                  class="input"
                  placeholder={ANDROID ? 'me@server' : 'me@server or a Host from ~/.ssh/config'}
                  bind:value={destination}
                  autocapitalize="off"
                  required
                  pattern={ANDROID ? '[^@\\s]+@[^@\\s]+' : undefined}
                />
              </label>
              <label class="field small">
                <span>SSH port</span>
                <input class="input" placeholder="22" bind:value={sshPort} inputmode="numeric" />
              </label>
            </div>
            <div class="grid2">
              <label class="field">
                <span>Remote relay socket</span>
                <input class="input" placeholder="/run/user/1000/weechat/relay-api.sock" bind:value={remoteSocket} />
              </label>
              <label class="field small">
                <span>…or port</span>
                <input class="input" bind:value={remotePort} inputmode="numeric" disabled={!!remoteSocket.trim()} />
              </label>
            </div>
            {#if ANDROID}
              <div class="field" data-ssh-key>
                <span>Key</span>
                {#if publicKey}
                  <textarea class="input pubkey" readonly rows="3" data-public-key>{publicKey}</textarea>
                  <div class="actions">
                    <button type="button" class="btn" onclick={copyKey}>{copied ? 'Copied' : 'Copy public key'}</button>
                    <button type="button" class="btn" onclick={() => (publicKey = null)} data-ssh-key-remove>Remove key</button>
                  </div>
                  <small class="hint">Add this line to <code>~/.ssh/authorized_keys</code> on the server. The private key stays on this device.</small>
                {:else if importing}
                  <textarea class="input pubkey" rows="4" placeholder="-----BEGIN OPENSSH PRIVATE KEY-----" bind:value={keyText} autocapitalize="off"></textarea>
                  <input class="input" type="password" placeholder="Passphrase, if it has one" bind:value={keyPassphrase} autocomplete="off" />
                  <div class="actions">
                    <button type="button" class="btn" onclick={() => (importing = false)}>Cancel</button>
                    <button type="button" class="btn" onclick={chooseKeyFile}>Choose a file…</button>
                    <button type="button" class="btn primary" onclick={() => importKey()} disabled={!keyText.trim()}>Use this key</button>
                  </div>
                {:else}
                  <div class="actions">
                    <button type="button" class="btn" onclick={newKey} data-ssh-key-new>Make a new key</button>
                    <button type="button" class="btn" onclick={() => (importing = true)} data-ssh-key-import>Use an existing key…</button>
                  </div>
                  <small class="hint">Without a key (or if the server refuses it), Blether asks for the password when connecting.</small>
                {/if}
                {#if keyError}<small class="hint error">{keyError}</small>{/if}
              </div>
              <label class="field">
                <span>Server's host key <em>(optional)</em></span>
                <input class="input" placeholder="SHA256:… — or confirm it when connecting" bind:value={hostKey} autocapitalize="off" data-ssh-host-key />
              </label>
              <small class="hint">
                On the server: <code>/relay add unix.api %h/relay-api.sock</code>, then give the socket's full path above (the
                server does not expand <code>~</code>; <code>{'/eval -n ${weechat_data_dir}'}</code> in WeeChat shows what
                <code>%h</code> is), or <code>/relay add api 9000</code>.
              </small>
            {:else}
              <label class="field">
                <span>Extra ssh options <em>(optional)</em></span>
                <input class="input" placeholder="IdentityFile=~/.ssh/irc, ProxyJump=bastion" bind:value={sshOptions} />
              </label>
              <small class="hint">
                Uses your ssh config, agent and keys, and asks for a key passphrase or password when ssh needs one. On the
                server: <code>/relay add unix.api %h/relay-api.sock</code> or <code>/relay add api 9000</code>.
              </small>
            {/if}
            {#if editing?.has_ssh_secret}
              <div class="ssh-saved" data-ssh-saved>
                <Icon name="key" size={15} />
                {#if forgetSsh}
                  <span>The saved SSH password or passphrase will be removed when you save.</span>
                  <button type="button" class="btn" onclick={() => (forgetSsh = false)}>Keep</button>
                {:else}
                  <span>An SSH password or passphrase is saved for this connection.</span>
                  <button type="button" class="btn" onclick={() => (forgetSsh = true)} data-ssh-forget>Forget</button>
                {/if}
              </div>
            {/if}
          {:else if kind === 'unix'}
            <label class="field">
              <span>Socket path</span>
              <input class="input" placeholder="/run/user/1000/weechat/relay-api.sock" bind:value={path} required />
              <small>In WeeChat: <code>/relay add unix.api ${'{'}weechat_runtime_dir{'}'}/relay-api.sock</code></small>
            </label>
          {/if}
          <div class="grid2">
            <label class="field">
              <span>Relay password</span>
              <input
                class="input"
                type="password"
                bind:value={password}
                placeholder={editing?.remember_password && rememberPassword ? 'Unchanged' : ''}
                required={rememberPassword && !editing?.remember_password}
                autocomplete="off"
              />
              <small>Set in WeeChat with <code>/set relay.network.password</code> (or <code>/secure</code>).</small>
            </label>
            <label class="field">
              <span>TOTP secret <em>(optional)</em></span>
              <input
                class="input"
                type="password"
                bind:value={totpSecret}
                placeholder={editing?.has_totp_secret ? `Stored ${STORE}` : 'Base32, if 2FA is enabled'}
                autocomplete="off"
              />
              <small>Without it you'll be asked for a code each time.</small>
            </label>
          </div>
          <label class="check">
            <input type="checkbox" bind:checked={rememberPassword} data-setting="remember_password" />
            <span>Remember password <small>({STORE}; otherwise asked for when connecting)</small></span>
          </label>
          {#if storage === 'file' && !ANDROID}
            <p class="hint" data-file-storage>
              No keyring is available: a password or TOTP secret saved here is kept <em>unencrypted</em> in
              <code>~/.config/blether/secrets.json</code> (readable only by your user).
            </p>
          {/if}
          <label class="field">
            <span>Name</span>
            <input class="input" placeholder={defaultName()} bind:value={name} />
          </label>
        {/if}

        {#if editing?.has_secure_passphrase}
          <div class="ssh-saved" data-secure-saved>
            <Icon name="shield" size={15} />
            <span>WeeChat's <code>/secure</code> passphrase is saved for this connection.</span>
            <button type="button" class="btn" disabled={busy} onclick={forgetSecure} data-secure-forget>Forget</button>
          </div>
        {/if}
        {#if error}<p class="error">{error}</p>{/if}
        <div class="actions">
          {#if kind !== 'managed'}
            <button type="button" class="btn" disabled={busy} onclick={() => save(false)}>Save</button>
          {/if}
          <button class="btn primary" disabled={busy || (kind === 'managed' && !!managed && !managed.weechat_version)}>
            {busy ? 'Working…' : kind === 'managed' ? 'Set up and connect' : 'Save and connect'}
          </button>
        </div>
      </form>
    {/if}
  </div>
</div>

<style>
  .screen {
    height: 100%;
    overflow-y: auto;
    display: grid;
    /* One column as wide as the screen at most, whatever the content's longest line. */
    grid-template-columns: minmax(0, 1fr);
    place-items: start center;
    padding: 8vh 20px 40px;
    background:
      radial-gradient(1200px 500px at 10% -10%, color-mix(in oklab, var(--accent) 16%, transparent), transparent 60%),
      radial-gradient(900px 500px at 110% 10%, color-mix(in oklab, var(--teal) 12%, transparent), transparent 60%),
      var(--bg);
  }
  .card {
    width: min(720px, 100%);
    background: var(--bg-elev);
    border: 1px solid var(--border);
    border-radius: 18px;
    box-shadow: var(--shadow);
    padding: 28px;
  }
  .brand {
    display: flex;
    align-items: center;
    gap: 14px;
    margin-bottom: 22px;
  }
  .brand > div:nth-child(2) {
    flex: 1;
  }
  .logo {
    width: 48px;
    height: 48px;
    border-radius: 14px;
    display: grid;
    place-items: center;
    background: linear-gradient(135deg, var(--accent), var(--teal));
    color: #fff;
    font-weight: 800;
    font-size: 1.5em;
    box-shadow: 0 6px 20px color-mix(in oklab, var(--accent) 40%, transparent);
  }
  h1 {
    margin: 0;
    font-size: 1.4em;
  }
  .brand p {
    margin: 2px 0 0;
    color: var(--fg-muted);
  }
  h2 {
    margin: 0;
    font-size: 1em;
  }
  .section-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    margin: 6px 0 12px;
  }
  .profiles {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: 8px;
  }
  .profiles li {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 10px 10px 10px 12px;
    border: 1px solid var(--border);
    border-radius: 12px;
    background: var(--bg);
  }
  .picon {
    width: 36px;
    height: 36px;
    border-radius: 10px;
    display: grid;
    place-items: center;
    background: var(--accent-soft);
    color: var(--accent);
    flex: none;
  }
  .pmeta {
    flex: 1;
    display: flex;
    flex-direction: column;
    min-width: 0;
  }
  .pmeta small {
    color: var(--fg-faint);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .kinds {
    display: grid;
    grid-template-columns: repeat(4, 1fr);
    gap: 8px;
    margin-bottom: 18px;
  }
  @media (max-width: 640px) {
    .kinds {
      grid-template-columns: repeat(2, 1fr);
    }
  }
  /* Phones: the card fills the screen. */
  @media (max-width: 560px) {
    .screen {
      padding: 12px 8px 24px;
    }
    .card {
      padding: 18px 14px;
      border-radius: 12px;
    }
    .card :global(code) {
      overflow-wrap: anywhere;
    }
  }
  .kind {
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: 4px;
    padding: 12px;
    border-radius: 12px;
    border: 1px solid var(--border);
    background: var(--bg);
    text-align: left;
    color: var(--fg-muted);
    transition: border-color 120ms, background 120ms;
  }
  .kind strong {
    color: var(--fg);
    font-size: 0.95em;
    margin-top: 4px;
  }
  .kind small {
    font-size: 0.8em;
    color: var(--fg-faint);
  }
  .kind:hover {
    border-color: var(--border-strong);
  }
  .kind.on {
    border-color: var(--accent);
    background: var(--accent-soft);
    color: var(--accent);
  }
  .form {
    display: flex;
    flex-direction: column;
    gap: 14px;
  }
  .grid2 {
    display: grid;
    grid-template-columns: minmax(0, 1fr) minmax(0, 1fr);
    gap: 12px;
  }
  .grid2:has(.small) {
    grid-template-columns: minmax(0, 1fr) 120px;
  }
  /* A phone: one field per row (a port still fits beside its host). */
  @media (max-width: 480px) {
    .grid2:not(:has(.small)) {
      grid-template-columns: minmax(0, 1fr);
    }
  }
  em {
    font-weight: 400;
    font-style: normal;
    color: var(--fg-faint);
  }
  code {
    font-family: var(--font-mono);
    font-size: 0.88em;
    background: var(--bg-elev-2);
    border: 1px solid var(--border);
    padding: 0 4px;
    border-radius: 4px;
  }
  .explain,
  .hint {
    color: var(--fg-muted);
    line-height: 1.55;
    margin: 0;
  }
  .hint {
    font-size: 0.85em;
  }
  .facts {
    margin: 0;
    padding-left: 18px;
    color: var(--fg-muted);
    line-height: 1.7;
  }
  .check {
    display: flex;
    gap: 8px;
    align-items: center;
  }
  .check input {
    accent-color: var(--accent);
    width: 16px;
    height: 16px;
  }
  .actions {
    display: flex;
    justify-content: flex-end;
    gap: 8px;
    margin-top: 4px;
  }
  .error,
  .warn {
    margin: 0;
    color: var(--danger);
  }
  .warn {
    color: var(--warn);
  }
  .ssh-saved {
    display: flex;
    align-items: center;
    gap: 8px;
    color: var(--fg-muted);
    font-size: 0.9em;
  }
  .ssh-saved span {
    flex: 1;
  }
  .problem {
    border: 1px solid var(--border-strong);
    border-radius: 12px;
    padding: 14px 16px;
    margin-bottom: 18px;
    background: var(--bg);
  }
  .problem p {
    color: var(--fg-muted);
    line-height: 1.55;
    margin: 6px 0;
  }
  .ptitle {
    display: flex;
    align-items: center;
    gap: 8px;
    font-weight: 700;
    color: var(--warn);
  }
  .ptitle.danger {
    color: var(--danger);
  }
  .problem p.bad {
    color: var(--danger);
  }
  .pubkey {
    width: 100%;
    font-family: var(--font-mono);
    font-size: 0.85em;
    resize: vertical;
    word-break: break-all;
  }
  .fp {
    display: block;
    word-break: break-all;
    padding: 8px 10px;
    margin: 8px 0;
    font-size: 0.85em;
    line-height: 1.6;
  }
  .fp.old {
    color: var(--fg-muted);
    text-decoration: line-through;
  }
  .mono {
    font-family: var(--font-mono);
    font-size: 0.88em;
    white-space: pre-wrap;
  }
  .totp {
    display: flex;
    gap: 8px;
    margin: 10px 0;
  }
  .totp .input {
    width: 140px;
    letter-spacing: 0.3em;
    font-family: var(--font-mono);
    font-size: 1.1em;
  }
  .progress {
    display: flex;
    align-items: center;
    gap: 14px;
    border: 1px solid var(--border);
    border-radius: 12px;
    padding: 14px 16px;
    margin-bottom: 18px;
    background: var(--bg);
  }
  .progress div {
    flex: 1;
    display: flex;
    flex-direction: column;
  }
  .progress small {
    color: var(--fg-faint);
  }
  .spinner {
    width: 20px;
    height: 20px;
    border-radius: 50%;
    border: 2.5px solid var(--accent-soft);
    border-top-color: var(--accent);
    animation: spin 0.8s linear infinite;
  }
  @keyframes spin {
    to {
      transform: rotate(360deg);
    }
  }
</style>
