<script lang="ts">
  // The Cyber theme's status bar above the shell: mentions, the connection and a clock; with
  // a frameless window also the window buttons, and the bar moves the window.
  import { getCurrentWindow } from '@tauri-apps/api/window';
  import { app } from '../lib/app.svelte';
  import Icon from './Icon.svelte';

  const frameless = $derived(app.prefs.cyber_frameless);
  let maximized = $state(false);
  $effect(() => {
    if (!frameless) return;
    const win = getCurrentWindow();
    const update = () => win.isMaximized().then((m) => (maximized = m)).catch(() => {});
    update();
    const off = win.onResized(update);
    return () => void off.then((f) => f()).catch(() => {});
  });
  const win = (action: 'minimize' | 'toggleMaximize' | 'close') => () => void getCurrentWindow()[action]().catch(() => {});

  const mentions = $derived(
    app.metas.reduce((n, m) => {
      const c = app.store.buffers[m.id]?.hotlist.counts;
      return c ? n + c[2] + c[3] : n;
    }, 0),
  );

  const transport = $derived.by(() => {
    const t = app.profile?.target;
    if (!t) return '';
    if (t.type === 'remote') return /^(https|wss):/i.test(t.url) ? 'wss' : 'ws';
    if (t.type === 'managed') return 'local';
    return t.type;
  });

  const detail = $derived(
    {
      idle: 'offline',
      connecting: 'connecting…',
      connected: app.latency !== null ? `${transport} · ${app.latency} ms` : transport,
      reconnecting: app.status.retry_in_ms ? `retry in ${Math.ceil(app.status.retry_in_ms / 1000)}s` : 'reconnecting…',
      failed: 'failed',
    }[app.status.state],
  );

  let now = $state(new Date());
  $effect(() => {
    const t = setInterval(() => (now = new Date()), 15_000);
    return () => clearInterval(t);
  });
  const pad = (n: number) => String(n).padStart(2, '0');
  const clock = $derived.by(() => {
    const h = now.getHours();
    if (app.prefs.time_format_24h) return `${pad(h)}:${pad(now.getMinutes())}`;
    return `${h % 12 || 12}:${pad(now.getMinutes())} ${h < 12 ? 'AM' : 'PM'}`;
  });
</script>

