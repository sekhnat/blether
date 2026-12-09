<script lang="ts">
  // Minimize, maximize or restore, and close, for a theme's bar while the window has no system
  // title bar (Settings → the theme → Window frame → Built in).
  import { getCurrentWindow } from '@tauri-apps/api/window';
  import Icon from './Icon.svelte';

  let maximized = $state(false);
  $effect(() => {
    const win = getCurrentWindow();
    const update = () => win.isMaximized().then((m) => (maximized = m)).catch(() => {});
    update();
    const off = win.onResized(update);
    return () => void off.then((f) => f()).catch(() => {});
  });
  const act = (action: 'minimize' | 'toggleMaximize' | 'close') => () => void getCurrentWindow()[action]().catch(() => {});
</script>

<div class="wc" data-window-controls>
  <button title="Minimize" aria-label="Minimize" onclick={act('minimize')}><Icon name="minimize" size={14} stroke={2} /></button>
  <button title={maximized ? 'Restore' : 'Maximize'} aria-label={maximized ? 'Restore' : 'Maximize'} onclick={act('toggleMaximize')}
    ><Icon name={maximized ? 'restore' : 'maximize'} size={12} stroke={2} /></button
  >
  <button class="close" title="Close" aria-label="Close" onclick={act('close')}><Icon name="x" size={14} stroke={2} /></button>
</div>

<style>
  .wc {
    flex: none;
    display: flex;
    align-items: center;
    gap: calc(4px * var(--k-topbar, 1));
    margin-right: calc(-4px * var(--k-topbar, 1));
  }
  .wc button {
    width: calc(28px * var(--k-topbar, 1));
    height: calc(24px * var(--k-topbar, 1));
    display: grid;
    place-items: center;
    border-radius: calc(6px * var(--k-topbar, 1));
    color: var(--fg-muted);
  }
  .wc button:hover {
    background: var(--bg-hover);
    color: var(--fg);
  }
  .wc .close:hover {
    background: var(--danger);
    color: #fff;
  }
</style>
