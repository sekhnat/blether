<script lang="ts">
  // The Constellation theme's pulse bar above the shell: the buffer you are in, then a chip for
  // each buffer with unread lines (mentions first, then private messages, then the busiest).
  import { active } from '../lib/activity';
  import { app } from '../lib/app.svelte';
  import { shortLabel } from '../lib/format';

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

<div class="pulse-bar" data-pulse-bar>
  <span class="brand">blether</span>
  <nav aria-label="Activity">
    {#each chips as c (c.meta.id)}
      <button class="chip {c.kind}" aria-current={c.kind === 'open' ? 'true' : undefined} title={c.meta.name} onclick={() => app.select(c.meta.id)}>
        <span class="dot"></span>{shortLabel(c.meta)}{#if c.n}<b>{c.n}</b>{/if}
      </button>
    {/each}
  </nav>
  <button class="jump" onclick={() => (app.switcherOpen = true)}>Jump to…<kbd>Ctrl K</kbd></button>
  <button class="conn" title="Connections" onclick={() => (app.connectOpen = true)}>
    <span class="state {app.status.state}"></span>{app.profile?.name ?? 'WeeChat'}{#if app.latency !== null}<small>{app.latency} ms</small>{/if}
  </button>
</div>

<style>
  .pulse-bar {
    height: var(--bar-h, 56px);
    box-sizing: border-box;
    display: flex;
    align-items: center;
    gap: 14px;
    padding: 0 14px;
    border-bottom: 1px solid var(--border);
    background: var(--bg);
  }
  .brand {
    flex: none;
    width: calc(var(--sidebar-w) - 28px);
    font-family: var(--font-display, var(--font-ui));
    font-weight: 700;
    font-size: 1.25em;
    letter-spacing: -0.01em;
  }
  nav {
    flex: 1;
    min-width: 0;
    display: flex;
    gap: 8px;
    overflow: hidden;
    mask-image: linear-gradient(to right, black calc(100% - 32px), transparent);
  }
  .chip {
    flex: none;
    display: flex;
    align-items: center;
    gap: 8px;
    height: 34px;
    padding: 0 12px;
    border-radius: 999px;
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
    width: 8px;
    height: 8px;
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
  .jump,
  .conn {
    flex: none;
    display: flex;
    align-items: center;
    gap: 8px;
    height: 34px;
    padding: 0 12px;
    border-radius: 8px;
    border: 1px solid var(--border-strong);
    background: var(--bg-elev);
    color: var(--fg-muted);
    font-size: 0.92em;
  }
  .jump:hover,
  .conn:hover {
    color: var(--fg);
    background: var(--bg-hover);
  }
  .conn small {
    color: var(--fg-faint);
  }
  .state {
    width: 7px;
    height: 7px;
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