<div class="topbar" data-topbar data-tauri-drag-region={frameless ? '' : undefined}>
  <div class="brand" data-tauri-drag-region={frameless ? '' : undefined}>
    <span class="logo"></span>
    <span class="name" data-tauri-drag-region={frameless ? '' : undefined}>Blether</span>
  </div>
  <span class="sep" data-tauri-drag-region={frameless ? '' : undefined}>//</span>
  <span class="sub" data-tauri-drag-region={frameless ? '' : undefined}>WeeChat relay</span>
  <span class="fill" data-tauri-drag-region={frameless ? '' : undefined}></span>
  {#if mentions > 0}
    <span class="mentions" data-topbar-mentions><span class="blink"></span>{mentions} mention{mentions === 1 ? '' : 's'}</span>
  {/if}
  <button class="conn" title="Connections" onclick={() => (app.connectOpen = true)}>
    <span class="dot {app.status.state}"></span>
    <span class="profile">{app.profile?.name ?? 'WeeChat'}</span>
    <span class="detail">{detail}</span>
  </button>
  <span class="clock" data-tauri-drag-region={frameless ? '' : undefined}>{clock}</span>
  {#if frameless}
    <div class="wc" data-window-controls>
      <button title="Minimize" aria-label="Minimize" onclick={win('minimize')}><Icon name="minimize" size={14} stroke={2} /></button>
      <button title={maximized ? 'Restore' : 'Maximize'} aria-label={maximized ? 'Restore' : 'Maximize'} onclick={win('toggleMaximize')}
        ><Icon name={maximized ? 'restore' : 'maximize'} size={12} stroke={2} /></button
      >
      <button class="close" title="Close" aria-label="Close" onclick={win('close')}><Icon name="x" size={14} stroke={2} /></button>
    </div>
  {/if}
</div>

<style>
  /* Sizes follow Settings → Cyber → Top bar (--k-topbar-*, lib/cyberSizes.ts). */
  .topbar {
    --k: var(--k-topbar, 1);
    --kb: var(--k-topbar-brand, 1);
    --ks: var(--k-topbar-status, 1);
    height: calc(34px * var(--k));
    flex: none;
    display: flex;
    align-items: center;
    gap: calc(18px * var(--k));
    padding: 0 calc(14px * var(--k));
    border-bottom: 1px solid var(--border);
    background: #050608;
    font-family: var(--font-ui);
    font-size: calc(11px * var(--k));
    letter-spacing: 0.16em;
    text-transform: uppercase;
    color: var(--fg-muted);
    user-select: none;
  }
  .brand {
    display: flex;
    align-items: center;
    gap: calc(9px * var(--kb));
  }
  .logo {
    width: calc(14px * var(--kb));
    height: calc(12px * var(--kb));
    background: var(--acc);
    clip-path: polygon(30% 0, 100% 0, 70% 100%, 0 100%);
  }
  .name {
    color: var(--fg);
    font-weight: 700;
    letter-spacing: 0.3em;
    font-size: calc(12px * var(--kb));
  }
  .sep,
  .sub {
    font-size: calc(11px * var(--kb));
  }
  .sep {
    color: #3a4352;
  }
  .sub {
    color: var(--fg-faint);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
    min-width: 0;
  }
  .fill {
    flex: 1;
    align-self: stretch;
  }
  .mentions {
    flex: none;
    white-space: nowrap;
    display: flex;
    align-items: center;
    gap: calc(7px * var(--ks));
    font-size: calc(11px * var(--ks));
    color: #ff2a4f;
    font-weight: 600;
  }
  .blink {
    width: calc(7px * var(--ks));
    height: calc(7px * var(--ks));
    background: #ff2a4f;
    animation: blink 1.4s infinite;
  }
  .conn {
    flex: none;
    display: flex;
    align-items: center;
    gap: calc(9px * var(--ks));
    height: calc(24px * var(--ks));
    padding: 0 calc(10px * var(--ks));
    border: 1px solid var(--border);
    font-size: calc(11px * var(--ks));
    color: var(--fg-muted);
    letter-spacing: 0.14em;
    text-transform: uppercase;
  }
  .conn:hover {
    border-color: var(--border-strong);
    color: var(--fg);
  }
  .profile {
    color: var(--fg);
    white-space: nowrap;
  }
  .detail {
    color: var(--fg-faint);
    white-space: nowrap;
  }
  .dot {
    width: calc(7px * var(--ks));
    height: calc(7px * var(--ks));
    border-radius: 50%;
    background: var(--fg-faint);
  }
  .dot.connected {
    background: #3dffa2;
    box-shadow: 0 0 8px #3dffa2;
  }
  .dot.connecting,
  .dot.reconnecting {
    background: var(--warn);
    animation: blink 1.2s infinite;
  }
  .dot.failed {
    background: var(--danger);
  }
  .clock {
    flex: none;
    white-space: nowrap;
    font-family: var(--font-mono);
    font-size: calc(11px * var(--k-topbar-clock, 1));
    letter-spacing: 0.06em;
    color: var(--fg-faint);
  }
  /* Window buttons (frameless window): chamfered squares; close turns red. */
  .wc {
    flex: none;
    display: flex;
    gap: calc(4px * var(--k));
    margin-right: calc(-6px * var(--k));
  }
  .wc button {
    width: calc(26px * var(--k));
    height: calc(22px * var(--k));
    display: grid;
    place-items: center;
    border: 1px solid var(--border);
    color: var(--fg-muted);
    clip-path: polygon(0 0, calc(100% - 6px * var(--k)) 0, 100% calc(6px * var(--k)), 100% 100%, 0 100%);
  }
  .wc button :global(svg) {
    width: calc(13px * var(--k));
    height: calc(13px * var(--k));
  }
  .wc button:hover {
    border-color: var(--acc);
    color: var(--acc);
  }
  .wc .close:hover {
    border-color: var(--danger);
    background: var(--danger);
    color: #07080b;
  }
  @keyframes blink {
    50% {
      opacity: 0.3;
    }
  }
  @media (max-width: 560px) {
    .sub,
    .sep,
    .detail {
      display: none;
    }
  }
</style>
