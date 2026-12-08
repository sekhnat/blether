<script lang="ts">
  // The Cyber theme's status bar above the shell: mentions, the connection and a clock.
  import { app } from '../lib/app.svelte';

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

<div class="topbar" data-topbar>
  <div class="brand">
    <span class="logo"></span>
    <span class="name">Blether</span>
  </div>
  <span class="sep">//</span>
  <span class="sub">WeeChat relay</span>
  <span class="fill"></span>
  {#if mentions > 0}
    <span class="mentions" data-topbar-mentions><span class="blink"></span>{mentions} mention{mentions === 1 ? '' : 's'}</span>
  {/if}
  <button class="conn" title="Connections" onclick={() => (app.connectOpen = true)}>
    <span class="dot {app.status.state}"></span>
    <span class="profile">{app.profile?.name ?? 'WeeChat'}</span>
    <span class="detail">{detail}</span>
  </button>
  <span class="clock">{clock}</span>
</div>

<style>
  .topbar {
    height: 34px;
    flex: none;
    display: flex;
    align-items: center;
    gap: 18px;
    padding: 0 14px;
    border-bottom: 1px solid var(--border);
    background: #050608;
    font-family: var(--font-ui);
    font-size: 11px;
    letter-spacing: 0.16em;
    text-transform: uppercase;
    color: var(--fg-muted);
    user-select: none;
  }
  .brand {
    display: flex;
    align-items: center;
    gap: 9px;
  }
  .logo {
    width: 14px;
    height: 12px;
    background: var(--acc);
    clip-path: polygon(30% 0, 100% 0, 70% 100%, 0 100%);
  }
  .name {
    color: var(--fg);
    font-weight: 700;
    letter-spacing: 0.3em;
    font-size: 12px;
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
  }
  .mentions {
    flex: none;
    white-space: nowrap;
    display: flex;
    align-items: center;
    gap: 7px;
    color: #ff2a4f;
    font-weight: 600;
  }
  .blink {
    width: 7px;
    height: 7px;
    background: #ff2a4f;
    animation: blink 1.4s infinite;
  }
  .conn {
    flex: none;
    display: flex;
    align-items: center;
    gap: 9px;
    height: 24px;
    padding: 0 10px;
    border: 1px solid var(--border);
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
    width: 7px;
    height: 7px;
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
    letter-spacing: 0.06em;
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
