<script lang="ts">
  import { invoke } from '@tauri-apps/api/core';
  import { app } from '../../lib/app.svelte';
  import { chooseOpenPath, chooseSavePath } from '../../lib/dialogs';
  import type { Autostart, ConnectionInfo, ImportProfile, Prefs } from '../../lib/types';
  import { statusText } from '../../lib/status';
  import { ANDROID, platformText } from '../../lib/platform';
  import Service from './Service.svelte';
  import Toggles from './Toggles.svelte';
  import { TOGGLES } from './toggles';

  let { prefs = $bindable() }: { prefs: Prefs } = $props();

  // The relay's versions and scripts, while connected and the Connection section shows.
  let info = $state<ConnectionInfo | null>(null);
  let infoError = $state<string | null>(null);
  $effect(() => {
    if (app.status.state !== 'connected') return;
    void app.status.profile_id;
    infoError = null;
    app
      .connectionInfo()
      .then((i) => (info = i))
      .catch((e) => (infoError = String(e)));
  });
  const README = 'https://github.com/sekhnat/blether#readme';

  // Start at login (G25): the desktop's autostart entry, read each time the Connection section
  // shows (the desktop's own settings can remove it), not a preference.
  let autostart = $state<Autostart | null>(null);
  let autostartError = $state<string | null>(null);
  $effect(() => {
    // A Flatpak's autostart entry would be written inside its sandbox, where nothing reads it.
    if (ANDROID || app.sandboxed) return;
    invoke<Autostart>('autostart_status')
      .then((a) => (autostart = a))
      .catch((e) => (autostartError = String(e)));
  });
  // The app lock (Android): only with a screen lock to open it with.
  let lockError = $state<string | null>(null);
  async function setLock(value: string) {
    lockError = null;
    if (value !== 'off' && !(await invoke<boolean>('app_lock_available').catch(() => false))) {
      lockError = "Set a screen lock (a PIN, pattern or password) in Android's settings first.";
      return;
    }
    prefs.app_lock = value;
  }

  async function setAutostart(enabled: boolean, tray: boolean) {
    autostartError = null;
    try {
      autostart = await invoke<Autostart>('set_autostart', { enabled, tray });
    } catch (e) {
      autostartError = String(e);
      autostart = await invoke<Autostart>('autostart_status').catch(() => autostart);
    }
  }

  let historyDeleted = $state(false);
  function askDeleteHistory(profileId: string) {
    app.ask = {
      title: 'Delete the history of this connection?',
      message: platformText('Every message kept on this computer for this connection is deleted. What WeeChat holds stays.'),
      confirmLabel: 'Delete history',
      danger: true,
      onConfirm: () => {
        app
          .deleteHistory(profileId)
          .then(() => (historyDeleted = true))
          .catch(() => {});
      },
    };
  }

  // Export and import of settings (G22).
  let transferNote = $state<string | null>(null);
  let importing = $state<{
    path: string;
    profiles: ImportProfile[];
    replace: Record<string, boolean>;
    accept: Record<string, boolean>;
    prefs: boolean;
  } | null>(null);
  async function exportSettings() {
    transferNote = null;
    const path = await chooseSavePath('Export settings', 'blether-settings.json', [{ name: 'Settings', extensions: ['json'] }]);
    if (!path) return;
    try {
      await app.exportSettings(path);
      // Android's picker gives a content:// URI, which says nothing to the reader.
      transferNote = ANDROID ? 'Exported. Passwords are not in the file.' : `Exported to ${path}. Passwords are not in the file.`;
    } catch (e) {
      transferNote = String(e);
    }
  }
  async function chooseImport() {
    transferNote = null;
    const path = await chooseOpenPath('Import settings', [{ name: 'Settings', extensions: ['json'] }]);
    if (!path) return;
    try {
      const profiles = await app.importPreview(path);
      importing = { path, profiles, replace: {}, accept: {}, prefs: false };
    } catch (e) {
      transferNote = String(e);
    }
  }
  async function runImport() {
    if (!importing) return;
    const { path, profiles, replace, accept, prefs: withPrefs } = importing;
    const allowed = (p: ImportProfile) => p.risky_options.length === 0 || !!accept[p.id];
    try {
      await app.importSettings(
        path,
        profiles.filter((p) => p.exists && replace[p.id]).map((p) => p.id),
        profiles.filter((p) => p.risky_options.length > 0 && accept[p.id]).map((p) => p.id),
        withPrefs,
      );
      // The preferences shown follow the imported ones (else the next save would undo them).
      prefs = { ...app.prefs };
      const added = profiles.filter((p) => !p.exists && allowed(p)).length;
      const skipped = profiles.filter((p) => !allowed(p)).length;
      transferNote =
        `Imported: ${added} ${added === 1 ? 'connection' : 'connections'} added.` +
        (skipped ? ` ${skipped} with SSH options not accepted ${skipped === 1 ? 'was' : 'were'} left out.` : '');
    } catch (e) {
      transferNote = String(e);
    }
    importing = null;
  }
