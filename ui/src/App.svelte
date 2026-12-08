<script lang="ts">
  import { onMount } from 'svelte';
  import BufferView from './components/BufferView.svelte';
  import ConfirmDialog from './components/ConfirmDialog.svelte';
  import ConnectScreen from './components/ConnectScreen.svelte';
  import SettingsDialog from './components/SettingsDialog.svelte';
  import Sidebar from './components/Sidebar.svelte';
  import Switcher from './components/Switcher.svelte';
  import { app } from './lib/app.svelte';

  let initError = $state<string | null>(null);

  onMount(() => {
    app.init().catch((e) => (initError = String(e)));
  });

  // Theme, text size and font preferences.
  $effect(() => {
    const p = app.prefs;
    const root = document.documentElement;
    if (p.theme === 'system') delete root.dataset.theme;
    else root.dataset.theme = p.theme;
    root.style.setProperty('--scale', String(p.font_scale || 1));
    document.body.classList.toggle('mono', p.monospace);
  });

  // Window title: unread total like WeeChat's hotlist.
  $effect(() => {
    const b = app.buffer;
    document.title = b ? `${b.meta.label} — Blether` : 'Blether';
  });

  const showChat = $derived(app.connected && !app.connectOpen && app.store.order.length > 0);

  function onKey(e: KeyboardEvent) {
    const mod = e.ctrlKey || e.metaKey;
    if (mod && e.key.toLowerCase() === 'k') {
      e.preventDefault();
      if (showChat) app.switcherOpen = !app.switcherOpen;
    } else if (mod && e.key === ',') {
      e.preventDefault();
      app.settingsOpen = !app.settingsOpen;
    } else if (e.key === 'Escape') {
      if (app.switcherOpen) app.switcherOpen = false;
      else if (app.settingsOpen) app.settingsOpen = false;
      else if (app.connectOpen && app.connected) app.connectOpen = false;
    } else if (showChat && e.altKey && !mod) {
      if (e.key === 'ArrowUp') {
        e.preventDefault();
        app.selectRelative(-1);
      } else if (e.key === 'ArrowDown') {
        e.preventDefault();
        app.selectRelative(1);
      } else if (e.key.toLowerCase() === 'a' || e.code === 'KeyA') {
        e.preventDefault();
        app.nextActivity();
      } else if (/^Digit[1-9]$/.test(e.code)) {
        e.preventDefault();
        const ids = app.navOrder();
        const id = ids[Number(e.code.slice(5)) - 1];
        if (id !== undefined) app.select(id);
      }
    }
  }
</script>

<svelte:window onkeydown={onKey} />

{#if initError}
  <div class="fatal">
    <h1>Blether could not start</h1>
    <p>{initError}</p>
  </div>
{:else if !app.attached}
  <div class="boot"></div>
{:else if showChat}
  <div class="shell">
    <Sidebar />
    <main>
      {#if app.buffer}
        {#key app.buffer.meta.id}
          <BufferView buffer={app.buffer} />
        {/key}
      {:else}
        <div class="empty">Select a buffer</div>
      {/if}
    </main>
  </div>
{:else}
  <ConnectScreen />
{/if}

{#if app.switcherOpen && showChat}<Switcher />{/if}
{#if app.settingsOpen}<SettingsDialog />{/if}
{#if app.unpinAsk}
  {@const m = app.unpinAsk}
  <ConfirmDialog
    title="Also unpin in WeeChat?"
    message={`${m.label} is pinned in WeeChat too, by its "pinned" buffer variable (as Glowing Bear sets it). Remove that variable? If you keep it, the buffer stays pinned here.`}
    confirmLabel="Remove variable"
    onConfirm={() => {
      const id = m.id;
      app.unpinAsk = null;
      app.removeWeechatPin(id);
    }}
    onCancel={() => (app.unpinAsk = null)}
  />
{/if}

<style>
  .shell {
    display: grid;
    grid-template-columns: var(--sidebar-w) 1fr;
    height: 100%;
  }
  main {
    min-width: 0;
    min-height: 0;
    height: 100%;
  }
  .empty {
    height: 100%;
    display: grid;
    place-items: center;
    color: var(--fg-faint);
  }
  .fatal {
    padding: 40px;
  }
  .fatal p {
    color: var(--danger);
    font-family: var(--font-mono);
  }
</style>
