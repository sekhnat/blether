<script lang="ts">
  import { app } from '../lib/app.svelte';
  import { shortLabel, sidebarGroups } from '../lib/format';
  import type { BufferMeta } from '../lib/types';
  import ConfirmDialog from './ConfirmDialog.svelte';
  import ContextMenu, { type MenuItem } from './ContextMenu.svelte';
  import Icon from './Icon.svelte';

  const groups = $derived(sidebarGroups(app.metas));
  let collapsed = $state<Record<string, boolean>>({});

  function counts(m: BufferMeta) {
    return app.store.buffers[m.id]?.hotlist.counts ?? [0, 0, 0, 0];
  }

  function badge(m: BufferMeta): { n: number; cls: string } | null {
    const [, msg, priv, hl] = counts(m);
    if (hl) return { n: hl + priv + msg, cls: 'hl' };
    if (priv) return { n: priv + msg, cls: 'priv' };
    if (msg && (m.kind === 'channel' || m.kind === 'private')) return { n: msg, cls: 'msg' };
    return null;
  }

  const unread = (m: BufferMeta) => {
    const c = counts(m);
    return c[1] + c[2] + c[3] > 0;
  };

  let menu = $state<{ x: number; y: number } | null>(null);
  let confirmMarkAll = $state(false);

  const menuItems = $derived.by((): MenuItem[] => {
    const items: MenuItem[] = [];
    if (app.prefs.mark_all_read_menu) {
      items.push({
        id: 'mark-all-read',
        label: 'Mark all as read',
        icon: 'checkAll',
        disabled: !app.connected,
        onSelect: () => (app.prefs.mark_all_read_confirm ? (confirmMarkAll = true) : app.markAllRead()),
      });
    }
    return items;
  });

  function openMenu(e: MouseEvent) {
    const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
    menu = { x: r.left, y: r.bottom + 4 };
  }

  const statusLabel = $derived(
    {
      idle: 'Offline',
      connecting: 'Connecting…',
      connected: app.latency !== null ? `Connected · ${app.latency} ms` : 'Connected',
      reconnecting: app.status.retry_in_ms ? `Reconnecting in ${Math.ceil(app.status.retry_in_ms / 1000)}s` : 'Reconnecting…',
      failed: 'Connection failed',
    }[app.status.state],
  );
</script>