</script>

{#if app.status.state !== 'idle'}
  <section class="conn-info" data-connection-info>
    <h4>This connection</h4>
    <dl>
      <dt>Connection</dt>
      <dd data-info="profile">{app.profile?.name ?? '—'}</dd>
      <dt>State</dt>
      <dd data-info="state" title={app.status.message ?? undefined}>{statusText(app.status, { connected: 'Connected' })}</dd>
      {#if app.status.state === 'connected'}
        <dt>WeeChat</dt>
        <dd data-info="weechat">{info?.weechat_version ?? app.status.weechat_version ?? '—'}</dd>
        <dt>Relay API</dt>
        <dd data-info="relay">{info?.relay_api_version ?? '—'}</dd>
        <dt>Round trip</dt>
        <dd data-info="latency">{app.latency !== null ? `${app.latency} ms` : '—'}</dd>
      {/if}
    </dl>
    {#if app.status.state === 'reconnecting'}
      <div class="row">
        <span><small>{app.status.message ?? 'Blether tries again by itself.'}</small></span>
        <button class="btn" data-reconnect-now onclick={() => app.retryNow()}>Reconnect now</button>
      </div>
    {/if}
    {#if app.status.state === 'connected'}
      {#if infoError}
        <p class="note error">{infoError}</p>
      {:else if info}
        <details class="scripts" data-scripts>
          <summary>{info.scripts.length} {info.scripts.length === 1 ? 'script' : 'scripts'} loaded in WeeChat</summary>
          <ul>
            {#each info.scripts as sc (sc.name)}
              <li><b>{sc.name}</b> {sc.version}{#if sc.description}<small>{sc.description}</small>{/if}</li>
            {/each}
          </ul>
        </details>
      {/if}

    {/if}
    {#if app.profile}
      {@const p = app.profile}
      <label class="row" data-setting="history">
        <span
          >{platformText('Keep a history of messages on this computer')}<small
            >For this connection: every message seen is kept in history.db, to read while WeeChat is not reachable, to scroll and
            search further back than WeeChat keeps, and to fill the gap after a time away.</small
          ></span
        >
        <input type="checkbox" checked={!!p.history} onchange={(e) => app.setHistory(p.id, e.currentTarget.checked).catch(() => {})} />
      </label>
      <div class="row" data-setting="history_days">
        <span>Keep history for<small>For every connection. 0 = as long as the file exists.</small></span>
        <input
          class="text num"
          type="number"
          min="0"
          max="36500"
          aria-label="Days messages are kept"
          value={prefs.history_days}
          onchange={(e) => {
            const n = Math.round(Number(e.currentTarget.value));
            prefs.history_days = Number.isFinite(n) ? Math.max(0, Math.min(36500, n)) : 90;
          }}
        />
        <span class="val">days</span>
      </div>
      <div class="row" data-delete-history>
        <span>History<small>{historyDeleted ? 'Deleted.' : 'Remove the messages kept for this connection. Turning the history off keeps them.'}</small></span>
        <button class="btn" onclick={() => askDeleteHistory(p.id)}>Delete history</button>
      </div>
    {/if}
  </section>
{/if}
{#if !ANDROID && !app.sandboxed}
  {@const managed = app.settings.profiles.find((p) => p.target.type === 'managed')}
  {#if managed}<Service profileId={managed.id} />{/if}
{/if}
{#if autostart}
  {@const a = autostart}
  <label class="row" data-setting="autostart">
    <span
      >Start Blether when I log in<small
        >{autostartError ?? "Adds Blether to your desktop's autostart (~/.config/autostart), where your system settings can remove it too."}</small
      ></span
    >
    <input type="checkbox" checked={a.enabled} onchange={(e) => setAutostart(e.currentTarget.checked, a.tray)} />
  </label>
  {#if a.enabled}
    <label class="row" data-setting="autostart_tray">
      <span
        >Start in the tray<small
          >Starts hidden, connecting and notifying as usual; click the tray icon to open the window. Without a tray the window opens.</small
        ></span
      >
      <input type="checkbox" checked={a.tray} onchange={(e) => setAutostart(true, e.currentTarget.checked)} />
    </label>
  {/if}
{/if}
<Toggles bind:prefs list={TOGGLES.Connection} />
{#if ANDROID}
  <div class="row" data-setting="app_lock">
    <span
      >Lock Blether<small
        >{lockError ??
          "Your fingerprint or the phone's PIN opens it again, and Recents shows no picture of it. Immediately, or after this long off screen."}</small
      ></span
    >
    <div class="seg">
      {#each [['off', 'Off'], ['now', 'Immediately'], ['1m', '1 minute'], ['5m', '5 minutes']] as [v, label] (v)}
        <button class:on={prefs.app_lock === v} data-value={v} onclick={() => setLock(v)}>{label}</button>
      {/each}
    </div>
  </div>
{/if}
<div class="row" data-settings-transfer>
  <span
    >Settings file<small
      >{transferNote ??
        'Connections, pinned buffers, per-buffer settings, watched nicks and preferences, to keep or to move to another computer. Passwords are never in it.'}</small
    ></span
  >
  <span class="buttons">
    <button class="btn" onclick={exportSettings} data-export-settings>Export…</button>
    <button class="btn" onclick={chooseImport} data-import-settings>Import…</button>
  </span>
</div>
{#if importing}
  {@const imp = importing}
  <section class="import" data-import>
    {#each imp.profiles as p (p.id)}
      <label class="row" data-import-profile={p.name}>
        <span
          >{p.name}<small class="target">{p.target}</small><small
            >{p.exists ? 'Already here: tick to replace it with the one in the file.' : 'New: added.'}</small
          ></span
        >
        {#if p.exists}
          <input type="checkbox" bind:checked={imp.replace[p.id]} />
        {/if}
      </label>
      {#if p.risky_options.length}
        <label class="row risky" data-import-risky={p.name}>
          <span
            >Use its SSH options<small
              >These can run commands on this computer or give the server access to it. Only import them from a file you
              trust; without them, this connection is left out.</small
            >{#each p.risky_options as o (o)}<code>{o}</code>{/each}</span
          >
          <input type="checkbox" bind:checked={imp.accept[p.id]} />
        </label>
      {/if}
    {/each}
    <label class="row" data-import-prefs>
      <span>Replace my preferences<small>Appearance, notifications, messages and the rest, with those in the file.</small></span>
      <input type="checkbox" bind:checked={imp.prefs} />
    </label>
    <div class="row">
      <span></span>
      <span class="buttons">
        <button class="btn" onclick={() => (importing = null)}>Cancel</button>
        <button class="btn primary" onclick={runImport} data-import-run>Import</button>
      </span>
    </div>
  </section>
{/if}
