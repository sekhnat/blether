<script lang="ts">
  // Settings → Secured data: WeeChat's secured data (/secure), the passwords and secrets options
  // use as ${sec.data.name}: their names (never their values), added, replaced and deleted
  // (saying which options use one), and the passphrase that encrypts them on disk.
  import { invoke } from '@tauri-apps/api/core';
  import { app } from '../../lib/app.svelte';
  import type { SecuredData } from '../../lib/types';
  import WeechatPicker from './WeechatPicker.svelte';

  let profileId = $state<string | null>(null);
  let data = $state<SecuredData | null>(null);
  let error = $state<string | null>(null);
  let busy = $state(false);
  let name = $state('');
  let value = $state('');
  /** The name whose value is being replaced. */
  let replacing = $state<string | null>(null);
  let replacement = $state('');
  let usage = $state<Record<string, string[] | 'loading'>>({});
  let passForm = $state(false);
  let pass = $state('');
  let pass2 = $state('');
  let remember = $state(true);
  let command = $state('');

  async function load() {
    if (!profileId) return;
    try {
      data = await invoke<SecuredData>('secured_data', { profileId });
      command = data.passphrase_command;
    } catch (e) {
      error = String(e);
    }
  }
  $effect(() => {
    void profileId;
    data = null;
    error = null;
    usage = {};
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

  async function add() {
    if (await run(() => invoke('set_secured', { profileId, name: name.trim(), value }))) {
      name = '';
      value = '';
    }
  }

  async function replace(n: string) {
    if (await run(() => invoke('set_secured', { profileId, name: n, value: replacement }))) {
      replacing = null;
      replacement = '';
    }
  }

  async function findUsage(n: string): Promise<string[]> {
    usage = { ...usage, [n]: 'loading' };
    const found = await invoke<string[]>('secured_usage', { profileId, name: n }).catch(() => []);
    usage = { ...usage, [n]: found };
    return found;
  }

  async function remove(n: string) {
    const used = await findUsage(n);
    app.ask = {
      title: `Delete ${n}?`,
      message: used.length
        ? `These options use it, and get an empty value: ${used.join(', ')}.`
        : 'No option uses it. WeeChat forgets its value; this cannot be undone.',
      confirmLabel: 'Delete',
      danger: true,
      onConfirm: () => run(() => invoke('delete_secured', { profileId, name: n })),
    };
  }

  async function setPassphrase() {
    if (pass !== pass2) {
      error = 'The two passphrases differ.';
      return;
    }
    if (await run(() => invoke('set_passphrase', { profileId, passphrase: pass, remember }))) {
      passForm = false;
      pass = pass2 = '';
    }
  }

  function removePassphrase() {
    app.ask = {
      title: 'Remove the passphrase?',
      message: 'WeeChat then keeps its secured data unencrypted in sec.conf, and Blether forgets the passphrase it kept.',
      confirmLabel: 'Remove',
      danger: true,
      onConfirm: () => run(() => invoke('set_passphrase', { profileId, passphrase: null, remember: false })),
    };
  }

  const saveCommand = () => run(() => invoke('set_option', { profileId, name: 'sec.crypt.passphrase_command', value: command }));
  const profile = $derived(profileId ? app.profileById(profileId) : null);
</script>

<WeechatPicker bind:profileId />
{#if profileId}
  <p class="hint">
    WeeChat keeps passwords and other secrets as secured data (<code>/secure</code>); options use them as <code>${'{'}sec.data.name{'}'}</code>. Blether
    shows their names, never their values.
  </p>
  {#if error}<p class="note error" data-secured-error>{error}</p>{/if}
  {#if !data}
    <p class="hint">Asking WeeChat…</p>
  {:else}
    <h4 class="sub">Passphrase</h4>
    <div class="row" data-secured-passphrase={String(data.passphrase)}>
      <span
        >{data.passphrase === true ? 'Encrypted with a passphrase' : data.passphrase === false ? 'Not encrypted' : 'Passphrase'}<small
          >{data.passphrase === false
            ? 'The secured data is kept as plain text in sec.conf. With a passphrase, WeeChat needs it each time it starts.'
            : `WeeChat needs it each time it starts.${profile?.has_secure_passphrase ? ' Blether keeps it and gives it.' : ' Blether asks for it when WeeChat waits for it.'}`}</small
        ></span
      >
      <span class="buttons">
        <button class="btn" disabled={busy} onclick={() => (passForm = !passForm)} data-secured-passphrase-set
          >{data.passphrase === false ? 'Set a passphrase…' : 'Change…'}</button
        >
        {#if data.passphrase !== false}
          <button class="btn danger" disabled={busy} onclick={removePassphrase} data-secured-passphrase-remove>Remove</button>
        {/if}
      </span>
    </div>
    {#if passForm}
      <div class="form" data-secured-passphrase-form>
        <label class="row"><span>New passphrase</span><input class="text" type="password" bind:value={pass} autocomplete="new-password" data-passphrase /></label>
        <label class="row"><span>Again</span><input class="text" type="password" bind:value={pass2} autocomplete="new-password" data-passphrase-again /></label>
        <label class="row">
          <span>Blether remembers it<small>Kept in the system's keyring, and given to WeeChat when it starts and waits for it.</small></span>
          <input type="checkbox" bind:checked={remember} data-passphrase-remember />
        </label>
        <div class="row">
          <span></span>
          <span class="buttons">
            <button class="btn" onclick={() => (passForm = false)}>Cancel</button>
            <button class="btn" disabled={busy || !pass} onclick={setPassphrase} data-passphrase-save>Save</button>
          </span>
        </div>
      </div>
    {/if}
    <label class="row">
      <span
        >Passphrase command<small
          >Instead, a command WeeChat runs when it starts, whose first line is the passphrase (<code>pass show weechat</code>); empty: none.</small
        ></span
      >
      <input class="text" bind:value={command} onchange={saveCommand} placeholder="pass show weechat" data-secured-command />
    </label>

    <h4 class="sub">Secured data</h4>
    {#if !data.names.length}<p class="hint" data-secured-none>None yet.</p>{/if}
    {#each data.names as n (n)}
      {@const used = usage[n]}
      <div class="row" data-secured={n}>
        <span
          ><b>{n}</b><small
            >{used === 'loading'
              ? 'Looking at every option…'
              : used
                ? used.length
                  ? `Used by ${used.join(', ')}`
                  : 'No option uses it'
                : `As \${sec.data.${n}}`}</small
          ></span
        >
        <span class="buttons">
          {#if replacing === n}
            <input class="text word" type="password" bind:value={replacement} placeholder="new value" aria-label="New value of {n}" data-secured-new-value />
            <button class="btn" disabled={busy || !replacement} onclick={() => replace(n)} data-secured-replace-save>Save</button>
          {:else}
            {#if !used}<button class="btn" onclick={() => findUsage(n)} data-secured-usage>Where used?</button>{/if}
            <button class="btn" disabled={busy} onclick={() => ((replacing = n), (replacement = ''))} data-secured-replace>Replace…</button>
          {/if}
          <button class="btn danger" disabled={busy} onclick={() => remove(n)} data-secured-delete>Delete</button>
        </span>
      </div>
    {/each}
    <div class="row stack">
      <span>Add<small>A name (letters, digits, _ - .) and its value, then use it in an option as <code>${'{'}sec.data.name{'}'}</code>.</small></span>
      <span class="buttons">
        <input class="text word" bind:value={name} placeholder="name" aria-label="Name" data-secured-name />
        <input class="text word" type="password" bind:value={value} placeholder="value" aria-label="Value" autocomplete="off" data-secured-value />
        <button class="btn" disabled={busy || !name.trim() || !value} onclick={add} data-secured-add>Add</button>
      </span>
    </div>
  {/if}
{/if}