<aside class="sidebar">
  <header>
    <button class="profile" onclick={() => (app.connectOpen = true)} title="Connections">
      <span class="dot {app.status.state}"></span>
      <span class="meta">
        <strong>{app.profile?.name ?? 'WeeChat'}</strong>
        <small>{statusLabel}</small>
      </span>
    </button>
    {#if menuItems.length}
      <button class="icon-btn" title="More" aria-haspopup="menu" aria-expanded={!!menu} data-sidebar-menu onclick={openMenu}>
        <Icon name="more" size={18} stroke={2.6} />
      </button>
    {/if}
    <button class="icon-btn" title="Settings (Ctrl+,)" onclick={() => (app.settingsOpen = true)}>
      <Icon name="settings" size={17} />
    </button>
  </header>
  {#if menu}
    <ContextMenu items={menuItems} x={menu.x} y={menu.y} label="Sidebar" onClose={() => (menu = null)} />
  {/if}
  {#if confirmMarkAll}
    <ConfirmDialog
      title="Mark all as read?"
      message={app.prefs.sync_read_state
        ? "Every buffer is marked read here and in WeeChat: its hotlist is cleared and every read marker moves to the end, as seen in the terminal and other clients."
        : 'Every buffer is marked read in Blether. WeeChat\'s own unread list is not changed (read-state sync is off).'}
      confirmLabel="Mark all as read"
      onConfirm={() => {
        confirmMarkAll = false;
        app.markAllRead();
      }}
      onCancel={() => (confirmMarkAll = false)}
    />
  {/if}

  <button class="jump" onclick={() => (app.switcherOpen = true)}>
    <Icon name="search" size={15} />
    <span>Jump to…</span>
    <kbd>Ctrl K</kbd>
  </button>

  <nav>
    {#each groups as g (g.key)}
      <section>
        <div class="group-head">
          <button class="chev" class:closed={collapsed[g.key]} onclick={() => (collapsed[g.key] = !collapsed[g.key])} aria-label="Toggle {g.title}">
            <Icon name="chevron" size={13} stroke={2.2} />
          </button>
          {#if g.header}
            {@const h = g.header}
            <button class="group-title" class:active={app.current === h.id} onclick={() => app.select(h.id)}>
              {g.title}
            </button>
            {@const b = badge(h)}
            {#if b}<span class="badge {b.cls}">{b.n}</span>{/if}
          {:else}
            <span class="group-title static">{g.title}</span>
          {/if}
        </div>
        {#if !collapsed[g.key]}
          <ul>
            {#each g.items as m (m.id)}
              {@const b = badge(m)}
              <li>
                <button
                  class="item"
                  class:active={app.current === m.id}
                  class:unread={unread(m)}
                  onclick={() => app.select(m.id)}
                  title={m.name}
                >
                  <span class="glyph">
                    {#if m.kind === 'channel'}<Icon name="hash" size={14} />{:else if m.kind === 'private'}<Icon
                        name="at"
                        size={14}
                      />{:else}<Icon name="dot" size={14} stroke={5} />{/if}
                  </span>
                  <span class="label">{shortLabel(m)}</span>
                  {#if b}<span class="badge {b.cls}">{b.n > 999 ? '999+' : b.n}</span>{/if}
                </button>
              </li>
            {/each}
          </ul>
        {/if}
      </section>
    {/each}
  </nav>
</aside>

<style>
  .sidebar {
    display: flex;
    flex-direction: column;
    background: var(--bg-elev);
    border-right: 1px solid var(--border);
    min-width: 0;
    height: 100%;
  }
  header {
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 12px 10px 8px 12px;
  }
  .profile {
    flex: 1;
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 6px 8px;
    border-radius: 10px;
    text-align: left;
    min-width: 0;
  }
  .profile:hover {
    background: var(--bg-hover);
  }
  .meta {
    display: flex;
    flex-direction: column;
    min-width: 0;
  }
  .meta strong {
    font-size: 0.98em;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .meta small {
    color: var(--fg-faint);
    font-size: 0.8em;
  }
  .dot {
    width: 9px;
    height: 9px;
    border-radius: 50%;
    flex: none;
    background: var(--fg-faint);
    box-shadow: 0 0 0 3px color-mix(in oklab, currentColor 0%, transparent);
  }
  .dot.connected {
    background: var(--ok);
    box-shadow: 0 0 0 3px color-mix(in oklab, var(--ok) 22%, transparent);
  }
  .dot.connecting,
  .dot.reconnecting {
    background: var(--warn);
    animation: pulse 1.2s infinite;
  }
  .dot.failed {
    background: var(--danger);
  }
  @keyframes pulse {
    50% {
      opacity: 0.35;
    }
  }
  .jump {
    display: flex;
    align-items: center;
    gap: 8px;
    margin: 2px 12px 10px;
    height: 32px;
    padding: 0 10px;
    border-radius: 8px;
    background: var(--bg-input);
    border: 1px solid var(--border);
    color: var(--fg-faint);
    font-size: 0.92em;
  }
  .jump span {
    flex: 1;
    text-align: left;
  }
  .jump:hover {
    border-color: var(--border-strong);
    color: var(--fg-muted);
  }
  nav {
    flex: 1;
    overflow-y: auto;
    padding: 0 8px 16px;
  }
  section + section {
    margin-top: 10px;
  }
  .group-head {
    display: flex;
    align-items: center;
    gap: 2px;
    padding: 4px 4px 4px 0;
  }
  .chev {
    display: grid;
    place-items: center;
    width: 20px;
    height: 20px;
    color: var(--fg-faint);
    border-radius: 5px;
    transition: transform 140ms var(--ease);
  }
  .chev.closed {
    transform: rotate(-90deg);
  }
  .group-title {
    flex: 1;
    text-align: left;
    font-size: 0.75em;
    font-weight: 700;
    letter-spacing: 0.06em;
    text-transform: uppercase;
    color: var(--fg-faint);
    padding: 3px 6px;
    border-radius: 6px;
  }
  button.group-title:hover {
    color: var(--fg-muted);
    background: var(--bg-hover);
  }
  .group-title.active {
    color: var(--accent);
  }
  ul {
    list-style: none;
    margin: 0;
    padding: 0;
  }
  .item {
    width: 100%;
    display: flex;
    align-items: center;
    gap: 8px;
    height: 30px;
    padding: 0 8px 0 10px;
    border-radius: 8px;
    color: var(--fg-muted);
    transition: background 100ms, color 100ms;
  }
  .item:hover {
    background: var(--bg-hover);
    color: var(--fg);
  }
  .item.active {
    background: var(--bg-active);
    color: var(--fg);
  }
  .item.unread {
    color: var(--fg);
    font-weight: 650;
  }
  .glyph {
    display: grid;
    place-items: center;
    width: 16px;
    color: var(--fg-faint);
    flex: none;
  }
  .item.active .glyph {
    color: var(--accent);
  }
  .label {
    flex: 1;
    text-align: left;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .badge {
    flex: none;
    min-width: 20px;
    height: 18px;
    padding: 0 6px;
    border-radius: 9px;
    font-size: 0.72em;
    font-weight: 700;
    display: grid;
    place-items: center;
    background: var(--bg-active);
    color: var(--fg-muted);
  }
  .badge.priv {
    background: var(--accent);
    color: var(--accent-fg);
  }
  .badge.hl {
    background: var(--danger);
    color: #fff;
  }
</style>
