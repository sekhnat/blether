<script lang="ts">
  // The bar above the shell: brand, mentions, the connection and a clock; with a built-in window
  // frame also the window buttons, and the bar moves the window. Every theme without a bar of its
  // own (Console's status line, Constellation's pulse bar) draws this one in its style sheet.
  import { app } from '../lib/app.svelte';
  import { clockText, statusText, transportOf } from '../lib/status';
  import WindowControls from './WindowControls.svelte';

  const frameless = $derived(app.tuned.frameless);

  // Away on IRC (on every server with /away -all: the first one says why).
  const away = $derived(app.away[0] ?? null);
  const mentions = $derived(
    app.metas.reduce((n, m) => {
      const c = app.store.buffers[m.id]?.hotlist.counts;
      return c ? n + c[2] + c[3] : n;
    }, 0),
  );

  const transport = $derived(transportOf(app.profile?.target));

  const detail = $derived(statusText(app.status, { short: true, connected: transport }));

  let now = $state(new Date());
  $effect(() => {
    const t = setInterval(() => (now = new Date()), 15_000);
    return () => clearInterval(t);
  });
  const clock = $derived(clockText(now, app.prefs.time_format_24h));
</script>

<div class="topbar" data-topbar data-tauri-drag-region={frameless ? '' : undefined}>
  <div class="brand" data-tauri-drag-region={frameless ? '' : undefined}>
    <span class="logo"></span>
    <span class="name" data-tauri-drag-region={frameless ? '' : undefined}>Blether</span>
  </div>
  <span class="sep" data-tauri-drag-region={frameless ? '' : undefined}>//</span>
  <span class="sub" data-tauri-drag-region={frameless ? '' : undefined}>WeeChat relay</span>
  <span class="fill" data-tauri-drag-region={frameless ? '' : undefined}></span>
  {#if away}
    <button class="away" data-away title="Away: {away.message}. Click to come back." onclick={() => app.back().catch(() => {})}>Away</button>
  {/if}
  {#if mentions > 0}
    <!-- Unread highlights and private messages (as the tray's "for you"), not the Mentions
         view's count of those not seen there. -->
    <button class="mentions" data-topbar-mentions title="Unread highlights and private messages: open Mentions" onclick={() => app.openMentions()}
      ><span class="blink"></span>{mentions} unread for you</button
    >
  {/if}
  <button class="conn" title="Connections" onclick={() => (app.connectOpen = true)}>
    <span class="dot {app.status.state}"></span>
    <span class="profile">{app.profile?.name ?? 'WeeChat'}</span>
    <span class="detail" title={app.status.message ?? undefined}>{detail}</span>
  </button>
  <span class="clock" data-tauri-drag-region={frameless ? '' : undefined}>{clock}</span>
  {#if frameless}<WindowControls />{/if}
</div>

<style>
  /* The plain bar (System, Light, Dark); each theme restyles it under :root[data-theme=…] .topbar.
     Sizes follow Settings → the theme → Top bar (--k-topbar-*, lib/sizes.ts). */
  .topbar {
    height: calc(34px * var(--k-topbar, 1));
    flex: none;
    display: flex;
    align-items: center;
    gap: calc(14px * var(--k-topbar, 1));
    padding: 0 calc(12px * var(--k-topbar, 1));
    border-bottom: 1px solid var(--border);
    background: var(--bg-elev);
    font-family: var(--font-ui);
    font-size: calc(12px * var(--k-topbar, 1));
    color: var(--fg-muted);
    user-select: none;
  }
  .brand {
    display: flex;
    align-items: center;
    gap: calc(8px * var(--k-topbar-brand, 1));
  }
  .logo {
    width: calc(12px * var(--k-topbar-brand, 1));
    height: calc(12px * var(--k-topbar-brand, 1));
    border-radius: calc(4px * var(--k-topbar-brand, 1));
    background: var(--accent);
  }
  .name {
    color: var(--fg);
    font-weight: 650;
    font-size: calc(12.5px * var(--k-topbar-brand, 1));
  }
  .sep,
  .sub {
    font-size: calc(12px * var(--k-topbar-brand, 1));
  }
  .sep {
    display: none;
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
    gap: calc(6px * var(--k-topbar-status, 1));
    height: calc(22px * var(--k-topbar-status, 1));
    padding: 0 calc(9px * var(--k-topbar-status, 1));
    border-radius: 999px;
    background: color-mix(in oklab, var(--highlight-bar) 16%, transparent);
    color: var(--fg);
    font-size: calc(12px * var(--k-topbar-status, 1));
    font-weight: 600;
  }
  .away {
    flex: none;
    white-space: nowrap;
    height: calc(22px * var(--k-topbar-status, 1));
    padding: 0 calc(9px * var(--k-topbar-status, 1));
    border-radius: 999px;
    background: var(--bg-elev-2);
    color: var(--fg-muted);
    font-size: calc(12px * var(--k-topbar-status, 1));
    font-weight: 600;
  }
  .away:hover {
    color: var(--fg);
  }
  .blink {
    width: calc(6px * var(--k-topbar-status, 1));
    height: calc(6px * var(--k-topbar-status, 1));
    border-radius: 50%;
    background: var(--highlight-bar);
  }
  .conn {
    flex: none;
    display: flex;
    align-items: center;
    gap: calc(8px * var(--k-topbar-status, 1));
    height: calc(24px * var(--k-topbar-status, 1));
    padding: 0 calc(10px * var(--k-topbar-status, 1));
    border: 1px solid var(--border);
    border-radius: 999px;
    font-size: calc(12px * var(--k-topbar-status, 1));
    color: var(--fg-muted);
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
    width: calc(7px * var(--k-topbar-status, 1));
    height: calc(7px * var(--k-topbar-status, 1));
    border-radius: 50%;
    background: var(--fg-faint);
  }
  .dot.connected {
    background: var(--ok);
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
    font-variant-numeric: tabular-nums;
    font-size: calc(12px * var(--k-topbar-clock, 1));
    color: var(--fg-faint);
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
