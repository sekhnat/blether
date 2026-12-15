<script lang="ts">
  // Settings → Proxies: WeeChat's proxies (/proxy), which its IRC networks can connect through
  // (Tor, a company's HTTP proxy…): added, edited, deleted, and chosen per network.
  import { invoke } from '@tauri-apps/api/core';
  import { app } from '../../lib/app.svelte';
  import type { Proxies, WeechatProxy } from '../../lib/types';
  import WeechatPicker from './WeechatPicker.svelte';

  type Form = { name: string; kind: string; address: string; port: string; ipv6: string; username: string; password: string; keep: boolean; isNew: boolean };

  let profileId = $state<string | null>(null);
  let data = $state<Proxies | null>(null);
  let error = $state<string | null>(null);
  let busy = $state(false);
  let form = $state<Form | null>(null);
  let formError = $state<string | null>(null);

  async function load() {
    if (!profileId) return;
    try {
      data = await invoke<Proxies>('proxies', { profileId });
    } catch (e) {
      error = String(e);
    }
  }
  $effect(() => {
    void profileId;
    data = null;
    error = null;
    form = null;
    load();
  });

  async function run(what: () => Promise<unknown>) {
    busy = true;
    error = null;
    try {
      await what();
      await new Promise((r) => setTimeout(r, 150));
      await load();
    } catch (e) {
      error = String(e);
    }
    busy = false;
  }

  function edit(p: WeechatProxy | null) {
    formError = null;
    form = p
      ? { name: p.name, kind: p.kind, address: p.address, port: String(p.port), ipv6: p.ipv6 || 'auto', username: p.username, password: '', keep: p.password, isNew: false }
      : { name: 'tor', kind: 'socks5', address: '127.0.0.1', port: '9050', ipv6: 'auto', username: '', password: '', keep: false, isNew: true };
  }

  async function save() {
    if (!form) return;
    busy = true;
    formError = null;
    try {
      await invoke('save_proxy', {
        profileId,
        proxy: {
          name: form.name.trim(),
          kind: form.kind,
          address: form.address.trim(),
          port: Number(form.port) || 0,
          ipv6: form.ipv6,
          username: form.username,
          // Kept as it is unless typed, or cleared on purpose.
          password: form.keep && !form.password ? null : form.password,
        },
      });
      form = null;
      await new Promise((r) => setTimeout(r, 150));
      await load();
    } catch (e) {
      formError = String(e);
    }
    busy = false;
  }

  const usedBy = (name: string) => (data?.networks ?? []).filter(([, p]) => (p ?? data?.default) === name).map(([n]) => n);

  function remove(p: WeechatProxy) {
    const users = usedBy(p.name);
    app.ask = {
      title: `Delete the proxy ${p.name}?`,
      message: users.length
        ? `${users.join(', ')} connect through it: they cannot connect again until they use another one.`
        : 'No network uses it.',
      confirmLabel: 'Delete',
      danger: true,
      onConfirm: () => run(() => invoke('delete_proxy', { profileId, name: p.name })),
    };
  }

  /** `null`: as the default; '': none. */
  const choice = (v: string | null) => (v === null ? '\u0000default' : v);
  const setNetwork = (network: string, value: string) =>
    run(() => invoke('set_network_proxy', { profileId, network, proxy: value === '\u0000default' ? null : value }));
</script>

