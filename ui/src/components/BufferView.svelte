<script lang="ts">
  import { platformText } from '../lib/platform';
  import { app } from '../lib/app.svelte';
  import { keyLabel, kindGlyph, pace, plain, shortLabel } from '../lib/format';
  import { layout } from '../lib/layout.svelte';
  import type { BufferState } from '../lib/store';
  import { cssColor, nickHue } from '../lib/colors';
  import ActivityGauge from './ActivityGauge.svelte';
  import Composer from './Composer.svelte';
  import ContextMenu, { SEPARATOR, type MenuEntry, type MenuItem } from './ContextMenu.svelte';
  import FindBar from './FindBar.svelte';
  import Icon from './Icon.svelte';
  import Nicklist from './Nicklist.svelte';
  import Search from './Search.svelte';
  import Spans from './Spans.svelte';
  import Timeline from './Timeline.svelte';

  /** `pane`: in a split view (W3), the pane typed in (`current`) or the other (`beside`). */
  let { buffer, pane = 'only' }: { buffer: BufferState; pane?: 'only' | 'current' | 'beside' } = $props();
  const beside = $derived(pane === 'beside');
  let topicOpen = $state(false);
  let headerHeight = $state(56);

  const m = $derived(buffer.meta);
  /** Keys of a free-content buffer that run a command there (fset, script…). */
  const keys = $derived(app.prefs.show_buffer_keys ? (m.keys ?? []).filter((k) => k.command.startsWith('/')) : []);
  // Beside the chat when the window is wide enough (and the preference is on); otherwise an
  // overlay opened from the Members button.
  // In a split view there is no room for a member list beside each pane: it is an overlay, in
  // the pane typed in, as on a narrow window.
  const nicklistInline = $derived(layout.nicklistInline && pane === 'only');
  const showNicklist = $derived(nicklistInline && app.prefs.show_nicklist && m.has_nicklist && buffer.nicklist.nicks.length > 0);
  const nicklistOverlay = $derived(!nicklistInline && !beside && layout.nicklistOpen && m.has_nicklist);
  // The search panel takes the member list's place (beside the chat, or over it when narrow).
  const searchInline = $derived(app.searchOpen && nicklistInline);
  const searchOverlay = $derived(app.searchOpen && !nicklistInline && !beside);
  const membersOn = $derived(nicklistInline ? app.prefs.show_nicklist : layout.nicklistOpen && !beside);
  // With the buffer list in a drawer: is anything elsewhere asking for attention?
  const attentionElsewhere = $derived(
    !layout.sidebarInline &&
      app.metas.some((o) => {
        const c = o.id !== m.id ? app.store.buffers[o.id]?.hotlist.counts : undefined;
        return !!c && c[2] + c[3] > 0;
      }),
  );
  const pinned = $derived(app.isPinned(m));

  // Previews here: as in settings, on, or off.
  let previewMenu = $state<{ x: number; y: number } | null>(null);
  const previewItems = $derived.by((): MenuItem[] => {
    const over = app.mediaOverride(m);
    const item = (id: string, label: string, value: boolean | null): MenuItem => ({
      id,
      label,
      icon: over === value ? 'check' : undefined,
      onSelect: () => app.setMediaOverride(m, value),
    });
    return [
      item('previews-default', `Previews here: as in settings (${app.prefs.media_previews === 'off' ? 'off' : 'on'})`, null),
      item('previews-on', 'Previews here: on', true),
      item('previews-off', 'Previews here: off', false),
    ];
  });
  const isChannel = $derived(m.plugin === 'irc' && m.kind === 'channel');
  // A phone's width: pin, channel settings and previews leave the header for this menu, so the
  // buffer's name keeps its room.
  let moreMenu = $state<{ x: number; y: number } | null>(null);
  const moreItems = $derived.by((): MenuEntry[] => [
    { id: pinned ? 'unpin' : 'pin', label: pinned ? 'Unpin' : 'Pin to the top of the sidebar', icon: 'pin', onSelect: () => app.togglePin(m) },
    ...(isChannel ? [{ id: 'channel-settings', label: 'Channel settings…', icon: 'settings', onSelect: () => app.openChannelSettings(m) }] : []),
    SEPARATOR,
    ...previewItems,
  ]);
  /** The line above the title in themes that have one (lib/looks.ts `kindLine`), e.g. "Channel // libera". */
  const kindLabel = $derived(
    m.kind === 'channel'
      ? `Channel${m.server ? ` // ${m.server}` : ''}`
      : m.kind === 'private'
        ? `Private${m.server ? ` // ${m.server}` : ''}`
        : m.kind === 'server'
          ? 'Server'
          : m.plugin === 'core'
            ? 'Core'
            : m.plugin,
  );
  const memberCount = $derived(buffer.nicklist.nicks.filter((n) => n.visible).length);

  /** Concrete: the buffer's number (as Alt+1–9 counts) and mentions of you in the last day. */
  const number = $derived(app.look.numberBlock ? app.navOrder().indexOf(m.id) + 1 : 0);
  /** Concrete: messages in the last hour, kept current by a tick while the block shows. */
  let now = $state(Date.now());
  $effect(() => {
    if (!app.look.numberBlock) return;
    now = Date.now();
    const t = setInterval(() => (now = Date.now()), 30_000);
    return () => clearInterval(t);
  });
  const lastHour = $derived.by(() => {
    if (!number) return '';
    const p = pace(buffer.lines, now, buffer.hasMore);
    return `${p.count}${p.more ? '+' : ''}`;
  });
  const forYou = $derived.by(() => {
    if (!app.look.numberBlock) return 0;
    const since = Date.now() - 24 * 3600_000;
    return buffer.lines.filter((l) => l.highlight && l.date >= since).length;
  });

  /** Ember: the last five people to speak, newest first. */
  const faces = $derived.by(() => {
    if (!app.look.faces) return [];
    const out: { nick: string; color: string }[] = [];
    for (let i = buffer.lines.length - 1; i >= 0 && out.length < 5; i--) {
      const l = buffer.lines[i];
      if (!l.nick || l.event || l.self_msg || out.some((f) => f.nick === l.nick)) continue;
      const span = l.prefix.find((s) => s.text.includes(l.nick!)) ?? l.prefix.find((s) => s.fg);
      out.push({ nick: l.nick, color: cssColor(span?.fg) ?? `hsl(${nickHue(l.nick)} 55% 60%)` });
    }
    return out;
  });
  const initial = (nick: string) => nick.replace(/^[^\p{L}\p{N}]+/u, '').charAt(0).toUpperCase() || '?';

  function toggleNicklist() {
    if (nicklistInline) app.savePrefs({ ...app.prefs, show_nicklist: !app.prefs.show_nicklist });
    else layout.nicklistOpen = !layout.nicklistOpen;
  }
