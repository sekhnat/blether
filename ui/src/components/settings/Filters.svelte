<script lang="ts">
  // Settings → Filters: WeeChat's filters (/filter), which hide lines by their tags or text in
  // some buffers, here as in WeeChat: listed, switched on and off, added, edited and deleted.
  import { invoke } from '@tauri-apps/api/core';
  import { app } from '../../lib/app.svelte';
  import type { Filter, Filters } from '../../lib/types';
  import WeechatPicker from './WeechatPicker.svelte';

  let profileId = $state<string | null>(null);
  let filters = $state<Filters | null>(null);
  let error = $state<string | null>(null);
  let busy = $state(false);
  /** The form: a filter being added (`old` null) or edited. */
  let form = $state<{ filter: Filter; old: string | null; buffers: string } | null>(null);
  let formError = $state<string | null>(null);

  /** Ready-made filters, as WeeChat's documentation suggests them. */
  const PRESETS: { label: string; filter: Filter }[] = [
    {
      label: 'Hide joins, parts and quits of people who did not speak lately',
      filter: { name: 'irc_smart', enabled: true, buffers: ['irc.*'], tags: 'irc_smart_filter', regex: '*' },
    },
    {
      label: 'Hide every join, part and quit',
      filter: { name: 'joinquit', enabled: true, buffers: ['irc.*'], tags: 'irc_join,irc_part,irc_quit', regex: '*' },
    },
    { label: 'Hide nick changes', filter: { name: 'nicks', enabled: true, buffers: ['irc.*'], tags: 'irc_nick', regex: '*' } },
  ];

  async function load() {
    if (!profileId) return;
    try {
      filters = await invoke<Filters>('filters', { profileId });
    } catch (e) {
      error = String(e);
    }
  }
  $effect(() => {
    void profileId;
    filters = null;
    error = null;
    form = null;
    load();
  });

  async function run(what: () => Promise<unknown>) {
    busy = true;
    error = null;
    try {
      await what();
      await load();
    } catch (e) {
      error = String(e);
    }
    busy = false;
  }

  const act = (action: 'enable' | 'disable' | 'delete', name: string) => run(() => invoke('filter_action', { profileId, action, name }));

  function remove(f: Filter) {
    app.ask = {
      title: `Delete the filter ${f.name}?`,
      message: 'The lines it hides are shown again, in WeeChat and in every client.',
      confirmLabel: 'Delete',
      danger: true,
      onConfirm: () => act('delete', f.name),
    };
  }

  function edit(f: Filter | null) {
    formError = null;
    const filter = f ? { ...f } : { name: '', enabled: true, buffers: ['*'], tags: '', regex: '' };
    form = { filter, old: f?.name ?? null, buffers: filter.buffers.join(', ') };
  }

  async function save() {
    if (!form) return;
    const filter = { ...form.filter, buffers: form.buffers.split(',').map((b) => b.trim()).filter(Boolean) };
    formError = null;
    busy = true;
    try {
      await invoke('save_filter', { profileId, filter, old: form.old });
      form = null;
      await load();
    } catch (e) {
      formError = String(e);
    }
    busy = false;
  }

  /** What a filter does, in words. */
  function describe(f: Filter): string {
    const where = f.buffers.length === 0 || (f.buffers.length === 1 && f.buffers[0] === '*') ? 'every buffer' : f.buffers.join(', ');
    const tags = f.tags && f.tags !== '*' ? `lines tagged ${f.tags}` : 'lines';
    const text = f.regex && f.regex !== '*' ? (f.regex.startsWith('!') ? ` not matching ${f.regex.slice(1)}` : ` matching ${f.regex}`) : '';
    return `Hides ${tags}${text} in ${where}`;
  }
  const taken = (name: string) => !!filters?.filters.some((f) => f.name === name);
</script>

