<script lang="ts">
  import { ANDROID, platformText } from '../lib/platform';
  import { layout } from '../lib/layout.svelte';
  import { badge as badgeOf, heat } from '../lib/activity';
  import { app } from '../lib/app.svelte';
  import { highlightGroup, kindGlyph, shortLabel, sidebarGroups, topMatch, type SidebarItem } from '../lib/format';
  import { connectionsSummary, statusText } from '../lib/status';
  import type { Conn } from '../lib/app.svelte';
  import type { BufferMeta, NotifyOverride } from '../lib/types';
  import ConfirmDialog from './ConfirmDialog.svelte';
  import ContextMenu, { SEPARATOR, type MenuEntry, type MenuItem } from './ContextMenu.svelte';
  import Icon from './Icon.svelte';

  let filter = $state('');
  /** Buffers with a highlight or a private message, under Mentions (when that setting is on). */
  const highlights = $derived(
    app.prefs.sidebar_highlights_on_top
      ? highlightGroup(app.allMetas, {
          counts: (id) => app.hotlists[id]?.counts,
          shown: app.shownIds,
          held: app.held,
          filter: app.prefs.sidebar_filter_field ? filter : '',
          pinned: (m) => app.isPinned(m),
        })
      : null,
  );
  const lifted = $derived(new Set(highlights?.items.map((it) => it.meta.id)));
  /** Each connection's groups (one section per connection when several are open; their keys
   *  then start with the profile id). */
  const sections = $derived(
    app.conns.map((conn) => {
      const metas = app.allMetas.filter((m) => app.owner[m.id] === conn.profileId);
      const groups = sidebarGroups(metas, {
        unreadOnly: app.prefs.sidebar_unread_only,
        includeLow: app.prefs.sidebar_unread_includes_low,
        pins: app.pinsOf(conn.profileId),
        respectWeechatPinned: app.prefs.respect_weechat_pinned,
        pinnedSection: app.prefs.pinned_section,
        groupByServer: app.prefs.sidebar_group_by_server,
        filter: app.prefs.sidebar_filter_field ? filter : '',
        includeHidden: app.prefs.show_hidden_buffers,
        current: app.current,
        counts: (id) => app.hotlists[id]?.counts,
        lifted,
      });
      const prefix = app.several ? `${conn.profileId}:` : '';
      return { conn, name: app.profileById(conn.profileId)?.name ?? 'WeeChat', groups: groups.map((g) => ({ ...g, key: prefix + g.key })) };
    }),
  );
  const groups = $derived([...(highlights ? [highlights] : []), ...sections.flatMap((s) => s.groups)]);
  /** Several connections: the header sums them up. */
  const summary = $derived(app.several ? connectionsSummary(app.conns.map((c) => c.status)) : null);
  let collapsed = $state<Record<string, boolean>>({});
  /** Buffer numbers (themes with lib/looks.ts `bufferNumbers`): Alt+1–9, or every buffer's. */
  const numbers = $derived(app.look.bufferNumbers);
  const navIndex = $derived(numbers ? new Map(app.navOrder().map((id, i) => [id, i + 1])) : null);
  /** Heat bars (River): the busiest buffer's unread messages fill a bar. */
  const heatMax = $derived(app.look.heat ? Math.max(0, ...app.metas.map((m) => unreadMessages(m))) : 0);

  function toggleUnreadOnly() {
    app.savePrefs({ ...app.prefs, sidebar_unread_only: !app.prefs.sidebar_unread_only });
  }

  function onFilterKey(e: KeyboardEvent) {
    if (e.key === 'Enter') {
      const m = topMatch(groups, filter);
      if (m) {
        app.select(m.id);
        filter = '';
      }
    } else if (e.key === 'Escape') {
      e.stopPropagation();
      filter = '';
    }
  }

  /** Notifications here: as in settings, always (every message) or never (G12). */
  function notifyItems(m: BufferMeta): MenuItem[] {
    const over = app.notifyOverride(m);
    const item = (id: string, label: string, value: NotifyOverride | null): MenuItem => ({
      id,
      label,
      icon: over === value ? 'check' : undefined,
      onSelect: () => app.setNotifyOverride(m, value).catch(() => {}),
    });
    return [
      item('notify-default', 'Notifications here: as in settings', null),
      item('notify-always', 'Notifications here: every message', 'always'),
      item('notify-never', 'Notifications here: never', 'mute'),
    ];
  }

  // Context menu on a buffer (right-click, or a long press on touch screens).
  let itemMenu = $state<{ x: number; y: number; meta: BufferMeta } | null>(null);
  const itemMenuItems = $derived.by((): MenuEntry[] => {
    if (!itemMenu) return [];
    const m = itemMenu.meta;
    const pinned = app.isPinned(m);
    const run = (cmd: string) => app.command(m.id, cmd).catch(() => {});
    const items: MenuEntry[] = [
      {
        id: 'find',
        label: 'Find in this buffer',
        icon: 'search',
        onSelect: () => {
          app.select(m.id);
          app.openFind();
        },
      },
      // Split view (W3): on a window wide enough for two (Ctrl+click does the same).
      ...(layout.splitFits && !ANDROID && m.id !== app.current
        ? [{ id: 'beside', label: 'Open beside', icon: 'plus' as const, onSelect: () => app.openBeside(m.id) }]
        : []),
      { id: pinned ? 'unpin' : 'pin', label: pinned ? 'Unpin' : 'Pin', icon: 'pin', onSelect: () => app.togglePin(m) },
      m.hidden
        ? { id: 'unhide', label: 'Unhide', icon: 'eye', onSelect: () => run('/buffer unhide') }
        : { id: 'hide', label: 'Hide', icon: 'eyeOff', onSelect: () => run('/buffer hide') },
      { id: 'copy-name', label: 'Copy name', icon: 'copy', onSelect: () => navigator.clipboard.writeText(m.name).catch(() => {}) },
      ...(m.plugin === 'irc' && m.kind === 'channel'
        ? [{ id: 'channel-settings', label: 'Channel settings…', icon: 'settings' as const, onSelect: () => app.openChannelSettings(m) }]
        : []),
      {
        id: 'logging',
        label: 'Logging…',
        icon: 'terminal',
        onSelect: () => {
          app.logsBuffer = m.name;
          app.openSettings('Logs');
        },
      },
      SEPARATOR,
      ...notifyItems(m),
      SEPARATOR,
      {
        id: 'clear',
        label: 'Clear messages',
        icon: 'trash',
        danger: true,
        onSelect: () =>
          (app.ask = {
            title: `Clear ${m.label}?`,
            message: 'WeeChat removes every message of this buffer, for every client. This cannot be undone.',
            confirmLabel: 'Clear',
            danger: true,
            onConfirm: () => run('/buffer clear'),
          }),
      },
    ];
    // WeeChat's core buffer cannot be closed.
    if (m.name !== 'core.weechat') {
      const leave = m.plugin === 'irc' && m.kind === 'channel';
      items.push({
        id: 'close',
        label: leave ? 'Leave and close' : 'Close',
        icon: 'x',
        danger: true,
        onSelect: () =>
          (app.ask = {
            title: leave ? `Leave ${m.label}?` : `Close ${m.label}?`,
            message: leave
              ? `You leave the channel on ${m.server} and its buffer is closed in WeeChat.`
              : 'The buffer is closed in WeeChat, for every client.',
            confirmLabel: leave ? 'Leave' : 'Close',
            danger: true,
            onConfirm: () => run('/buffer close'),
          }),
      });
    }
    return items;
  });
  function onItemMenu(e: MouseEvent, meta: BufferMeta) {
    e.preventDefault();
    itemMenu = { x: e.clientX, y: e.clientY, meta };
  }
  let pressTimer: ReturnType<typeof setTimeout> | undefined;
  $effect(() => () => clearTimeout(pressTimer));
  function onPressStart(e: PointerEvent, meta: BufferMeta) {
    if (e.pointerType !== 'touch') return;
    const { clientX: x, clientY: y } = e;
    pressTimer = setTimeout(() => (itemMenu = { x, y, meta }), 500);
  }
  const onPressEnd = () => clearTimeout(pressTimer);

  function counts(m: BufferMeta) {
    return app.store.buffers[m.id]?.hotlist.counts ?? [0, 0, 0, 0];
  }

  const badge = (m: BufferMeta) => badgeOf(m.kind, counts(m));

  function unreadMessages(m: BufferMeta) {
    const c = counts(m);
    return c[1] + c[2] + c[3];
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
    if (app.away.length) {
      items.push({ id: 'back', label: "I'm back", icon: 'checkAll', disabled: !app.connected, onSelect: () => app.back().catch(() => {}) });
    } else {
      items.push({ id: 'away', label: 'Set away…', icon: 'moon', disabled: !app.connected, onSelect: () => app.setAway() });
    }
    if (app.uploadsOn && app.prefs.upload_history) {
      items.push({ id: 'shares', label: 'Shares', icon: 'upload', onSelect: () => app.openShares() });
    }
    // Hidden buffers are not listed: offer a way to bring them back.
    const hidden = !app.prefs.show_hidden_buffers ? app.allMetas.filter((m) => m.hidden) : [];
    if (hidden.length) {
      items.push({
        id: 'unhide-all',
        label: `Unhide all (${hidden.length} hidden)`,
        icon: 'eye',
        // In every connection with some hidden: each WeeChat its own.
        onSelect: () => {
          const one = new Map<string, number>();
          for (const m of hidden) {
            const p = app.profileOf(m.id);
            if (p && !one.has(p)) one.set(p, m.id);
          }
          for (const id of one.values()) app.command(id, '/buffer unhide -all').catch(() => {});
        },
      });
    }
    return items;
  });

  /** A connection's menu (its section header, when several are open). */
  let connMenu = $state<{ x: number; y: number; conn: Conn } | null>(null);
  const connMenuItems = $derived.by((): MenuItem[] => {
    if (!connMenu) return [];
    const c = connMenu.conn;
    const items: MenuItem[] = [{ id: 'connections', label: 'Connections…', icon: 'server', onSelect: () => (app.connectOpen = true) }];
    if (c.status.state === 'reconnecting') items.push({ id: 'reconnect-now', label: 'Reconnect now', icon: 'plug', onSelect: () => app.retryNow(c.profileId).catch(() => {}) });
    items.push({ id: 'disconnect', label: 'Disconnect', icon: 'power', danger: true, onSelect: () => app.disconnect(c.profileId).catch(() => {}) });
    return items;
  });
  function onConnMenu(e: MouseEvent, conn: Conn) {
    e.preventDefault();
    const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
    connMenu = e.type === 'contextmenu' ? { x: e.clientX, y: e.clientY, conn } : { x: r.left, y: r.bottom + 4, conn };
  }

  /** A connection's unread messages (its buffers' badges added up, for a collapsed section). */
  function connUnread(conn: Conn): number {
    let n = 0;
    for (const id of conn.store.order) {
      const c = app.store.buffers[id]?.hotlist.counts;
      if (c) n += c[1] + c[2] + c[3];
    }
    return n;
  }

  function openMenu(e: MouseEvent) {
    const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
    menu = { x: r.left, y: r.bottom + 4 };
  }

  const statusLabel = $derived(statusText(app.status));
