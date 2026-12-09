<script lang="ts">
  // The Console theme's status line above the shell, like WeeChat's own: the connection, lag,
  // the buffers with activity by number (as Alt+1–9 counts), and a clock.
  import { active } from '../lib/activity';
  import { app } from '../lib/app.svelte';
  import WindowControls from './WindowControls.svelte';
  import { clockText, transportOf } from '../lib/status';

  const numbers = $derived(new Map(app.navOrder().map((id, i) => [id, i + 1])));
  const act = $derived(
    active(app.metas, (m) => app.store.buffers[m.id]?.hotlist.counts ?? [0, 0, 0, 0])
      .filter((a) => a.item.id !== app.current)
      .map((a) => ({ id: a.item.id, label: a.item.label, n: numbers.get(a.item.id) ?? 0, cls: a.badge.cls }))
      .slice(0, 16),
  );

  const where = $derived(
    [app.profile?.name ?? 'WeeChat', transportOf(app.profile?.target), app.status.weechat_version ? `weechat ${app.status.weechat_version}` : '']
      .filter(Boolean)
      .join(' · '),
  );
  const stateText = $derived(
    {
      idle: 'offline',
      connecting: 'connecting…',
      connected: '',
      reconnecting: app.status.retry_in_ms ? `retry in ${Math.ceil(app.status.retry_in_ms / 1000)}s` : 'reconnecting…',
      failed: 'failed',
    }[app.status.state],
  );

  let now = $state(new Date());
  $effect(() => {
    const t = setInterval(() => (now = new Date()), 15_000);
    return () => clearInterval(t);
  });
  const clock = $derived(clockText(now, app.prefs.time_format_24h));
</script>

<div class="status-line" data-status-line data-tauri-drag-region={app.tuned.frameless ? '' : undefined}>
  <span class="brand" data-tauri-drag-region={app.tuned.frameless ? '' : undefined}>blether</span>
  <button class="where" title="Connections" onclick={() => (app.connectOpen = true)}>{where}</button>
  {#if stateText}
    <span class="state {app.status.state}">{stateText}</span>
  {:else if app.latency !== null}
    <span>lag <b>{app.latency}ms</b></span>
  {/if}
  <span class="act" aria-label="Activity">
    act:{#each act as a, i (a.id)}{#if i},{/if}<button class={a.cls} title="{a.label} (Alt+{a.n <= 9 ? a.n : '…'})" onclick={() => app.select(a.id)}
        >{a.n}</button
      >{:else}<span class="none">–</span>{/each}
  </span>
  <span class="clock" data-tauri-drag-region={app.tuned.frameless ? '' : undefined}>{clock}</span>
  {#if app.tuned.frameless}<WindowControls />{/if}
</div>

<style>
  .status-line {
    height: var(--bar-h, calc(30px * var(--k-topbar, 1)));
    box-sizing: border-box;
    display: flex;
    align-items: center;
    gap: calc(22px * var(--k-topbar, 1));
    padding: 0 calc(16px * var(--k-topbar, 1));
    background: var(--bg-elev);
    border-bottom: 1px solid var(--border);
    font-family: var(--font-mono);
    font-size: calc(0.9em * var(--f-topbar, 1));
    color: var(--fg-muted);
    white-space: nowrap;
    overflow: hidden;
  }
  .brand {
    color: var(--accent);
    font-weight: 600;
  }
  .where {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    color: inherit;
  }
  .where:hover {
    color: var(--fg);
  }
  b {
    font-weight: 400;
    color: var(--fg);
  }
  .state.failed,
  .state.reconnecting {
    color: var(--warn);
  }
  .act {
    margin-left: auto;
  }
  .act button {
    color: var(--fg-muted);
    padding: 0 1px;
  }
  .act button:hover {
    text-decoration: underline;
  }
  .act button.hl {
    color: var(--accent);
  }
  .act button.priv {
    color: var(--c-lightblue);
  }
  .act button.msg {
    color: var(--fg);
  }
  .none {
    margin-left: calc(4px * var(--k-topbar-status, 1));
  }
  .clock {
    color: var(--fg);
  }
</style>