<WeechatPicker bind:profileId />
{#if profileId}
  <p class="hint">
    WeeChat's filters (<code>/filter</code>) hide lines by their tags or text, in WeeChat and in every client. Blether hides them too (or dims them,
    in Settings → Messages).
  </p>
  {#if error}<p class="note error" data-filters-error>{error}</p>{/if}
  {#if !filters}
    <p class="hint">Asking WeeChat…</p>
  {:else}
    <div class="row" data-filtering>
      <span
        >Filtering<small
          >{filters.enabled === false ? 'Off: every filter is ignored and all lines are shown.' : 'Filters that are switched on hide their lines.'}</small
        ></span
      >
      {#if filters.enabled === null}
        <span class="buttons">
          <button class="btn" disabled={busy} onclick={() => run(() => invoke('set_filtering', { profileId, on: true }))}>Turn on</button>
          <button class="btn" disabled={busy} onclick={() => run(() => invoke('set_filtering', { profileId, on: false }))}>Turn off</button>
        </span>
      {:else}
        <input
          type="checkbox"
          checked={filters.enabled}
          disabled={busy}
          onchange={(e) => run(() => invoke('set_filtering', { profileId, on: e.currentTarget.checked }))}
          aria-label="Filtering"
          data-filtering-switch
        />
      {/if}
    </div>

    <h4 class="sub">Filters</h4>
    {#if !filters.filters.length}<p class="hint" data-filters-none>No filter yet.</p>{/if}
    {#each filters.filters as f (f.name)}
      <div class="row" data-filter={f.name}>
        <span><b>{f.name}</b><small>{describe(f)}</small></span>
        <span class="buttons">
          <input
            type="checkbox"
            checked={f.enabled}
            disabled={busy}
            onchange={(e) => act(e.currentTarget.checked ? 'enable' : 'disable', f.name)}
            aria-label={`Filter ${f.name} on`}
            data-filter-switch
          />
          <button class="btn" disabled={busy} onclick={() => edit(f)} data-filter-edit>Edit…</button>
          <button class="btn danger" disabled={busy} onclick={() => remove(f)} data-filter-delete>Delete</button>
        </span>
      </div>
    {/each}

    {#if form}
      <div class="form" data-filter-form>
        <h4 class="sub">{form.old ? `Edit ${form.old}` : 'New filter'}</h4>
        <label class="row">
          <span>Name<small>One word.</small></span>
          <input class="text" bind:value={form.filter.name} placeholder="joinquit" data-filter-name />
        </label>
        <label class="row">
          <span
            >Buffers<small
              ><code>*</code> for all, <code>irc.libera.*</code> for one network, <code>irc.libera.#rust</code> for a channel; separated by commas,
              <code>!</code> before one leaves it out.</small
            ></span
          >
          <input class="text" bind:value={form.buffers} placeholder="*" data-filter-buffers />
        </label>
        <label class="row">
          <span
            >Tags<small
              >The lines' tags, separated by commas (<code>irc_join,irc_part</code>); <code>+</code> between tags that must all be there; empty for
              any line.</small
            ></span
          >
          <input class="text" bind:value={form.filter.tags} placeholder="irc_join,irc_part,irc_quit" data-filter-tags />
        </label>
        <label class="row">
          <span
            >Text<small
              >A regular expression the line matches (empty for any); <code>!</code> first for lines that do not match; <code>\t</code> separates
              the nick from the message.</small
            ></span
          >
          <input class="text" bind:value={form.filter.regex} placeholder="^bot\t" data-filter-regex />
        </label>
        {#if formError}<p class="note error" data-filter-form-error>{formError}</p>{/if}
        <div class="row">
          <span></span>
          <span class="buttons">
            <button class="btn" onclick={() => (form = null)}>Cancel</button>
            <button class="btn" disabled={busy || !form.filter.name.trim()} onclick={save} data-filter-save>Save</button>
          </span>
        </div>
      </div>
    {:else}
      <div class="row">
        <span>Add a filter<small>By buffer, tags and text, as <code>/filter add</code>.</small></span>
        <button class="btn" onclick={() => edit(null)} data-filter-add>Add a filter…</button>
      </div>
      {#each PRESETS.filter((p) => !taken(p.filter.name)) as p (p.filter.name)}
        <div class="row" data-filter-preset={p.filter.name}>
          <span>{p.label}<small><code>{p.filter.tags}</code> in <code>{p.filter.buffers.join(',')}</code></small></span>
          <button class="btn" disabled={busy} onclick={() => run(() => invoke('save_filter', { profileId, filter: p.filter, old: null }))}>Add</button>
        </div>
      {/each}
    {/if}
  {/if}
{/if}
