<script lang="ts">
  import { modal } from '../lib/dialog';
  import { platformText } from '../lib/platform';
  // Confirmation before a file leaves the computer. Loaded only when uploads are used.
  import { openUrl } from '@tauri-apps/plugin-opener';
  import { onMount } from 'svelte';
  import { app } from '../lib/app.svelte';
  import Icon from './Icon.svelte';

  const u = $derived(app.upload!);
  const host = $derived.by(() => {
    try {
      return new URL(app.prefs.upload_up1_server).host;
    } catch {
      return app.prefs.upload_up1_server;
    }
  });
  const riseup = $derived(host === 'share.riseup.net');

  function size(n: number): string {
    if (n < 1024) return `${n} B`;
    if (n < 1024 * 1024) return `${(n / 1024).toFixed(0)} KB`;
    return `${(n / 1024 / 1024).toFixed(1)} MB`;
  }

  let ok = $state<HTMLButtonElement>();
  onMount(() => ok?.focus());

  function onKey(e: KeyboardEvent) {
    if (e.key === 'Escape') {
      e.stopPropagation();
      app.cancelUpload();
    }
  }
</script>

<!-- svelte-ignore a11y_no_static_element_interactions -->
<div class="backdrop" onkeydown={onKey}>
  <div class="dialog sheet" role="dialog" use:modal aria-label="Upload" data-upload-sheet>
    <header>
      <h2>{u.file.id ? 'Upload this file?' : 'Cannot upload'}</h2>
    </header>
    {#if u.file.id}
      <div class="file">
        {#if u.file.preview}
          <img src={u.file.preview} alt="" class="thumb" />
        {:else}
          <div class="thumb icon"><Icon name="upload" size={28} /></div>
        {/if}
        <div class="meta">
          <strong title={u.file.name}>{u.file.name}</strong>
          <small>{size(u.file.size)} · {u.file.mime}</small>
        </div>
      </div>
      <p class="where">
        {host} · deleted after 12 hours · anyone with the link can open it.
        {#if app.prefs.upload_strip_metadata}Location and camera data are removed first.{/if}
        {platformText('The file is encrypted before it leaves this computer; the key is in the link only.')}
      </p>
      {#if riseup}
        <p class="thanks">share.riseup.net is run by <a
            href="https://riseup.net/"
            onclick={(e) => {
              e.preventDefault();
              openUrl('https://riseup.net/').catch(() => {});
            }}>Riseup</a
          >, a donation-funded collective.</p>
      {/if}
    {/if}
    {#if u.error}<p class="error" data-upload-error>{u.error}</p>{/if}
    <footer>
      <button class="btn" onclick={() => app.cancelUpload()} data-upload-cancel>{u.file.id ? 'Cancel' : 'Close'}</button>
      {#if u.settings}
        <button
          class="btn primary"
          data-upload-settings
          onclick={() => {
            app.cancelUpload();
            app.settingsSection = 'Uploads';
            app.settingsOpen = true;
          }}>Settings</button
        >
      {/if}
      {#if u.file.id}
        <button class="btn primary" bind:this={ok} onclick={() => app.confirmUpload()} disabled={u.busy} data-upload-confirm>
          {u.busy ? 'Uploading…' : 'Upload'}
        </button>
      {/if}
    </footer>
  </div>
</div>

<style>
  .sheet {
    width: min(440px, calc(100vw - 32px));
    padding: 18px 20px 16px;
  }
  header h2 {
    margin: 0 0 12px;
    font-size: 1.1em;
  }
  .file {
    display: flex;
    gap: 12px;
    align-items: center;
  }
  .thumb {
    width: 72px;
    height: 72px;
    object-fit: cover;
    border-radius: 8px;
    background: var(--bg-elev-2);
    flex: none;
  }
  .thumb.icon {
    display: grid;
    place-items: center;
    color: var(--fg-faint);
  }
  .meta {
    display: flex;
    flex-direction: column;
    min-width: 0;
  }
  .meta strong {
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .meta small,
  .where,
  .thanks {
    color: var(--fg-muted);
    font-size: 0.88em;
    line-height: 1.4;
  }
  .error {
    color: var(--danger);
    font-size: 0.9em;
  }
  footer {
    display: flex;
    justify-content: flex-end;
    gap: 8px;
    margin-top: 14px;
  }
</style>
