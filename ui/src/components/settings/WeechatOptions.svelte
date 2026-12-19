<script lang="ts">
  // Settings → WeeChat options: every option of a connected WeeChat (what /set and /fset
  // change), searched by words in its name; each with a control for its kind, Reset, and
  // WeeChat's own help for it. Changes are saved in WeeChat's configuration at once.
  import { invoke } from '@tauri-apps/api/core';
  import { app } from '../../lib/app.svelte';
  import type { OptionHelp, OptionValue } from '../../lib/types';
  import WeechatPicker from './WeechatPicker.svelte';

  const PAGE = 50;
  let profileId = $state<string | null>(null);
  let names = $state<string[] | null>(null);
  let filter = $state('');
  let limit = $state(PAGE);
  let values = $state<Record<string, OptionValue>>({});
  let help = $state<Record<string, OptionHelp | string>>({});
  let open = $state<Record<string, boolean>>({});
  let errors = $state<Record<string, string>>({});
  let loadError = $state<string | null>(null);

  $effect(() => {
    const id = profileId;
    names = null;
    values = {};
    help = {};
    loadError = null;
    if (!id) return;
    invoke<string[]>('option_names', { profileId: id, prefix: '' })
      .then((n) => profileId === id && (names = n))
      .catch((e) => (loadError = String(e)));
  });

  const words = $derived(filter.toLowerCase().split(/\s+/).filter(Boolean));
  const matches = $derived(names ? names.filter((n) => words.every((w) => n.toLowerCase().includes(w))) : []);
  const shown = $derived(matches.slice(0, limit));
  $effect(() => {
    void filter;
    limit = PAGE;
  });

  // The values of the options shown, asked for once each.
  let timer: ReturnType<typeof setTimeout> | undefined;
  $effect(() => {
    const id = profileId;
    const missing = shown.filter((n) => !(n in values));
    clearTimeout(timer);
    if (!id || !missing.length) return;
    timer = setTimeout(() => {
      invoke<OptionValue[]>('option_values', { profileId: id, names: missing })
        .then((vs) => {
          if (profileId !== id) return;
          values = { ...values, ...Object.fromEntries(vs.map((v) => [v.name, v])) };
        })
        .catch((e) => (loadError = String(e)));
    }, 150);
  });

  // The latest change of each option: an answer to an earlier one (a switch, then Reset at
  // once) is not shown over it.
  const changes: Record<string, number> = {};
  async function set(name: string, value: string | null) {
    const change = (changes[name] = (changes[name] ?? 0) + 1);
    errors = { ...errors, [name]: '' };
    // What the control shows now (it changed before asking), so that WeeChat's answer always
    // sets it, even an answer that is the value from before.
    const prev = values[name];
    if (prev && value !== null) values = { ...values, [name]: { ...prev, value } };
    try {
      const v = await invoke<OptionValue>('set_option', { profileId, name, value });
      if (changes[name] === change) values = { ...values, [name]: v };
    } catch (e) {
      if (changes[name] !== change) return;
      errors = { ...errors, [name]: String(e) };
      // Back to what WeeChat has.
      if (prev) values = { ...values, [name]: prev };
    }
  }

  // WeeChat's files: saved now, read again, and saved when WeeChat quits.
  const ON_EXIT = 'weechat.look.save_config_on_exit';
  let onExit = $state<OptionValue | null>(null);
  let filesBusy = $state(false);
  let filesDone = $state<string | null>(null);
  $effect(() => {
    const id = profileId;
    onExit = null;
    filesDone = null;
    if (!id) return;
    invoke<OptionValue[]>('option_values', { profileId: id, names: [ON_EXIT] })
      .then((v) => profileId === id && (onExit = v[0] ?? null))
      .catch(() => {});
  });

  async function files(action: 'save_config' | 'reload_config', done: string) {
    filesBusy = true;
    filesDone = null;
    loadError = null;
    try {
      await invoke(action, { profileId });
      filesDone = done;
      // What is shown may have changed: asked for again.
      if (action === 'reload_config') values = {};
    } catch (e) {
      loadError = String(e);
    }
    filesBusy = false;
  }

  function reload() {
    app.ask = {
      title: "Read WeeChat's files again?",
      message: 'WeeChat reads its settings from its files: any change made since they were last saved is lost (Blether saves its own changes at once).',
      confirmLabel: 'Read again',
      danger: true,
      onConfirm: () => files('reload_config', 'Read again from the files.'),
    };
  }

  async function setOnExit(on: boolean) {
    try {
      onExit = await invoke<OptionValue>('set_option', { profileId, name: ON_EXIT, value: on ? 'on' : 'off' });
    } catch (e) {
      loadError = String(e);
    }
  }

  async function toggleHelp(name: string) {
    open = { ...open, [name]: !open[name] };
    if (!open[name] || help[name]) return;
    try {
      help = { ...help, [name]: await invoke<OptionHelp>('option_help', { profileId, name }) };
    } catch (e) {
      help = { ...help, [name]: String(e) };
    }
  }