</script>

{#snippet bufferItem(it: SidebarItem, groupKey: string)}
  {@const m = it.meta}
  {@const b = badge(m)}
  <li>
    <button
      class="item"
      class:active={app.view === 'buffer' && app.current === m.id}
      aria-current={app.view === 'buffer' && app.current === m.id ? 'page' : undefined}
      class:beside={!!app.splitBuffer && app.split === m.id}
      class:unread={unread(m)}
      class:pinned={it.pinned}
      class:hidden={m.hidden}
      onclick={(e) => ((e.ctrlKey || e.metaKey) && layout.splitFits && !ANDROID ? app.openBeside(m.id) : app.select(m.id))}
      oncontextmenu={(e) => onItemMenu(e, m)}
      onpointerdown={(e) => onPressStart(e, m)}
      onpointerup={onPressEnd}
      onpointercancel={onPressEnd}
      onpointerleave={onPressEnd}
      title={m.name}
      data-buffer={m.name}
    >
      {#if numbers === 'all'}<span class="num">{String(navIndex?.get(m.id) ?? 0).padStart(2, '0')}</span>{/if}
      <span class="glyph" data-kind={m.kind}>
        {#if app.cyber}{kindGlyph(m.kind)}{:else if m.kind === 'channel'}<Icon name="hash" size={14} />{:else if m.kind === 'private'}<Icon
            name="at"
            size={14}
          />{:else if m.kind === 'server'}<Icon name="server" size={14} />{:else}<Icon name="dot" size={14} stroke={5} />{/if}
      </span>
      {#if heatMax}
        {@const h = heat(unreadMessages(m), heatMax)}
        <span class="heat" aria-hidden="true" data-heat><span style:width="{h}%"></span></span>
      {/if}
      <span class="label">{shortLabel(m)}{#if it.detail}<small class="detail">{it.detail}</small>{/if}</span>
      {#if it.pinned && groupKey !== 'pinned'}<span class="pin-mark" title="Pinned"
          >{#if app.cyber}▲{:else}<Icon name="pin" size={12} />{/if}</span
        >{/if}
      {#if b}<span class="badge {b.cls}">{b.n > 999 ? '999+' : b.n}</span>
      {:else if navIndex && numbers === 'alt'}
        {@const n = navIndex.get(m.id) ?? 0}
        {#if n >= 1 && n <= 9}<span class="index" title="Alt+{n}">{String(n).padStart(2, '0')}</span>{/if}
      {/if}
    </button>
  </li>
{/snippet}

{#snippet jump()}
  {#if app.prefs.sidebar_filter_field}
    <label class="jump filter">
      <Icon name="search" size={15} />
      <input type="search" placeholder="Filter buffers" aria-label="Filter buffers" bind:value={filter} onkeydown={onFilterKey} data-sidebar-filter />
    </label>
  {:else}
    <button class="jump" onclick={() => (app.switcherOpen = true)}>
      <Icon name="search" size={15} />
      <span>Jump to…</span>
      <kbd>Ctrl K</kbd>
    </button>
  {/if}
{/snippet}

<aside class="sidebar">
  <!-- Cyber: the connection lives in the top bar; the jump field comes first, then a "Buffers" rule. -->
  {#if app.cyber}{@render jump()}{/if}
  <header>
    {#if app.cyber}
      <span class="section-label">Buffers</span>
      <span class="rule"></span>
    {:else}
      <button class="profile" onclick={() => (app.connectOpen = true)} title="Connections">
        {#if summary}
          <span class="dot {summary.state}"></span>
          <span class="meta">
            <strong data-connections-count>{app.conns.length} connections</strong>
            <small data-status-text
              >{summary.text}{#if app.away.length}<span class="away-note" data-away-note title="Away: {app.away[0].message}"> · away</span>{/if}</small
            >
          </span>
        {:else}
          <span class="dot {app.status.state}"></span>
          <span class="meta">
            <strong>{app.profile?.name ?? 'WeeChat'}</strong>
            <small title={app.status.message ?? undefined} data-status-text
              >{statusLabel}{#if app.away.length}<span class="away-note" data-away-note title="Away: {app.away[0].message}"> · away</span>{/if}</small
            >
          </span>
        {/if}
      </button>
    {/if}
    {#if app.prefs.sidebar_unread_button}
      <button
        class="icon-btn"
        class:on={app.prefs.sidebar_unread_only}
        title={app.prefs.sidebar_unread_only ? 'Show all buffers' : 'Only show buffers with unread messages'}
        aria-label="Only buffers with unread messages"
        aria-pressed={app.prefs.sidebar_unread_only}
        data-sidebar-unread
        onclick={toggleUnreadOnly}
      >
        <Icon name="filter" size={app.cyber ? 14 : 16} />
      </button>
    {/if}
    {#if menuItems.length}
      <button class="icon-btn" title="More" aria-label="More" aria-haspopup="menu" aria-expanded={!!menu} data-sidebar-menu onclick={openMenu}>
        <Icon name="more" size={app.cyber ? 16 : 18} stroke={2.6} />
      </button>
    {/if}
    <button class="icon-btn" title={platformText('Settings (Ctrl+,)')} aria-label="Settings" onclick={() => (app.settingsOpen = true)}>
      <Icon name="settings" size={app.cyber ? 14 : 17} />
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

  {#if itemMenu}
    <ContextMenu items={itemMenuItems} x={itemMenu.x} y={itemMenu.y} label="Buffer" onClose={() => (itemMenu = null)} />
  {/if}
  {#if connMenu}
    <ContextMenu items={connMenuItems} x={connMenu.x} y={connMenu.y} label="Connection" onClose={() => (connMenu = null)} />
  {/if}

  {#if !app.cyber}{@render jump()}{/if}

  {#if app.look.bufferTable}
    <div class="table-head" aria-hidden="true" data-buffer-table-head><span>No.</span><span>Buffer</span><span>New</span></div>
  {/if}
  <nav>
    <ul class="views">
      <li>
        <button
          class="item"
          class:active={app.view === 'mentions'}
          aria-current={app.view === 'mentions' ? 'page' : undefined}
          class:unread={app.newMentions > 0}
          onclick={() => app.openMentions()}
          title="Lines that mentioned you, and private messages"
          data-mentions-entry
        >
          <span class="glyph"><Icon name="at" size={14} /></span>
          <span class="label">Mentions</span>
          {#if app.newMentions}<span class="badge hl" data-mentions-count>{app.newMentions > 999 ? '999+' : app.newMentions}</span>{/if}
        </button>
      </li>
    </ul>
    {#if highlights}
      <section data-group="highlights">
        <div class="group-head">
          <button class="chev" class:closed={collapsed.highlights} onclick={() => (collapsed.highlights = !collapsed.highlights)} aria-label="Toggle Highlights">
            <Icon name="chevron" size={13} stroke={2.2} />
          </button>
          <span class="group-title static">Highlights</span>
        </div>
        {#if !collapsed.highlights}
          <ul>
            {#each highlights.items as it (it.meta.id)}
              {@render bufferItem(it, highlights.key)}
            {/each}
          </ul>
        {/if}
      </section>
    {/if}
    {#each sections as sec (sec.conn.profileId)}
      {@const conn = sec.conn}
      {@const connKey = `conn:${conn.profileId}`}
      {#if app.several}
        {@const n = connUnread(conn)}
        <div class="conn-head" data-connection={sec.name}>
          <button class="chev" class:closed={collapsed[connKey]} onclick={() => (collapsed[connKey] = !collapsed[connKey])} aria-label="Toggle {sec.name}">
            <Icon name="chevron" size={13} stroke={2.2} />
          </button>
          <span class="dot {conn.status.state}"></span>
          <button class="conn-name" onclick={(e) => onConnMenu(e, conn)} oncontextmenu={(e) => onConnMenu(e, conn)} title={conn.status.message ?? sec.name}
            >{sec.name}</button
          >
          {#if conn.status.problem}
            <button class="conn-fix" onclick={() => (app.connectOpen = true)} data-connection-problem>Sign in</button>
          {:else if conn.status.state !== 'connected'}
            <small class="conn-state" data-connection-state>{statusText(conn.status, { short: true })}</small>
          {:else if collapsed[connKey] && n}
            <span class="badge">{n > 999 ? '999+' : n}</span>
          {/if}
        </div>
      {/if}
      {#if !(app.several && collapsed[connKey])}
    {#each sec.groups as g (g.key)}
      <section data-group={g.key}>
        {#if g.title}
          <div class="group-head">
            <button class="chev" class:closed={collapsed[g.key]} onclick={() => (collapsed[g.key] = !collapsed[g.key])} aria-label="Toggle {g.title}">
              <Icon name="chevron" size={13} stroke={2.2} />
            </button>
            {#if g.header}
              {@const h = g.header}
              <button
                class="group-title"
                class:active={app.view === 'buffer' && app.current === h.id}
                aria-current={app.view === 'buffer' && app.current === h.id ? 'page' : undefined}
                onclick={() => app.select(h.id)}
                oncontextmenu={(e) => onItemMenu(e, h)}
                title={h.name}
              >
                {g.title}
              </button>
              {@const b = badge(h)}
              {#if b}<span class="badge {b.cls}">{b.n}</span>{/if}
              {#if h.plugin === 'irc' && h.kind === 'server' && h.server && h.local_variables.nick}
                {@const profileId = app.owner[h.id]}
                <button
                  class="join-btn"
                  title="Join a channel on {h.server}"
                  aria-label="Join a channel on {h.server}"
                  onclick={() => profileId && (app.joinOpen = { profileId, server: h.server! })}
                  data-join-open={h.server}><Icon name="plus" size={13} stroke={2.2} /></button
                >
              {/if}
            {:else}
              <span class="group-title static">{g.title}</span>
            {/if}
          </div>
        {/if}
        {#if !collapsed[g.key]}
          <ul>
            {#each g.items as it (it.meta.id)}
              {@render bufferItem(it, g.key)}
            {/each}
          </ul>
        {/if}
      </section>
    {/each}
      {/if}
    {/each}
    {#if !groups.length && !app.several}
      <p class="empty" data-sidebar-empty>
        {app.prefs.sidebar_filter_field && filter.trim() ? 'No matches' : app.prefs.sidebar_unread_only ? 'All caught up' : 'No buffers'}
      </p>
    {/if}
  </nav>
</aside>

<style>
  .sidebar {
    display: flex;
    flex-direction: column;
    background: var(--bg-elev);
    border-right: 1px solid var(--border);
    min-width: 0;
    min-height: 0;
    height: 100%;
    overflow: hidden;
  }
  header {
    display: flex;
    align-items: center;
    gap: calc(6px * var(--k-sidebar, 1));
    padding: calc(12px * var(--k-sidebar, 1)) calc(10px * var(--k-sidebar, 1)) calc(8px * var(--k-sidebar, 1)) calc(12px * var(--k-sidebar, 1));
  }
  .profile {
    flex: 1;
    display: flex;
    align-items: center;
    gap: calc(10px * var(--k-sidebar, 1));
    padding: calc(6px * var(--k-sidebar, 1)) calc(8px * var(--k-sidebar, 1));
    border-radius: calc(10px * var(--k-sidebar, 1));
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
    width: calc(9px * var(--k-sidebar, 1));
    height: calc(9px * var(--k-sidebar, 1));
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
    gap: calc(8px * var(--k-sidebar-jump, 1));
    margin: calc(2px * var(--k-sidebar-jump, 1)) calc(12px * var(--k-sidebar-jump, 1)) calc(10px * var(--k-sidebar-jump, 1));
    height: calc(32px * var(--k-sidebar-jump, 1));
    padding: 0 calc(10px * var(--k-sidebar-jump, 1));
    border-radius: calc(8px * var(--k-sidebar-jump, 1));
    background: var(--bg-input);
    border: 1px solid var(--border);
    color: var(--fg-faint);
    font-size: calc(0.92em * var(--f-sidebar-jump, 1));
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
    min-height: 0;
    overflow-y: auto;
    overscroll-behavior: contain;
    padding: 0 calc(8px * var(--k-sidebar, 1)) calc(16px * var(--k-sidebar, 1));
  }
  section + section {
    margin-top: calc(10px * var(--k-sidebar, 1));
  }
  /* Several connections: a header per connection, above its groups. */
  .conn-head {
    display: flex;
    align-items: center;
    gap: calc(6px * var(--k-sidebar-labels, 1));
    padding: calc(6px * var(--k-sidebar-labels, 1)) calc(4px * var(--k-sidebar-labels, 1)) calc(2px * var(--k-sidebar-labels, 1)) 0;
    border-top: 1px solid var(--border);
    margin-top: calc(6px * var(--k-sidebar-labels, 1));
  }
  .conn-head:first-of-type {
    border-top: none;
    margin-top: 0;
  }
  .conn-head .dot {
    width: calc(7px * var(--k-sidebar, 1));
    height: calc(7px * var(--k-sidebar, 1));
  }
  .conn-name {
    flex: 1;
    min-width: 0;
    text-align: left;
    font-weight: 650;
    color: var(--fg);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    padding: calc(2px * var(--k-sidebar-labels, 1)) calc(4px * var(--k-sidebar-labels, 1));
    border-radius: calc(6px * var(--k-sidebar-labels, 1));
  }
  .conn-name:hover {
    background: var(--bg-hover);
  }
  .conn-state {
    color: var(--fg-faint);
    white-space: nowrap;
  }
  .conn-fix {
    font-size: 0.85em;
    color: var(--danger);
    border: 1px solid currentColor;
    border-radius: calc(6px * var(--k-sidebar-labels, 1));
    padding: 0 calc(6px * var(--k-sidebar-labels, 1));
  }
  .group-head {
    display: flex;
    align-items: center;
    gap: calc(2px * var(--k-sidebar-labels, 1));
    padding: calc(4px * var(--k-sidebar-labels, 1)) calc(4px * var(--k-sidebar-labels, 1)) calc(4px * var(--k-sidebar-labels, 1)) 0;
  }
  .chev {
    display: grid;
    place-items: center;
    width: calc(20px * var(--k-sidebar-labels, 1));
    height: calc(20px * var(--k-sidebar-labels, 1));
    color: var(--fg-faint);
    border-radius: calc(5px * var(--k-sidebar-labels, 1));
    transition: transform 140ms var(--ease);
  }
  .chev.closed {
    transform: rotate(-90deg);
  }
  .group-title {
    flex: 1;
    text-align: left;
    font-size: calc(0.75em * var(--f-sidebar-labels, 1));
    font-weight: 700;
    letter-spacing: 0.06em;
    text-transform: uppercase;
    color: var(--fg-faint);
    padding: calc(3px * var(--k-sidebar-labels, 1)) calc(6px * var(--k-sidebar-labels, 1));
    border-radius: calc(6px * var(--k-sidebar-labels, 1));
  }
  .join-btn {
    display: grid;
    place-items: center;
    width: calc(20px * var(--k-sidebar-labels, 1));
    height: calc(20px * var(--k-sidebar-labels, 1));
    color: var(--fg-faint);
    border-radius: calc(5px * var(--k-sidebar-labels, 1));
    opacity: 0;
    transition: opacity 120ms var(--ease);
  }
  .group-head:hover .join-btn,
  .join-btn:focus-visible {
    opacity: 1;
  }
  /* No hover on a touch screen: always shown. */
  @media (hover: none) {
    .join-btn {
      opacity: 1;
    }
  }
  .join-btn:hover {
    color: var(--fg);
    background: var(--bg-hover);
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
  ul.views {
    margin-bottom: calc(6px * var(--k-sidebar-names, 1));
  }
  .item {
    width: 100%;
    display: flex;
    align-items: center;
    gap: calc(8px * var(--k-sidebar-names, 1));
    height: calc(30px * var(--k-sidebar-names, 1));
    padding: 0 calc(8px * var(--k-sidebar-names, 1)) 0 calc(10px * var(--k-sidebar-names, 1));
    border-radius: calc(8px * var(--k-sidebar-names, 1));
    color: var(--fg-muted);
    transition: background 100ms, color 100ms;
  }
  .item:hover {
    background: var(--bg-hover);
    color: var(--fg);
  }
  .item.hidden {
    opacity: 0.6;
    font-style: italic;
  }
  /* Split view: the buffer shown in the other pane. */
  .item.beside {
    box-shadow: inset 2px 0 0 var(--accent);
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
    width: calc(16px * var(--k-sidebar-marks, 1));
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
  .detail {
    margin-left: calc(6px * var(--k-sidebar-names, 1));
    font-size: 0.8em;
    font-weight: 400;
    color: var(--fg-faint);
  }
  .pin-mark {
    display: grid;
    color: var(--fg-faint);
    flex: none;
  }
  .empty {
    margin: calc(24px * var(--k-sidebar, 1)) calc(12px * var(--k-sidebar, 1));
    text-align: center;
    color: var(--fg-faint);
    font-size: 0.92em;
  }
  .filter input {
    flex: 1;
    min-width: 0;
    background: none;
    border: none;
    outline: none;
    color: var(--fg);
    font: inherit;
  }
  .filter:focus-within {
    border-color: var(--accent);
  }
  .badge {
    flex: none;
    min-width: calc(20px * var(--k-sidebar-badges, 1));
    height: calc(18px * var(--k-sidebar-badges, 1));
    padding: 0 calc(6px * var(--k-sidebar-badges, 1));
    border-radius: calc(9px * var(--k-sidebar-badges, 1));
    font-size: calc(0.72em * var(--f-sidebar-badges, 1) / var(--f-sidebar-names, 1));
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
    color: var(--danger-fg, #fff);
  }
  /* Themes with every buffer numbered (Console, Concrete), heat bars (River), a table head
     (Concrete): plain defaults here, each theme's style sheet gives the look. */
  .num {
    flex: none;
    min-width: 2ch;
    font-family: var(--font-mono);
    font-size: calc(0.86em * var(--f-sidebar-marks, 1) / var(--f-sidebar-names, 1));
    font-weight: 400;
    color: var(--fg-faint);
    text-align: right;
    font-variant-numeric: tabular-nums;
  }
  .heat {
    position: relative;
    flex: none;
    width: calc(28px * var(--k-sidebar-marks, 1));
    height: calc(4px * var(--k-sidebar-marks, 1));
    border-radius: calc(2px * var(--k-sidebar-marks, 1));
    background: var(--border-strong);
    overflow: hidden;
  }
  .heat > span {
    position: absolute;
    inset: 0 auto 0 0;
    background: var(--accent);
  }
  .table-head {
    display: grid;
    grid-template-columns: calc(44px * var(--k-sidebar-labels, 1)) minmax(0, 1fr) auto;
    padding: calc(8px * var(--k-sidebar-labels, 1)) calc(12px * var(--k-sidebar-labels, 1));
    font-family: var(--font-mono);
    font-size: calc(0.75em * var(--f-sidebar-labels, 1));
    font-weight: 600;
    letter-spacing: 0.08em;
    text-transform: uppercase;
    color: var(--fg-muted);
  }
</style>
