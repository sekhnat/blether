<script lang="ts">
  // Settings → Logs: WeeChat's logs (the logger plugin): whether buffers keep a log, how much of
  // each (per buffer, network or plugin), where the files go, their names and rotation; the
  // built-in WeeChat's log folder opened.
  import { invoke } from '@tauri-apps/api/core';
  import { app } from '../../lib/app.svelte';
  import { ANDROID } from '../../lib/platform';
  import type { OptionValue } from '../../lib/types';
  import WeechatPicker from './WeechatPicker.svelte';

  const FILE = ['auto_log', 'path', 'mask', 'time_format', 'rotation_size_max', 'rotation_compression_type', 'rotation_compression_level'].map(
    (o) => `logger.file.${o}`,
  );
  const LEVELS: [number, string][] = [
    [0, 'Nothing'],
    [1, 'Messages'],
    [2, 'Messages and nick changes'],
    [3, 'Messages, nick changes and server messages'],
    [4, '… and joins, parts and quits'],
    [9, 'Everything'],
  ];

  let profileId = $state<string | null>(null);
  let file = $state<Record<string, OptionValue>>({});
  let levels = $state<OptionValue[] | null>(null);
  let edits = $state<Record<string, string>>({});
  let error = $state<string | null>(null);
  let busy = $state(false);
  let buffer = $state(app.logsBuffer ?? '');
  let level = $state('1');
  let opened = $state<string | null>(null);
  app.logsBuffer = null;

  async function load() {
    if (!profileId) return;
    try {
      const values = await invoke<OptionValue[]>('option_values', { profileId, names: FILE });
      file = Object.fromEntries(values.map((v) => [v.name, v]));
      edits = Object.fromEntries(values.map((v) => [v.name, v.value ?? '']));
      const names = await invoke<string[]>('option_names', { profileId, prefix: 'logger.level.' });
      levels = names.length ? await invoke<OptionValue[]>('option_values', { profileId, names }) : [];
    } catch (e) {
      error = String(e);
    }
  }
  $effect(() => {
    void profileId;
    file = {};
    levels = null;
    error = null;
    opened = null;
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

  const set = (name: string, value: string) => run(() => invoke('set_option', { profileId, name, value }));
  const setLevel = (b: string, l: number | null) => run(() => invoke('set_log_level', { profileId, buffer: b, level: l }));
  const levelText = (v: string | null) => LEVELS.find(([n]) => String(n) === v)?.[1] ?? `Level ${v}`;

  /** The buffers of this WeeChat, and the networks and plugins they belong to, to pick from. */
  const buffers = $derived.by(() => {
    const names = new Set<string>();
    for (const m of app.allMetas.filter((m) => app.owner[m.id] === profileId)) {
      names.add(m.name);
      const parts = m.name.split('.');
      if (parts.length > 2) names.add(parts.slice(0, 2).join('.'));
      names.add(parts[0]);
    }
    return [...names].sort();
  });
  const builtIn = $derived(!ANDROID && app.profileById(profileId ?? '')?.target.type === 'managed');

  async function openFolder() {
    error = null;
    try {
      opened = await invoke<string>('open_log_folder', { profileId });
    } catch (e) {
      error = String(e);
    }
  }
</script>

<WeechatPicker bind:profileId />
{#if profileId}
  <p class="hint">
    WeeChat writes the buffers it logs to files on the computer it runs on (the logger plugin). Blether's own history on this computer is in Settings
    → Connection.
  </p>
  {#if error}<p class="note error" data-logs-error>{error}</p>{/if}
  {#if !levels}
    <p class="hint">Asking WeeChat…</p>
  {:else}
    {@const auto = file['logger.file.auto_log']}
    {#if auto}
      <label class="row" data-logs-auto>
        <span>Keep logs<small>Every buffer, unless its level below is “Nothing” (<code>logger.file.auto_log</code>).</small></span>
        <input type="checkbox" checked={auto.value === 'on'} disabled={busy} onchange={(e) => set(auto.name, e.currentTarget.checked ? 'on' : 'off')} />
      </label>
    {/if}

    <h4 class="sub">How much, per buffer</h4>
    <p class="hint">A level for a buffer, a network (<code>irc.libera</code>) or a plugin (<code>irc</code>) applies to the buffers within it.</p>
    {#each levels as l (l.name)}
      {@const b = l.name.slice('logger.level.'.length)}
      <div class="row" data-log-level={b}>
        <span><b>{b}</b><small>{levelText(l.value)}</small></span>
        <span class="buttons">
          <select class="text" value={l.value ?? ''} disabled={busy} onchange={(e) => setLevel(b, Number(e.currentTarget.value))} aria-label="Level of {b}">
            {#each LEVELS as [n, text] (n)}<option value={String(n)}>{text}</option>{/each}
          </select>
          <button class="btn" disabled={busy} onclick={() => setLevel(b, null)} data-log-level-remove>Remove</button>
        </span>
      </div>
    {/each}
    <div class="row stack">
      <span>Set a level<small>For a buffer, a network or a plugin.</small></span>
      <span class="buttons">
        <input class="text" bind:value={buffer} list="log-buffers" placeholder="irc.libera.#rust" aria-label="Buffer" data-log-buffer />
        <datalist id="log-buffers">{#each buffers as b (b)}<option value={b}></option>{/each}</datalist>
        <select class="text" bind:value={level} aria-label="Level" data-log-level-new>
          {#each LEVELS as [n, text] (n)}<option value={String(n)}>{text}</option>{/each}
        </select>
        <button class="btn" disabled={busy || !buffer.trim()} onclick={() => setLevel(buffer.trim(), Number(level))} data-log-level-add>Set</button>
      </span>
    </div>

    <h4 class="sub">Files</h4>
    {#each [['logger.file.path', 'Folder', 'Where the files go (${weechat_data_dir} is WeeChat\'s folder).'], ['logger.file.mask', 'File names', '$plugin.$name.weechatlog; dates as %Y-%m-%d make one file a day.'], ['logger.file.time_format', 'Time of each line', 'As strftime: %Y-%m-%d %H:%M:%S.'], ['logger.file.rotation_size_max', 'Rotate at', 'A size (50m, 1g) after which a file is rotated; 0: never.']] as [name, label, help] (name)}
      {#if file[name]}
        <label class="row" data-log-file={name}>
          <span>{label}<small>{help}</small></span>
          <span class="buttons">
            <input class="text" bind:value={edits[name]} />
            <button class="btn" disabled={busy || edits[name] === (file[name].value ?? '')} onclick={() => set(name, edits[name])} data-log-file-save>Save</button>
          </span>
        </label>
      {/if}
    {/each}
    {#if file['logger.file.rotation_compression_type']}
      {@const c = file['logger.file.rotation_compression_type']}
      <label class="row" data-log-compression>
        <span>Rotated files<small>Compressed or not.</small></span>
        <select class="text" value={c.value ?? 'none'} disabled={busy} onchange={(e) => set(c.name, e.currentTarget.value)}>
          {#each c.choices as choice (choice)}<option value={choice}>{choice === 'none' ? 'Not compressed' : choice}</option>{/each}
        </select>
      </label>
    {/if}
    {#if builtIn}
      <div class="row" data-logs-open>
        <span>The built-in WeeChat's logs<small>{opened ?? 'On this computer.'}</small></span>
        <button class="btn" onclick={openFolder} data-logs-open-folder>Open the folder</button>
      </div>
    {/if}
  {/if}
{/if}
