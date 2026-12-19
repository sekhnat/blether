<script lang="ts">
  // Settings → Aliases: WeeChat's aliases (/alias), commands of one's own: listed and searched,
  // added, edited (renamed too), deleted, and WeeChat's defaults restored.
  import { invoke } from '@tauri-apps/api/core';
  import { app } from '../../lib/app.svelte';
  import { commandHelp } from '../../lib/command-help.svelte';
  import type { Alias } from '../../lib/types';
  import WeechatPicker from './WeechatPicker.svelte';

  let profileId = $state<string | null>(null);
  let aliases = $state<Alias[] | null>(null);
  let error = $state<string | null>(null);
  let busy = $state(false);
  let search = $state('');
  let form = $state<{ alias: Alias; completion: string; old: string | null } | null>(null);
  let formError = $state<string | null>(null);

  async function load() {
    if (!profileId) return;
    try {
      aliases = await invoke<Alias[]>('aliases', { profileId });
    } catch (e) {
      error = String(e);
    }
  }
  $effect(() => {
    void profileId;
    aliases = null;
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

  function edit(a: Alias | null) {
    formError = null;
    const alias = a ? { ...a } : { name: '', command: '/', completion: null };
    form = { alias, completion: alias.completion ?? '', old: a?.name ?? null };
  }

  async function save() {
    if (!form) return;
    busy = true;
    formError = null;
    try {
      const alias = { ...form.alias, name: form.alias.name.trim().replace(/^\//, ''), completion: form.completion.trim() || null };
      await invoke('save_alias', { profileId, alias, old: form.old });
      form = null;
      await new Promise((r) => setTimeout(r, 150));
      await load();
    } catch (e) {
      formError = String(e);
    }
    busy = false;
  }

  function remove(a: Alias) {
    app.ask = {
      title: `Delete /${a.name}?`,
      message: `/${a.name} no longer runs ${a.command}.`,
      confirmLabel: 'Delete',
      danger: true,
      onConfirm: () => run(() => invoke('delete_alias', { profileId, name: a.name })),
    };
  }

  const words = $derived(search.toLowerCase().split(/\s+/).filter(Boolean));
  const shown = $derived((aliases ?? []).filter((a) => words.every((w) => a.name.toLowerCase().includes(w) || a.command.toLowerCase().includes(w))));
  /** The first command an alias runs (`/say hi;/away` → `say`), for its help. */
  const firstCommand = (command: string) => command.trim().replace(/^\//, '').split(/[\s;]/)[0] || null;
  const help = $derived(form ? commandHelp(firstCommand(form.alias.command)) : null);
</script>

<WeechatPicker bind:profileId />
{#if profileId}
  <p class="hint">
    Commands of your own (<code>/alias</code>): <code>/j #rust</code> runs <code>/join #rust</code>. In what an alias runs, <code>$1</code>,
    <code>$2</code>… are its arguments, <code>$*</code> all of them, and <code>;</code> separates several commands.
  </p>
  {#if error}<p class="note error" data-aliases-error>{error}</p>{/if}
  {#if !aliases}
    <p class="hint">Asking WeeChat…</p>
  {:else}
    {#if form}
      <div class="form" data-alias-form>
        <h4 class="sub">{form.old ? `Edit /${form.old}` : 'New alias'}</h4>
        <label class="row">
          <span>Name<small>Typed with a / first; one word.</small></span>
          <input class="text" bind:value={form.alias.name} placeholder="hi" data-alias-name />
        </label>
        <label class="row">
          <span>Runs<small>A command, or several separated by <code>;</code>.</small></span>
          <input class="text" bind:value={form.alias.command} placeholder="/say hello $1" data-alias-command />
        </label>
        {#if help}
          <div class="opt-help" data-alias-help>
            <p><code>/{firstCommand(form.alias.command)}</code>: {help.description}</p>
            {#each help.args.slice(0, 4) as a (a)}<small><code>{a}</code></small><br />{/each}
          </div>
        {/if}
        <label class="row">
          <span>Completion<small>How Tab completes its arguments (<code>%(nicks)</code>, <code>%%join</code> as /join's); empty: as the command's.</small></span>
          <input class="text" bind:value={form.completion} placeholder="%(nicks)" data-alias-completion />
        </label>
        {#if formError}<p class="note error" data-alias-form-error>{formError}</p>{/if}
        <div class="row">
          <span></span>
          <span class="buttons">
            <button class="btn" onclick={() => (form = null)}>Cancel</button>
            <button class="btn" disabled={busy || !form.alias.name.trim() || !form.alias.command.trim()} onclick={save} data-alias-save>Save</button>
          </span>
        </div>
      </div>
    {:else}
      <div class="row">
        <span>Add an alias<small>A short name for a command, or for several.</small></span>
        <button class="btn" onclick={() => edit(null)} data-alias-add>Add an alias…</button>
      </div>
    {/if}
    <div class="row">
      <span>Search<small>{shown.length} of {aliases.length} aliases</small></span>
      <input class="text" type="search" bind:value={search} placeholder="join" aria-label="Search aliases" data-aliases-search />
    </div>
    {#each shown as a (a.name)}
      <div class="row" data-alias={a.name}>
        <span><b>/{a.name}</b><small><code>{a.command}</code>{a.completion ? ` · completes ${a.completion}` : ''}</small></span>
        <span class="buttons">
          <button class="btn" disabled={busy} onclick={() => edit(a)} data-alias-edit>Edit…</button>
          <button class="btn danger" disabled={busy} onclick={() => remove(a)} data-alias-delete>Delete</button>
        </span>
      </div>
    {/each}
    <div class="row">
      <span>WeeChat's own aliases<small>Add back those of WeeChat's default aliases that were deleted (<code>/alias missing</code>).</small></span>
      <button class="btn" disabled={busy} onclick={() => run(() => invoke('restore_aliases', { profileId }))} data-aliases-restore>Restore</button>
    </div>
  {/if}
{/if}
