<script lang="ts">
  // Settings → Connection, for the built-in WeeChat: its systemd user service (running or not,
  // since when, the version installed and the one running), Start, Stop, Restart, start at
  // login, and its log.
  import { app } from '../../lib/app.svelte';
  import type { ManagedStatus } from '../../lib/types';

  let { profileId }: { profileId: string } = $props();

  let status = $state<ManagedStatus | null>(null);
  let error = $state<string | null>(null);
  let busy = $state(false);
  let log = $state<string | null>(null);

  async function refresh() {
    try {
      status = await app.managedStatus();
    } catch (e) {
      error = String(e);
    }
  }
  $effect(() => {
    // Again when the connection's state changes (a restart, a stop).
    void app.conns.find((c) => c.profileId === profileId)?.status.state;
    refresh();
  });

  const conn = $derived(app.conns.find((c) => c.profileId === profileId));
  /** The version running, as the connected WeeChat says. */
  const running = $derived(conn?.status.state === 'connected' ? (conn.status.weechat_version ?? null) : null);
  /** `weechat-headless --version` can print more than the number. */
  const installed = $derived(status?.weechat_version?.split(/\s+/)[0] ?? null);
  const updated = $derived(!!running && !!installed && running !== installed);

  async function act(action: 'start' | 'stop' | 'restart' | 'enable' | 'disable') {
    busy = true;
    error = null;
    try {
      status = await app.managedService(action, profileId);
      if (log !== null) await showLog();
    } catch (e) {
      error = String(e);
      await refresh();
    }
    busy = false;
  }

  async function showLog() {
    try {
      log = (await app.managedLog()) || 'Nothing in the journal yet.';
    } catch (e) {
      log = String(e);
    }
  }

  const since = (t: number) => new Date(t * 1000).toLocaleString();
</script>

<section class="conn-info" data-service>
  <h4>Built-in WeeChat</h4>
  {#if status}
    <dl>
      <dt>Service</dt>
      <dd data-service-state>{status.active ? `Running${status.since ? ` since ${since(status.since)}` : ''}` : 'Stopped'}</dd>
      <dt>Installed</dt>
      <dd data-service-version>{installed ?? 'weechat-headless not found'}</dd>
      {#if running}
        <dt>Running</dt>
        <dd>{running}</dd>
      {/if}
      <dt>Folder</dt>
      <dd>{status.dir}</dd>
    </dl>
    {#if updated}
      <div class="row" data-service-update>
        <span
          >WeeChat {installed} is installed<small
            >The built-in WeeChat still runs {running}. Restarting runs the new version and keeps the IRC connections (WeeChat's /upgrade).</small
          ></span
        >
        <button class="btn" disabled={busy} onclick={() => act('restart')} data-service-upgrade>Restart into {installed}</button>
      </div>
    {/if}
    <div class="row">
      <span
        >Run it<small
          >{status.active
            ? 'Restart keeps the IRC connections (WeeChat\'s /upgrade). Stop disconnects Blether from it too.'
            : 'Start runs it again and connects Blether to it.'}</small
        ></span
      >
      <span class="buttons">
        {#if status.active}
          <button class="btn" disabled={busy} onclick={() => act('restart')} data-service-restart>Restart</button>
          <button class="btn danger" disabled={busy} onclick={() => act('stop')} data-service-stop>Stop</button>
        {:else}
          <button class="btn" disabled={busy} onclick={() => act('start')} data-service-start>Start</button>
        {/if}
      </span>
    </div>
    <label class="row" data-service-enabled>
      <span>Start it when I log in<small>WeeChat runs from login, Blether open or not (the systemd user service {status.unit}).</small></span>
      <input type="checkbox" checked={status.enabled} disabled={busy} onchange={(e) => act(e.currentTarget.checked ? 'enable' : 'disable')} />
    </label>
    <div class="row">
      <span>Log<small>What systemd and WeeChat printed (journalctl --user -u {status.unit}).</small></span>
      <button class="btn" onclick={() => (log === null ? showLog() : (log = null))} data-service-log-toggle>{log === null ? 'Show log' : 'Hide log'}</button>
    </div>
    {#if log !== null}<pre class="service-log" data-service-log>{log}</pre>{/if}
  {/if}
  {#if error}<p class="note error" data-service-error>{error}</p>{/if}
</section>