</script>

<!-- svelte-ignore a11y_no_static_element_interactions (focus follows a click or Tab into the pane) -->
<div
  class="view"
  class:with-nicklist={showNicklist || searchInline}
  class:beside
  data-pane={pane}
  data-buffer={m.name}
  onpointerdowncapture={() => beside && app.focusPane(m.id)}
  onfocusincapture={() => beside && app.focusPane(m.id)}
>
  <section class="main">
    <header bind:offsetHeight={headerHeight}>
      {#if !layout.sidebarInline}
        <button
          class="icon-btn buffers"
          class:on={layout.sidebarOpen}
          onclick={() => (layout.sidebarOpen = !layout.sidebarOpen)}
          title="Buffers"
          aria-label="Buffers"
          aria-expanded={layout.sidebarOpen}
          data-open-sidebar
        >
          <Icon name="menu" size={18} />
          {#if attentionElsewhere}<span class="attention" data-attention></span>{/if}
        </button>
      {/if}
      {#if number}
        <div class="number" title="{lastHour} messages in the last hour · Alt+{number <= 9 ? number : '…'}" data-number-block>
          <span class="no" data-buffer-no>{String(number).padStart(2, '0')}</span>
          <span class="pace" data-pace>{lastHour}</span>
          <small>Last hour</small>
        </div>
      {/if}
      <div class="title-block">
        {#if app.look.kindLine}<div class="kind" data-kind-label><span class="kind-mark"></span>{kindLabel}</div>{/if}
        <h1>
          <span class="name"
            >{#if app.cyber}<span class="glyph">{kindGlyph(m.kind)}</span>{shortLabel(m)}{:else if m.kind === 'channel'}<span class="glyph"
                >#</span
              >{shortLabel(m)}{:else}{m.label}{/if}</span
          >
          {#if m.modes}<span class="modes">{m.modes}</span>{/if}
        </h1>
        {#if plain(m.title).trim()}
          <!-- Not a button: it holds links. Its whole text is read out even when cut short on screen;
               a click (not on a link) shows it in full, as the button after it does from the keyboard. -->
          <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
          <div class="topic" class:open={topicOpen} onclick={(e) => !(e.target as Element).closest('a') && (topicOpen = !topicOpen)} title="Show full topic">
            <Spans spans={m.title} context={m} />
          </div>
          <button class="topic-toggle sr-only-focusable" aria-expanded={topicOpen} onclick={() => (topicOpen = !topicOpen)} data-topic-toggle
            >{topicOpen ? 'Shorten the topic' : 'Show the full topic'}</button
          >
        {/if}
      </div>
      {#if number}
        <div class="stats" data-number-stats>
          <span><small>People</small>{memberCount}</span>
          <span title="Mentions of you in the last 24 hours"><small>For you</small>{forYou}</span>
        </div>
      {/if}
      {#if faces.length}
        <div class="faces" aria-label="Recently here: {faces.map((f) => f.nick).join(', ')}" data-faces>
          {#each faces as f (f.nick)}<span style:--nc={f.color} title={f.nick}>{initial(f.nick)}</span>{/each}
        </div>
      {/if}
      <div class="actions">
        {#if app.status.offline_history}
          <span class="pill warn" data-offline-history title={platformText('WeeChat is not connected: these messages were kept on this computer')}>
            {platformText('Offline · history from this computer')}
          </span>
        {:else if app.status.state === 'reconnecting'}
          <span class="pill warn">Reconnecting…</span>
        {/if}
        <button
          class="icon-btn"
          class:on={app.searchOpen}
          onclick={() => (app.searchOpen ? (app.searchOpen = false) : app.openSearch())}
          title="Search messages"
          aria-label="Search messages"
          aria-pressed={app.searchOpen}
          data-search
        >
          <Icon name="search" size={16} />
        </button>
        {#if layout.headerFull}
          <button
            class="icon-btn"
            class:on={previewMenu !== null}
            title="Media previews in this buffer"
            aria-label="Media previews in this buffer"
            aria-haspopup="menu"
            data-previews-menu
            onclick={(e) => {
              const r = e.currentTarget.getBoundingClientRect();
              previewMenu = { x: r.right - 220, y: r.bottom + 4 };
            }}
          >
            <Icon name="image" size={16} />
          </button>
          {#if isChannel}
            <button class="icon-btn" onclick={() => app.openChannelSettings(m)} title="Channel settings" aria-label="Channel settings" data-channel-settings-open>
              <Icon name="settings" size={16} />
            </button>
          {/if}
          <button
            class="icon-btn"
            class:on={pinned}
            onclick={() => app.togglePin(m)}
            title={pinned ? 'Unpin' : 'Pin to the top of the sidebar'}
            aria-label="Pinned to the top of the sidebar"
            aria-pressed={pinned}
            data-pin
          >
            <Icon name="pin" size={16} />
          </button>
        {:else}
          <button
            class="icon-btn"
            class:on={moreMenu !== null}
            title="More"
            aria-label="More"
            aria-haspopup="menu"
            data-header-more
            onclick={(e) => {
              const r = e.currentTarget.getBoundingClientRect();
              moreMenu = { x: r.right - 240, y: r.bottom + 4 };
            }}
          >
            <Icon name="more" size={16} />
          </button>
        {/if}
        {#if m.has_nicklist}
          <button
            class="icon-btn"
            class:on={membersOn}
            onclick={toggleNicklist}
            title="Members"
            aria-expanded={layout.nicklistInline ? undefined : layout.nicklistOpen}
            data-members
          >
            <Icon name="users" size={17} />
            <!-- Named by what it shows: "Members 12" (the count is part of its name, WCAG 2.5.3). -->
            <span class="sr-only">Members</span>
            {#if memberCount}<span class="count">{memberCount}</span>{/if}
          </button>
        {/if}
        {#if pane !== 'only'}
          <button class="icon-btn" title="Close this pane" aria-label="Close this pane" data-close-pane onclick={() => app.closePane(m.id)}>
            <Icon name="x" size={16} />
          </button>
        {/if}
      </div>
    </header>
    {#if keys.length}
      <div class="keys" role="toolbar" aria-label="Keys of {m.label}" data-buffer-keys>
        {#each keys as k (k.key)}
          <button title={k.command} data-key={k.key} onclick={() => app.command(m.id, k.command).catch(() => {})}>{keyLabel(k.key)}</button>
        {/each}
      </div>
    {/if}
    {#if previewMenu}
      <ContextMenu items={previewItems} x={previewMenu.x} y={previewMenu.y} label="Previews" onClose={() => (previewMenu = null)} />
    {/if}
    {#if moreMenu}
      <ContextMenu items={moreItems} x={moreMenu.x} y={moreMenu.y} label="Buffer" onClose={() => (moreMenu = null)} />
    {/if}
    {#if app.find && !beside}<FindBar />{/if}
    {#if app.look.gauge}
      <div class="with-gauge"><Timeline {buffer} {beside} /><ActivityGauge {buffer} /></div>
    {:else}
      <Timeline {buffer} {beside} />
    {/if}
    <Composer meta={m} />
  </section>
  {#if searchInline}
    <Search />
  {:else if searchOverlay}
    <div class="overlay wide" style:top="{headerHeight}px" data-search-overlay><Search /></div>
  {:else if showNicklist}
    <Nicklist {buffer} />
  {:else if nicklistOverlay}
    <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
    <div class="scrim" style:top="{headerHeight}px" onclick={() => (layout.nicklistOpen = false)} data-nicklist-scrim></div>
    <div class="overlay" style:top="{headerHeight}px" data-nicklist-overlay><Nicklist {buffer} /></div>
  {/if}
</div>

<style>
  /* Split view: the pane not typed in is a little quieter. */
  .view.beside > .main > header {
    opacity: 0.72;
  }
  .keys {
    display: flex;
    gap: 6px;
    padding: 6px 16px;
    overflow-x: auto;
    scrollbar-width: thin;
    border-bottom: 1px solid var(--border);
    flex: none;
  }
  .keys button {
    flex: none;
    padding: 2px 8px;
    border-radius: 6px;
    border: 1px solid var(--border);
    background: var(--bg-elev);
    font-family: var(--font-mono, monospace);
    font-size: 0.8em;
    color: var(--fg-muted);
  }
  .keys button:hover {
    background: var(--bg-hover);
    color: var(--fg);
  }
  /* The kind line (themes with lib/looks.ts `kindLine`); each theme styles it its own way. */
  .kind {
    display: flex;
    align-items: center;
    gap: calc(6px * var(--k-header-kind, 1));
    margin-bottom: calc(2px * var(--k-header-kind, 1));
    color: var(--fg-faint);
    font-size: calc(0.75em * var(--f-header-kind, 1));
    font-weight: 600;
    letter-spacing: 0.08em;
    text-transform: uppercase;
    white-space: nowrap;
    overflow: hidden;
  }
  .kind-mark {
    flex: none;
    width: calc(6px * var(--k-header-kind, 1));
    height: calc(6px * var(--k-header-kind, 1));
    border-radius: 50%;
    background: var(--accent);
  }
  .view {
    position: relative;
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    grid-template-rows: minmax(0, 1fr);
    height: 100%;
    min-width: 0;
    overflow: hidden;
  }
  .view.with-nicklist {
    grid-template-columns: minmax(0, 1fr) var(--nicklist-w);
  }
  /* Narrow window: the member list slides over the chat from the right. */
  .overlay {
    position: absolute;
    inset: 0 0 0 auto;
    z-index: 30;
    width: min(260px, 80vw);
    box-shadow: var(--shadow);
    animation: slide-in 160ms var(--ease);
  }
  .overlay.wide {
    width: min(340px, 92vw);
  }
  .scrim {
    position: absolute;
    inset: 0;
    z-index: 29;
    background: rgba(8, 8, 14, 0.3);
  }
  @keyframes slide-in {
    from {
      transform: translateX(24px);
      opacity: 0;
    }
  }
  .buffers {
    position: relative;
    flex: none;
    margin-left: -6px;
  }
  .attention {
    position: absolute;
    top: calc(5px * var(--k-header-buttons, 1));
    right: calc(5px * var(--k-header-buttons, 1));
    width: calc(8px * var(--k-header-buttons, 1));
    height: calc(8px * var(--k-header-buttons, 1));
    border-radius: 50%;
    background: var(--danger);
    box-shadow: 0 0 0 2px var(--bg);
  }
  .main {
    position: relative;
    display: flex;
    flex-direction: column;
    min-width: 0;
    min-height: 0;
    height: 100%;
  }
  header {
    display: flex;
    align-items: center;
    gap: calc(12px * var(--k-header, 1));
    padding: calc(10px * var(--k-header, 1)) calc(14px * var(--k-header, 1)) calc(10px * var(--k-header, 1)) calc(18px * var(--k-header, 1));
    border-bottom: 1px solid var(--border);
    min-height: calc(56px * var(--k-header, 1));
    background: color-mix(in oklab, var(--bg) 92%, transparent);
    container-type: inline-size;
  }
  /* A narrow header (a small window, or large header text) keeps the title: the extras go. */
  @container (max-width: 640px) {
    .stats,
    .faces,
    .modes {
      display: none !important;
    }
  }
  @container (max-width: 600px) {
    .number {
      display: none !important;
    }
  }
  .title-block {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 1px;
  }
  h1 {
    margin: 0;
    font-size: calc(1.07em * var(--f-header-title, 1));
    font-weight: 700;
    display: flex;
    align-items: baseline;
    gap: calc(6px * var(--k-header-title, 1));
    white-space: nowrap;
    min-width: 0;
  }
  .name {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .glyph {
    color: var(--fg-faint);
    margin-right: calc(-3px * var(--k-header-title, 1));
  }
  /* Short of room, the modes give way before the name does. */
  .modes {
    flex-shrink: 100;
    min-width: 0;
    overflow: hidden;
    font-size: 0.72em;
    font-weight: 600;
    color: var(--fg-faint);
    border: 1px solid var(--border);
    border-radius: calc(6px * var(--k-header-title, 1));
    padding: 0 calc(5px * var(--k-header-title, 1));
  }
  .topic {
    cursor: pointer;
    text-align: left;
    color: var(--fg-muted);
    font-size: calc(0.86em * var(--f-header-topic, 1));
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
    max-width: 100%;
  }
  .topic.open {
    white-space: normal;
  }
  /* Shown only while focused from the keyboard (.sr-only-focusable). */
  .topic-toggle {
    align-self: flex-start;
    padding: 1px 8px;
    border: 1px solid var(--border);
    border-radius: 6px;
    background: var(--bg-input);
    color: var(--fg);
    font-size: 0.8em;
  }
  .actions {
    flex: none;
    display: flex;
    align-items: center;
    gap: calc(6px * var(--k-header-buttons, 1));
  }
  .actions .icon-btn {
    width: auto;
    padding: 0 calc(8px * var(--k-header-buttons, 1));
    gap: calc(5px * var(--k-header-buttons, 1));
    display: inline-flex;
  }
  .count {
    font-size: 0.8em;
    font-weight: 600;
  }
  .pill {
    font-size: 0.78em;
    font-weight: 650;
    padding: calc(3px * var(--k-header-buttons, 1)) calc(10px * var(--k-header-buttons, 1));
    border-radius: calc(999px * var(--k-header-buttons, 1));
  }
  /* Concrete: the number block and counts (themes/concrete.css gives the look). */
  .number {
    flex: none;
    position: relative;
    display: grid;
    place-content: center;
    justify-items: center;
    padding: 0 calc(8px * var(--k-header-title, 1));
  }
  .number .pace {
    font-size: calc(1.6em * var(--f-header-title, 1));
    font-weight: 900;
    font-variant-numeric: tabular-nums;
    line-height: 1;
  }
  .number small,
  .number .no {
    font-family: var(--font-mono);
    font-size: 0.62em;
    font-weight: 700;
    letter-spacing: 0.1em;
    text-transform: uppercase;
  }
  .number .no {
    position: absolute;
    top: calc(5px * var(--k-header-title, 1));
    left: calc(7px * var(--k-header-title, 1));
    opacity: 0.7;
  }
  .stats {
    flex: none;
    display: flex;
    gap: calc(14px * var(--k-header-title, 1));
  }
  .stats span {
    display: flex;
    flex-direction: column;
    font-weight: 800;
    font-size: 1.1em;
    line-height: 1.1;
  }
  .stats small {
    font-family: var(--font-mono);
    font-size: 0.58em;
    font-weight: 600;
    letter-spacing: 0.06em;
    text-transform: uppercase;
    color: var(--fg-muted);
  }
  /* Ember: recent speakers. */
  .faces {
    flex: none;
    display: flex;
    padding-left: calc(8px * var(--k-header-buttons, 1));
  }
  .faces span {
    width: calc(26px * var(--k-header-buttons, 1));
    height: calc(26px * var(--k-header-buttons, 1));
    margin-left: calc(-8px * var(--k-header-buttons, 1));
    border-radius: 50%;
    border: 2px solid var(--bg);
    display: grid;
    place-items: center;
    font-size: 0.75em;
    font-weight: 700;
    background: var(--nc);
    color: var(--bg);
  }
  /* Abyss: the timeline with its gauge beside it. */
  .with-gauge {
    flex: 1;
    min-height: 0;
    display: flex;
  }
  .with-gauge > :global(.timeline) {
    min-width: 0;
  }
  .pill.warn {
    color: var(--warn);
    background: color-mix(in oklab, var(--warn) 14%, transparent);
  }
</style>
