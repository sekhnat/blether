<script lang="ts">
  // Settings → Scripts: the scripts of a connected WeeChat, loaded or installed, and those of
  // WeeChat's repository (weechat.org) to install, as WeeChat's /script does.
  import { invoke } from '@tauri-apps/api/core';
  import type { RepoScript, Scripts } from '../../lib/types';
  import WeechatPicker from './WeechatPicker.svelte';

  const PAGE = 50;
  let profileId = $state<string | null>(null);
  let scripts = $state<Scripts | null>(null);
  let error = $state<string | null>(null);
  let busy = $state<Record<string, boolean>>({});
  let repo = $state<RepoScript[] | null>(null);
  let repoLoading = $state(false);
  let filter = $state('');
  let limit = $state(PAGE);

  async function load() {
    if (!profileId) return;
    try {
      scripts = await invoke<Scripts>('scripts', { profileId });
    } catch (e) {
      error = String(e);
    }
  }
  $effect(() => {
    void profileId;
    scripts = null;
    repo = null;
    error = null;
    load();
  });

  /** `name.py` → `name`: how /api/scripts and the repository name the same script. */
  const loadedNames = $derived(new Set(scripts?.loaded.map((s) => s.name) ?? []));
  const isLoaded = (name: string) => loadedNames.has(name);
  const isInstalled = (name: string) => !!scripts?.installed.includes(name);
  const notLoaded = $derived(scripts?.installed.filter((n) => !isLoaded(n)) ?? []);

  async function act(action: 'install' | 'remove' | 'load' | 'unload' | 'reload', name: string) {
    busy = { ...busy, [name]: true };
    error = null;
    const before = JSON.stringify(scripts);
    try {
      await invoke('script_action', { profileId, action, name });
      // WeeChat installs in the background (a download): wait for the change, a while.
      for (let i = 0; i < 20; i++) {
        await new Promise((r) => setTimeout(r, 400));
        await load();
        if (JSON.stringify(scripts) !== before || action === 'reload') break;
      }
    } catch (e) {
      error = String(e);
    }
    busy = { ...busy, [name]: false };
  }

  async function enableDownloads() {
    error = null;
    try {
      await invoke('enable_script_downloads', { profileId });
      for (let i = 0; i < 10 && !scripts?.downloads; i++) {
        await new Promise((r) => setTimeout(r, 200));
        await load();
      }
    } catch (e) {
      error = String(e);
    }
  }

  async function browse() {
    repoLoading = true;
    error = null;
    try {
      repo = await invoke<RepoScript[]>('script_repository', { profileId });
    } catch (e) {
      error = String(e);
    }
    repoLoading = false;
  }

  const words = $derived(filter.toLowerCase().split(/\s+/).filter(Boolean));
  const matches = $derived(
    (repo ?? []).filter((s) => words.every((w) => s.name.toLowerCase().includes(w) || s.description.toLowerCase().includes(w) || s.tags.some((t) => t.includes(w)))),
  );
  $effect(() => {
    void filter;
    limit = PAGE;
  });
</script>

<WeechatPicker bind:profileId />
{#if profileId}
  <p class="note">Scripts run inside WeeChat, with its rights on the computer it runs on: install only those you trust.</p>
  {#if error}<p class="note error" data-scripts-error>{error}</p>{/if}
  {#if !scripts}
    <p class="hint">Asking WeeChat…</p>
  {:else}
    <h4 class="sub">Loaded</h4>
    {#if !scripts.loaded.length}<p class="hint" data-scripts-none>No script is loaded.</p>{/if}
    {#each scripts.loaded as s (s.name)}
      <div class="row" data-script-loaded={s.name}>
        <span><b>{s.name}</b> {s.version}<small>{s.description}</small></span>
        <span class="buttons">
          <button class="btn" disabled={busy[s.name]} onclick={() => act('reload', s.name)} data-script-reload>Reload</button>
          <button class="btn" disabled={busy[s.name]} onclick={() => act('unload', s.name)} data-script-unload>Unload</button>
          {#if isInstalled(s.name)}
            <button class="btn danger" disabled={busy[s.name]} onclick={() => act('remove', s.name)} data-script-remove>Remove</button>
          {/if}
        </span>
      </div>
    {/each}
    {#if notLoaded.length}
      <h4 class="sub">Installed, not loaded</h4>
      {#each notLoaded as name (name)}
        <div class="row" data-script-installed={name}>
          <span><b>{name}</b></span>
          <span class="buttons">
            <button class="btn" disabled={busy[name]} onclick={() => act('load', name)} data-script-load>Load</button>
            <button class="btn danger" disabled={busy[name]} onclick={() => act('remove', name)} data-script-remove>Remove</button>
          </span>
        </div>
      {/each}
    {/if}

    <h4 class="sub">Install</h4>
    {#if !scripts.downloads}
      <div class="row" data-scripts-downloads>
        <span
          >WeeChat does not download scripts<small
            >Until it is allowed (<code>/script enable</code>), WeeChat installs no script from its repository at weechat.org.</small
          ></span
        >
        <button class="btn" onclick={enableDownloads} data-scripts-enable>Allow downloads</button>
      </div>
    {:else if !repo}
      <div class="row">
        <span>WeeChat's scripts<small>Blether downloads the list from WeeChat's repository (weechat.org, or the one WeeChat is set to use).</small></span>
        <button class="btn" disabled={repoLoading} onclick={browse} data-scripts-browse>{repoLoading ? 'Downloading…' : 'Show scripts'}</button>
      </div>
    {:else}
      <div class="row">
        <span>Search<small>{matches.length} of {repo.length} scripts</small></span>
        <input class="text" type="search" placeholder="buffer highlight" bind:value={filter} aria-label="Search scripts" data-scripts-filter />
      </div>
      {#each matches.slice(0, limit) as s (s.name)}
        <div class="row" data-script-repo={s.name}>
          <span
            ><b>{s.name}</b> {s.version}<small>{s.description}{s.tags.length ? ` · ${s.tags.join(', ')}` : ''} · {s.author}{s.updated
                ? ` · ${s.updated}`
                : ''}</small
            ></span
          >
          {#if isInstalled(s.name) || isLoaded(s.name)}
            <span class="installed" data-script-is-installed>Installed</span>
          {:else}
            <button class="btn" disabled={busy[s.name]} onclick={() => act('install', s.name)} data-script-install>{busy[s.name] ? 'Installing…' : 'Install'}</button>
          {/if}
        </div>
      {/each}
      {#if matches.length > limit}
        <div class="row">
          <span><small>{matches.length - limit} more</small></span>
          <button class="btn" onclick={() => (limit += PAGE)}>Show more</button>
        </div>
      {/if}
    {/if}
  {/if}
{/if}