</script>

<WeechatPicker bind:profileId />
{#if profileId}
  <p class="hint">
    WeeChat's own settings, as <code>/set</code> and <code>/fset</code> change them. A change is saved in WeeChat at once; Reset sets an option
    back to its default (a network's options follow <code>irc.server_default</code> again).
  </p>
  <div class="row" data-weechat-files>
    <span
      >WeeChat's files<small
        >{filesDone ?? "Its settings, in files like weechat.conf and irc.conf: written now (/save), or read again (/reload)."}</small
      ></span
    >
    <span class="buttons">
      <button class="btn" disabled={filesBusy} onclick={() => files('save_config', 'Saved.')} data-weechat-save>Save now</button>
      <button class="btn" disabled={filesBusy} onclick={reload} data-weechat-reload>Read again…</button>
    </span>
  </div>
  {#if onExit}
    <label class="row" data-weechat-save-on-exit>
      <span>Save when WeeChat quits<small>Changes made in WeeChat itself are written to its files when it quits (<code>{ON_EXIT}</code>).</small></span>
      <input type="checkbox" checked={onExit.value === 'on'} onchange={(e) => setOnExit(e.currentTarget.checked)} />
    </label>
  {/if}
  <div class="row" data-options-search>
    <span>Search<small>{names ? `${matches.length} of ${names.length} options` : 'Asking WeeChat…'}</small></span>
    <input class="text" type="search" placeholder="irc.look nick colour" bind:value={filter} aria-label="Search options" data-options-filter />
  </div>
  {#if loadError}<p class="note error">{loadError}</p>{/if}
  {#each shown as name (name)}
    {@const v = values[name]}
    <div class="option" data-option={name}>
      <div class="row">
        <span class="opt-name"
          ><code>{name}</code>{#if v && v.value === null}<small class="inherit" data-option-default>Default (follows its default option)</small>{/if}</span
        >
        {#if !v}
          <span class="val">…</span>
        {:else if v.kind === 'boolean'}
          <input type="checkbox" checked={v.value === 'on'} onchange={(e) => set(name, e.currentTarget.checked ? 'on' : 'off')} aria-label={name} data-option-input />
        {:else if v.kind === 'enum'}
          <select class="text" value={v.value ?? ''} onchange={(e) => set(name, e.currentTarget.value)} aria-label={name} data-option-input>
            {#if v.value === null}<option value="">Default</option>{/if}
            {#each v.choices as c (c)}<option value={c}>{c}</option>{/each}
          </select>
        {:else}
          <input
            class="text"
            class:num={v.kind === 'integer'}
            type={v.kind === 'integer' ? 'number' : 'text'}
            value={v.value ?? ''}
            placeholder={v.value === null ? 'Default' : ''}
            onchange={(e) => set(name, e.currentTarget.value)}
            onkeydown={(e) => e.key === 'Enter' && e.currentTarget.blur()}
            aria-label={name}
            data-option-input
          />
        {/if}
        <span class="buttons">
          <button class="btn" onclick={() => toggleHelp(name)} aria-expanded={!!open[name]} title="WeeChat's help for this option" data-option-help>?</button>
          <button class="btn" disabled={!v || (v.nullable && v.value === null)} onclick={() => set(name, null)} data-option-reset>Reset</button>
        </span>
      </div>
      {#if errors[name]}<p class="note error" data-option-error>{errors[name]}</p>{/if}
      {#if open[name]}
        {@const h = help[name]}
        <div class="opt-help" data-option-helptext>
          {#if !h}
            …
          {:else if typeof h === 'string'}
            <span class="error">{h}</span>
          {:else}
            <p>{h.description}</p>
            <small>{h.kind}{h.values ? ` · ${h.values}` : ''} · default {h.default ?? 'undefined (follows its default option)'}</small>
          {/if}
        </div>
      {/if}
    </div>
  {/each}
  {#if matches.length > shown.length}
    <div class="row">
      <span><small>{matches.length - shown.length} more</small></span>
      <button class="btn" onclick={() => (limit += PAGE)} data-options-more>Show more</button>
    </div>
  {/if}
{/if}
