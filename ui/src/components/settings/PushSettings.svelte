<script lang="ts">
  // Push notifications without a constant connection (A1, Android): a UnifiedPush distributor
  // (ntfy, for example) gives Blether an address; a WeeChat trigger posts to it on each
  // highlight or private message, with no text; the push wakes Blether, which connects
  // briefly and notifies what arrived.
  import { invoke } from '@tauri-apps/api/core';
  import { openUrl } from '@tauri-apps/plugin-opener';
  import { app } from '../../lib/app.svelte';
  import type { Prefs } from '../../lib/types';

  // Off by default: then the setup is hidden (unless a registration is left to turn off) and
  // Android ignores pushes.
  let { prefs = $bindable() }: { prefs: Prefs } = $props();
  const staying = $derived(prefs.background_connection);

  type Push = {
    distributors: { id: string; name: string }[];
    distributor: string | null;
    endpoint: string | null;
    id: string | null;
    configured: string | null;
    failed: string | null;
    last_push?: number;
  };
  let push = $state<Push | null>(null);
  let error = $state<string | null>(null);
  let busy = $state(false);
  let picked = $state('');

  async function refresh() {
    try {
      push = await invoke<Push>('push_state');
      if (!picked) picked = push.distributor ?? push.distributors[0]?.id ?? '';
    } catch (e) {
      error = String(e);
    }
  }
  // Read now and every two seconds while shown: the address and pushes arrive on their own.
  $effect(() => {
    refresh();
    const t = setInterval(refresh, 2000);
    return () => clearInterval(t);
  });

  async function run(command: string, args: Record<string, unknown> = {}) {
    error = null;
    busy = true;
    try {
      await invoke(command, args);
    } catch (e) {
      error = String(e);
    } finally {
      busy = false;
      await refresh();
    }
  }

  const registered = $derived(!!push?.distributor && !!push?.endpoint);
  const setUp = $derived(registered && push?.configured === push?.endpoint);
  const time = (ms: number) => new Date(ms).toLocaleTimeString([], { hour: '2-digit', minute: '2-digit', second: '2-digit' });
  const status = $derived.by(() => {
    if (!push) return 'Checking…';
    if (!push.distributors.length) return 'Needs a UnifiedPush distributor app, such as ntfy, installed on this phone.';
    if (push.failed) return `The distributor could not register Blether (${push.failed.toLowerCase().replaceAll('_', ' ')}).`;
    if (!push.distributor) return 'Choose the distributor that delivers the pushes.';
    if (!push.endpoint) return 'Waiting for an address from the distributor…';
    if (push.configured && push.configured !== push.endpoint) return 'The distributor gave a new address: set WeeChat up again.';
    if (!setUp) return 'Now add the trigger to WeeChat (it needs curl, and to reach the push server).';
    return push.last_push ? `On. Last push at ${time(push.last_push)}.` : 'On. No push received yet: try Send test.';
  });
</script>

<p class="group">Push notifications</p>
<label class="row" data-setting="push_notifications">
  <span
    >Notify without staying connected<small
      >{staying
        ? 'Not needed while “Stay connected in the background” is on.'
        : 'Through a push app such as ntfy: WeeChat pings this phone on each highlight or private message, with no message text; Blether connects briefly and shows them. ntfy.sh allows 250 pushes a day: a busy WeeChat may need its own ntfy server.'}</small
    ></span
  >
  <input type="checkbox" bind:checked={prefs.push_notifications} />
</label>
{#if prefs.push_notifications || registered}
  <div class="row" data-push data-push-state={setUp ? 'on' : registered ? 'registered' : push?.distributors.length ? 'off' : 'none'}>
    <span
      >Status<small data-push-status
        >{error ?? (prefs.push_notifications ? status : 'Off: pushes are ignored. Turn off below to remove WeeChat’s trigger too.')}</small
      ></span
    >
  </div>
{/if}
{#if !(prefs.push_notifications || registered)}
  <!-- Off: nothing more. -->
{:else if push && !push.distributors.length}
  <div class="row">
    <span></span>
    <button class="btn" data-push-get-ntfy onclick={() => openUrl('https://ntfy.sh/docs/subscribe/phone/').catch(() => {})}>Get ntfy</button>
  </div>
{:else if push}
  <div class="row" data-push-distributor>
    <span>Distributor</span>
    {#if registered}
      <span class="val">{push.distributors.find((d) => d.id === push?.distributor)?.name ?? push.distributor}</span>
    {:else}
      <select class="text" aria-label="Distributor" bind:value={picked} disabled={busy}>
        {#each push.distributors as d (d.id)}
          <option value={d.id}>{d.name}</option>
        {/each}
      </select>
      <button class="btn" data-push-register disabled={busy || !picked} onclick={() => run('push_register', { distributor: picked })}>Use</button>
    {/if}
  </div>
  {#if registered}
    <div class="row">
      <span>WeeChat<small>{app.connected ? '' : 'Connect to set WeeChat up.'}</small></span>
      <span class="buttons">
        <button class="btn" class:primary={!setUp} data-push-setup disabled={busy || !app.connected} onclick={() => run('push_setup')}
          >{setUp ? 'Set up again' : 'Set up in WeeChat'}</button
        >
        <button class="btn" data-push-test disabled={busy || !app.connected || !setUp} onclick={() => run('push_test')}>Send test</button>
        <button class="btn" data-push-remove disabled={busy} onclick={() => run('push_remove')}>Turn off</button>
      </span>
    </div>
  {/if}
{/if}

<style>
  .buttons {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
    justify-content: flex-end;
  }
</style>
