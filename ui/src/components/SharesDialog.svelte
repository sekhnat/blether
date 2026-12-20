<script lang="ts">
  import { modal } from '../lib/dialog';
  // The shares list: files uploaded from Blether in the last 12 hours (remembered in
  // uploads.json while "Remember my uploads" is on), with their links and delete links.
  import { invoke } from '@tauri-apps/api/core';
  import { openUrl } from '@tauri-apps/plugin-opener';
  import { onMount } from 'svelte';
  import { app } from '../lib/app.svelte';
  import { platformText } from '../lib/platform';
  import type { UploadRecord } from '../lib/types';

  let shares = $state<UploadRecord[]>([]);
  let loaded = $state(false);
  let error = $state<string | null>(null);
  let copied = $state<string | null>(null);
  let deleting = $state<string | null>(null);
  let now = $state(Date.now());

  function load() {
    invoke<UploadRecord[]>('upload_history')
      .then((s) => (shares = s))
      .catch((e) => (error = String(e)))
      .finally(() => (loaded = true));
  }

  let close = $state<HTMLButtonElement>();
  onMount(() => {
    load();
    close?.focus();
    // "Expires in" counts down, and expired shares leave the list.
    const t = setInterval(() => {
      now = Date.now();
      shares = shares.filter((s) => s.expires > now);
    }, 30_000);
    return () => clearInterval(t);
  });

  const span = (ms: number) => {
    const min = Math.max(0, Math.round(ms / 60_000));
    return min < 60 ? `${min} min` : `${Math.floor(min / 60)} h ${min % 60} min`;
  };
  const uploaded = (s: UploadRecord) => (now - s.time < 60_000 ? 'uploaded just now' : `uploaded ${span(now - s.time)} ago`);

  let copiedTimer: ReturnType<typeof setTimeout> | undefined;
  $effect(() => () => clearTimeout(copiedTimer));

  async function copy(text: string, what: string) {
    await navigator.clipboard.writeText(text).catch(() => {});
    copied = what;
    clearTimeout(copiedTimer);
    copiedTimer = setTimeout(() => {
      if (copied === what) copied = null;
    }, 1500);
  }

  async function remove(ident: string) {
    error = null;
    deleting = ident;
    try {
      await invoke('upload_delete', { ident });
      shares = shares.filter((s) => s.ident !== ident);
    } catch (e) {
      error = String(e);
    } finally {
      deleting = null;
    }
  }

  function settings() {
    app.sharesOpen = false;
    app.settingsSection = 'Uploads';
    app.settingsOpen = true;
  }

  function onKey(e: KeyboardEvent) {
    if (e.key === 'Escape') {
      e.stopPropagation();
      app.sharesOpen = false;
    }
  }
</script>

<!-- svelte-ignore a11y_no_static_element_interactions -->
<div class="backdrop" onkeydown={onKey} onclick={(e) => e.target === e.currentTarget && (app.sharesOpen = false)}>
  <div class="dialog shares" role="dialog" use:modal aria-label="Shares" data-shares>
    <header>
      <h2>Shares</h2>
      <p class="muted">
        {platformText('Files uploaded from this computer in the last 12 hours. Anyone with a link can open the file; its delete link removes it from the server.')}
      </p>
    </header>
    {#if !app.prefs.upload_history}
      <p class="note">
        Uploads are not remembered, so none are listed.
        <button class="link" onclick={settings} data-shares-settings>Turn on "Remember my uploads" in Settings → Uploads</button>
      </p>
    {/if}
    <ul>
      {#each shares as s (s.ident)}
        <li data-upload={s.ident}>
          <div class="head">
            <strong title={s.name}>{s.name}</strong>
            <small>{uploaded(s)} · expires in {span(s.expires - now)}</small>
          </div>
          <div class="link-row">
            <span class="label">Link</span>
            <code title={s.link} data-share-link>{s.link}</code>
            <button class="btn small" onclick={() => copy(s.link, `l${s.ident}`)} data-copy-link>{copied === `l${s.ident}` ? 'Copied' : 'Copy'}</button>
            <button class="btn small" onclick={() => openUrl(s.link).catch(() => {})} data-open-link>Open</button>
          </div>
          {#if s.delete_link}
            <div class="link-row">
              <span class="label">Delete link</span>
              <code title={s.delete_link} data-delete-link>{s.delete_link}</code>
              <button class="btn small" onclick={() => copy(s.delete_link!, `d${s.ident}`)} data-copy-delete-link
                >{copied === `d${s.ident}` ? 'Copied' : 'Copy'}</button
              >
            </div>
          {/if}
          <div class="actions">
            <button class="btn danger small" disabled={deleting === s.ident} onclick={() => remove(s.ident)} data-upload-delete>
              {deleting === s.ident ? 'Deleting…' : 'Delete now'}
            </button>
          </div>
        </li>
      {:else}
        {#if loaded && app.prefs.upload_history}<li class="empty muted">None in the last 12 hours.</li>{/if}
      {/each}
    </ul>
    {#if error}<p class="error" data-shares-error>{error}</p>{/if}
    <footer>
      <button class="btn" bind:this={close} onclick={() => (app.sharesOpen = false)}>Close</button>
    </footer>
  </div>
</div>

<style>
  .shares {
    width: min(620px, calc(100vw - 32px));
    padding: 18px 20px 16px;
  }
  header h2 {
    margin: 0 0 6px;
    font-size: 1.1em;
  }
  .muted,
  small {
    color: var(--fg-muted);
    font-size: 0.88em;
    line-height: 1.4;
  }
  header p {
    margin: 0 0 12px;
  }
  .note {
    font-size: 0.9em;
  }
  .link {
    background: none;
    border: none;
    padding: 0;
    color: var(--accent);
    cursor: pointer;
    text-decoration: underline;
    font: inherit;
  }
  ul {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: 10px;
  }
  li:not(.empty) {
    border: 1px solid var(--border);
    border-radius: 10px;
    padding: 10px 12px;
    display: flex;
    flex-direction: column;
    gap: 6px;
    background: var(--bg-elev-2);
  }
  .head {
    display: flex;
    flex-direction: column;
    min-width: 0;
  }
  .head strong {
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .link-row {
    display: grid;
    grid-template-columns: auto minmax(0, 1fr) auto auto;
    gap: 6px;
    align-items: center;
  }
  .label {
    color: var(--fg-muted);
    font-size: 0.82em;
    min-width: 5.5em;
  }
  code {
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
    font-size: 0.82em;
    user-select: all;
  }
  .actions {
    display: flex;
    justify-content: flex-end;
  }
  .btn.small {
    padding: 2px 10px;
    font-size: 0.85em;
  }
  .error {
    color: var(--danger);
    font-size: 0.9em;
  }
  footer {
    display: flex;
    justify-content: flex-end;
    margin-top: 14px;
  }
</style>
