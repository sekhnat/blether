<script lang="ts">
  // Settings → Ignores: the nicks and hosts WeeChat hides (/ignore), on a network and channel or
  // everywhere: listed, added and deleted.
  import { invoke } from '@tauri-apps/api/core';
  import { app } from '../../lib/app.svelte';
  import { scopeText, wildcardMask } from '../../lib/manage';
  import type { Ignore } from '../../lib/types';
  import WeechatPicker from './WeechatPicker.svelte';

  let profileId = $state<string | null>(null);
  let ignores = $state<Ignore[] | null>(null);
  let error = $state<string | null>(null);
  let busy = $state(false);
  let mask = $state('');
  let regex = $state(false);
  let server = $state('');
  let channel = $state('');

  /** The IRC networks of this WeeChat Blether sees (their server buffers). */
  const servers = $derived(
    [...new Set(app.allMetas.filter((m) => app.owner[m.id] === profileId && m.plugin === 'irc' && m.kind === 'server' && m.server).map((m) => m.server!))].sort(),
  );
  const channels = $derived(
    app.allMetas.filter((m) => app.owner[m.id] === profileId && m.plugin === 'irc' && m.kind === 'channel' && m.server === server).map((m) => m.local_variables.channel ?? m.short_name),
  );

  async function load() {
    if (!profileId) return;
    try {
      ignores = await invoke<Ignore[]>('ignores', { profileId });
    } catch (e) {
      error = String(e);
    }
  }
  $effect(() => {
    void profileId;
    ignores = null;
    error = null;
    load();
  });

  async function run(what: () => Promise<unknown>) {
    busy = true;
    error = null;
    try {
      await what();
      await new Promise((r) => setTimeout(r, 100));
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
    const m = mask.trim();
    if (!m) return;
    const ok = await run(() => invoke('add_ignore', { profileId, mask: regex ? `re:${m}` : m, server: server || null, channel: (server && channel) || null }));
    if (ok) {
      mask = '';
      channel = '';
    }
  }

  function remove(i: Ignore) {
    const what = wildcardMask(i.mask) ?? i.mask;
    app.ask = {
      title: `Stop ignoring ${what}?`,
      message: `What ${what} says ${scopeText(i.server, i.channel)} is shown again.`,
      confirmLabel: 'Stop ignoring',
      onConfirm: () => run(() => invoke('delete_ignore', { profileId, ignore: i })),
    };
  }
</script>

<WeechatPicker bind:profileId />
{#if profileId}
  <p class="hint">
    WeeChat hides what ignored nicks and hosts say (<code>/ignore</code>), in WeeChat and in every client. A nick's menu has <b>Ignore…</b> too.
  </p>
  {#if error}<p class="note error" data-ignores-error>{error}</p>{/if}
  {#if !ignores}
    <p class="hint">Asking WeeChat…</p>
  {:else}
    {#if !ignores.length}<p class="hint" data-ignores-none>Nobody is ignored.</p>{/if}
    {#each ignores as i (`${i.mask} ${i.server} ${i.channel}`)}
      {@const typed = wildcardMask(i.mask)}
      <div class="row" data-ignore={typed ?? i.mask}>
        <span
          ><b>{typed ?? i.mask}</b><small>{typed === null ? 'Regular expression · ' : ''}{scopeText(i.server, i.channel)}</small></span
        >
        <button class="btn" disabled={busy} onclick={() => remove(i)} data-ignore-delete>Stop ignoring</button>
      </div>
    {/each}

    <div class="form" data-ignore-form>
      <h4 class="sub">Ignore</h4>
      <label class="row">
        <span
          >Nick or mask<small
            >{regex
              ? 'A regular expression, matched against the nick and nick!user@host.'
              : 'A nick, or nick!user@host with * for any text (spam*, *!*@example.org).'}</small
          ></span
        >
        <input class="text" bind:value={mask} placeholder={regex ? '^bot[0-9]+$' : 'troll'} data-ignore-mask />
      </label>
      <label class="row">
        <span>Regular expression<small>Match with a regular expression instead of * wildcards.</small></span>
        <input type="checkbox" bind:checked={regex} data-ignore-regex />
      </label>
      <label class="row">
        <span>Network<small>Every network, or only one.</small></span>
        <select class="text" bind:value={server} data-ignore-server>
          <option value="">Every network</option>
          {#each servers as s (s)}<option value={s}>{s}</option>{/each}
        </select>
      </label>
      {#if server}
        <label class="row">
          <span>Channel<small>Empty for every channel and private messages on {server}.</small></span>
          <input class="text" bind:value={channel} list="ignore-channels" placeholder="#channel" data-ignore-channel />
          <datalist id="ignore-channels">{#each channels as c (c)}<option value={c}></option>{/each}</datalist>
        </label>
      {/if}
      <div class="row">
        <span></span>
        <button class="btn" disabled={busy || !mask.trim()} onclick={add} data-ignore-add>Ignore</button>
      </div>
    </div>
  {/if}
{/if}