<WeechatPicker bind:profileId />
{#if profileId}
  <p class="hint">
    Proxies WeeChat's IRC networks can connect through (<code>/proxy</code>): Tor, an HTTP proxy at work… Blether's own connection to WeeChat
    has its proxy in the connection's settings.
  </p>
  {#if error}<p class="note error" data-proxies-error>{error}</p>{/if}
  {#if !data}
    <p class="hint">Asking WeeChat…</p>
  {:else}
    {#if !data.proxies.length}<p class="hint" data-proxies-none>No proxy yet.</p>{/if}
    {#each data.proxies as p (p.name)}
      {@const users = usedBy(p.name)}
      <div class="row" data-proxy={p.name}>
        <span
          ><b>{p.name}</b><small
            >{p.kind} · {p.address}:{p.port}{p.username ? ` · as ${p.username}` : ''}{p.password ? ' · with a password' : ''}{users.length
              ? ` · used by ${users.join(', ')}`
              : ''}</small
          ></span
        >
        <span class="buttons">
          <button class="btn" disabled={busy} onclick={() => edit(p)} data-proxy-edit>Edit…</button>
          <button class="btn danger" disabled={busy} onclick={() => remove(p)} data-proxy-delete>Delete</button>
        </span>
      </div>
    {/each}
    {#if form}
      <div class="form" data-proxy-form>
        <h4 class="sub">{form.isNew ? 'New proxy' : `Edit ${form.name}`}</h4>
        {#if form.isNew}
          <label class="row"><span>Name<small>Letters, digits, _ and -.</small></span><input class="text" bind:value={form.name} data-proxy-name /></label>
        {/if}
        <label class="row">
          <span>Kind</span>
          <select class="text" bind:value={form.kind} data-proxy-kind>
            <option value="socks5">SOCKS5 (Tor…)</option>
            <option value="socks4">SOCKS4</option>
            <option value="http">HTTP</option>
          </select>
        </label>
        <label class="row"><span>Address</span><input class="text" bind:value={form.address} placeholder="127.0.0.1" data-proxy-address /></label>
        <label class="row"><span>Port</span><input class="text num" type="number" min="1" max="65535" bind:value={form.port} data-proxy-port /></label>
        <label class="row">
          <span>IPv6</span>
          <select class="text" bind:value={form.ipv6} data-proxy-ipv6>
            <option value="auto">When the address has one</option>
            <option value="disable">Never</option>
            <option value="force">Always</option>
          </select>
        </label>
        <label class="row"><span>Username<small>Empty: none.</small></span><input class="text" bind:value={form.username} data-proxy-username /></label>
        <label class="row">
          <span>Password<small>{form.keep ? 'Kept as it is unless typed here.' : 'Empty: none.'} Kept in WeeChat's secured data.</small></span>
          <input class="text" type="password" bind:value={form.password} autocomplete="new-password" data-proxy-password />
        </label>
        {#if form.keep}
          <div class="row">
            <span>Or no password at all</span>
            <button class="btn" onclick={() => form && ((form.keep = false), (form.password = ''))} data-proxy-password-remove>Remove the password</button>
          </div>
        {/if}
        {#if formError}<p class="note error" data-proxy-form-error>{formError}</p>{/if}
        <div class="row">
          <span></span>
          <span class="buttons">
            <button class="btn" onclick={() => (form = null)}>Cancel</button>
            <button class="btn" disabled={busy || !form.name.trim() || !form.address.trim() || !(Number(form.port) > 0)} onclick={save} data-proxy-save>Save</button>
          </span>
        </div>
      </div>
    {:else}
      <div class="row">
        <span>Add a proxy<small>SOCKS5, SOCKS4 or HTTP.</small></span>
        <button class="btn" onclick={() => edit(null)} data-proxy-add>Add a proxy…</button>
      </div>
    {/if}

    {#if data.networks.length}
      <h4 class="sub">Networks</h4>
      <p class="hint">Which proxy each network connects through; it applies when the network next connects.</p>
      {#each data.networks as [network, proxy] (network)}
        <label class="row" data-network-proxy={network}>
          <span>{network}</span>
          <select class="text" value={choice(proxy)} disabled={busy} onchange={(e) => setNetwork(network, e.currentTarget.value)} data-network-proxy-select>
            <option value={'\u0000default'}>As every network{data.default ? ` (${data.default})` : ' (none)'}</option>
            <option value="">None</option>
            {#each data.proxies as p (p.name)}<option value={p.name}>{p.name}</option>{/each}
          </select>
        </label>
      {/each}
    {/if}
  {/if}
{/if}
