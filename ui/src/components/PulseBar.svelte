<script lang="ts">
  import { ANDROID } from '../lib/platform';
  // The Constellation theme's pulse bar above the shell: the buffer you are in, then a chip for
  // each buffer with unread lines (mentions first, then private messages, then the busiest).
  import { active } from '../lib/activity';
  import { app } from '../lib/app.svelte';
  import WindowControls from './WindowControls.svelte';
  import { shortLabel } from '../lib/format';
  import { statusText } from '../lib/status';

  /** The latency while connected, else the state (retry countdown, WeeChat restarting…). */
  const pulseState = $derived(statusText(app.status, { short: true, connected: '' }) || (app.latency !== null ? `${app.latency} ms` : ''));

  const chips = $derived.by(() => {
    const counts = (id: number) => app.store.buffers[id]?.hotlist.counts ?? ([0, 0, 0, 0] as const);
    const rest = active(app.metas, (m) => counts(m.id))
      .filter((a) => a.item.id !== app.current)
      .slice(0, 14)
      .map((a) => ({ meta: a.item, kind: a.badge.cls, n: a.badge.cls === 'hl' ? `@${counts(a.item.id)[3]}` : String(a.badge.n) }));
    const cur = app.buffer?.meta;
    return cur ? [{ meta: cur, kind: 'open' as const, n: '' }, ...rest] : rest;
  });
</script>

<div class="pulse-bar" data-pulse-bar data-tauri-drag-region={app.tuned.frameless ? '' : undefined}>
  <span class="brand" data-tauri-drag-region={app.tuned.frameless ? '' : undefined}>blether</span>
  <nav aria-label="Activity">
    {#each chips as c (c.meta.id)}
      <button class="chip {c.kind}" aria-current={c.kind === 'open' ? 'true' : undefined} title={c.meta.name} onclick={() => app.select(c.meta.id)}>
        <span class="dot"></span>{shortLabel(c.meta)}{#if c.n}<b>{c.n}</b>{/if}
      </button>
    {/each}
  </nav>
  <!-- Not on Android: no Ctrl+K there, and the buffer list has Jump to…. -->
  {#if !ANDROID}<button class="jump" data-pulse-jump onclick={() => (app.switcherOpen = true)}>Jump to…<kbd>Ctrl K</kbd></button>{/if}
  <button class="conn" title="Connections" onclick={() => (app.connectOpen = true)}>
    <span class="state {app.status.state}"></span>{app.profile?.name ?? 'WeeChat'}{#if pulseState}<small title={app.status.message ?? undefined}>{pulseState}</small>{/if}
  </button>
  {#if app.tuned.frameless}<WindowControls />{/if}
</div>

<style>
  .pulse-bar {
    height: var(--bar-h, calc(56px * var(--k-topbar, 1)));
    box-sizing: border-box;
    display: flex;
    align-items: center;
    gap: calc(14px * var(--k-topbar, 1));
    padding: 0 calc(14px * var(--k-topbar, 1));
    border-bottom: 1px solid var(--border);
    background: var(--bg);
  }
  .brand {
    flex: none;
    width: calc(var(--sidebar-w) - calc(28px * var(--k-topbar-brand, 1)));
    font-family: var(--font-display, var(--font-ui));
    font-weight: 700;
    font-size: calc(1.25em * var(--f-topbar-brand, 1));
    letter-spacing: -0.01em;
  }
  /* The buffer list is a drawer below 720 px (Android, narrow windows): no column to line up
     with, so the brand takes only its own width and the chips the rest. */
  @media (max-width: 719.98px) {
    .brand {
      width: auto;
    }
  }
  nav {
    flex: 1;
    min-width: 0;
    display: flex;
    gap: calc(8px * var(--k-topbar-status, 1));
    overflow: hidden;
    mask-image: linear-gradient(to right, black calc(100% - 32px), transparent);
  }
  .chip {
    flex: none;
    display: flex;
    align-items: center;
    gap: calc(8px * var(--k-topbar-status, 1));
    height: calc(34px * var(--k-topbar-status, 1));
    padding: 0 calc(12px * var(--k-topbar-status, 1));
    border-radius: calc(999px * var(--k-topbar-status, 1));
    border: 1px solid var(--border-strong);
    background: var(--bg-elev);
    color: var(--fg);
    font-size: 0.92em;
    font-weight: 500;
  }
  .chip:hover {
    background: var(--bg-hover);
  }
  .chip b {
    font-weight: 650;
  }
  .dot {
    width: calc(8px * var(--k-topbar-status, 1));
    height: calc(8px * var(--k-topbar-status, 1));
    border-radius: 50%;
    background: var(--fg-faint);
  }
  .chip.open {
    border-color: var(--accent);
  }
  .chip.open .dot {
    background: var(--accent);
  }
  .chip.hl {
    background: color-mix(in oklab, var(--highlight-bar) 14%, var(--bg-elev));
  }
  .chip.hl .dot {
    background: var(--highlight-bar);
  }
  .chip.priv .dot {
    background: var(--c-lightblue);
  }
  .jump {
    flex: none;
    display: flex;
    align-items: center;
    gap: calc(8px * var(--k-topbar, 1));
    height: calc(34px * var(--k-topbar, 1));
    padding: 0 calc(12px * var(--k-topbar, 1));
    border-radius: calc(8px * var(--k-topbar, 1));
    border: 1px solid var(--border-strong);
    background: var(--bg-elev);
    color: var(--fg-muted);
    font-size: 0.92em;
  }
  .conn {
    flex: none;
    display: flex;
    align-items: center;
    gap: calc(8px * var(--k-topbar-status, 1));
    height: calc(34px * var(--k-topbar-status, 1));
    padding: 0 calc(12px * var(--k-topbar-status, 1));
    border-radius: calc(8px * var(--k-topbar-status, 1));
    border: 1px solid var(--border-strong);
    background: var(--bg-elev);
    color: var(--fg-muted);
    font-size: calc(0.92em * var(--f-topbar-status, 1));
  }
  .jump:hover {
    color: var(--fg);
    background: var(--bg-hover);
  }
  .conn:hover {
    color: var(--fg);
    background: var(--bg-hover);
  }
  .conn small {
    color: var(--fg-faint);
  }
  .state {
    width: calc(7px * var(--k-topbar-status, 1));
    height: calc(7px * var(--k-topbar-status, 1));
    border-radius: 50%;
    background: var(--fg-faint);
  }
  .state.connected {
    background: var(--ok);
  }
  .state.connecting,
  .state.reconnecting {
    background: var(--warn);
  }
  .state.failed {
    background: var(--danger);
  }
</style>
