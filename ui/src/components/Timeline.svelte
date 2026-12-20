<script lang="ts">
  import { tick, untrack } from 'svelte';
  import { app } from '../lib/app.svelte';
  import { cssColor, nickHue } from '../lib/colors';
  import { ANCHOR, REFLOW, RowCache, dropPrefix, eventSummary, findLine, formatTime, isMessage, linesAppended, plain } from '../lib/format';
  import type { Reveal } from '../lib/app.svelte';
  import { textRanges, type FindHit } from '../lib/find';
  import type { BufferState } from '../lib/store';
  import type { LineView } from '../lib/types';
  import Icon from './Icon.svelte';
  import Embeds from './Embeds.svelte';
  import Spans from './Spans.svelte';

  /** `beside`: the pane not typed in, in a split view (its own "new" marker, no find). */
  let { buffer, beside = false }: { buffer: BufferState; beside?: boolean } = $props();

  const STEP = 200;
  /** The most lines drawn at once: scrolled up further than that, the newest are no longer
   *  drawn (again on the way back down), so a long read back keeps the page light. */
  const MAX_ROWS = 3 * STEP;
  let el: HTMLDivElement;
  /** Lines drawn, ending at `end`. */
  let windowSize = $state(STEP);
  /** The newest line drawn, while those after it are not (scrolled up); `null`: the newest. */
  let endId = $state<number | null>(null);
  let atBottom = $state(true);
  let loading = $state(false);
  let expanding = false;
  let expanded = $state<Record<string, boolean>>({});
  let newSinceScroll = $state(0);
  let lastBufferId: number | null = null;
  let lastCount = 0;
  /** The newest line when last looked at: lines after it are new (not older ones loaded). */
  let lastId: number | null = null;

  const lines = $derived(buffer.lines);
  const end = $derived.by(() => {
    if (endId === null) return lines.length;
    for (let i = lines.length - 1; i >= 0; i--) if (lines[i].id === endId) return i + 1;
    return lines.length;
  });
  const start = $derived(Math.max(0, end - windowSize));
  const visible = $derived(start === 0 && end === lines.length ? lines : lines.slice(start, end));

  /** Past [`MAX_ROWS`], the newest lines drawn go (they are below the view). */
  function dropNewest() {
    if (end - start <= MAX_ROWS) return;
    const keep = start + MAX_ROWS;
    endId = lines[keep - 1].id;
    windowSize = MAX_ROWS;
  }
  // Rows keep their objects across updates: only new or changed ones are rendered again.
  const rowCache = new RowCache();
  const rows = $derived(
    rowCache.rows(buffer.meta.id, visible, {
      readMarker: beside ? app.splitMarker : app.marker,
      showEvents: app.prefs.show_join_part,
      away: buffer.away,
      showFiltered: !app.prefs.hide_filtered_lines,
    }),
  );
  // Some themes (Cyber, Console, Concrete) always use the IRC grid; their "Cozy" only spaces
  // the rows out.
  const compact = $derived(app.prefs.layout === 'compact' || app.look.ircGrid);
  const cozyGrid = $derived(app.look.ircGrid && app.prefs.layout !== 'compact');
  /** Themes with an unread label: lines after the unread marker, shown on it. */
  const unreadLabel = $derived(app.look.unreadLabel);
  const unreadCount = $derived.by(() => {
    if (!unreadLabel) return 0;
    let count = 0;
    let after = false;
    for (const r of rows) {
      if (r.kind === 'unread') after = true;
      else if (after && r.kind === 'line') count++;
    }
    return count;
  });
  const h24 = $derived(app.prefs.time_format_24h);
  /** Buffer context for message text: channel links (IRC), swatches, maths. */
  const ctx = $derived({ id: buffer.meta.id, plugin: buffer.meta.plugin, server: buffer.meta.server });

  // Buffer switch: reset the window and jump to the unread marker or the bottom.
  $effect(() => {
    const id = buffer.meta.id;
    if (id === lastBufferId) return;
    lastBufferId = id;
    untrack(() => {
      windowSize = STEP;
      endId = null;
      expanded = {};
      newSinceScroll = 0;
      lastCount = buffer.lines.length;
      lastId = buffer.lines[buffer.lines.length - 1]?.id ?? null;
      atBottom = true;
    });
    tick().then(() => {
      const marker = el?.querySelector('.unread-marker') as HTMLElement | null;
      if (marker && marker.offsetTop > el.clientHeight * 0.6) {
        el.scrollTop = marker.offsetTop - el.clientHeight * 0.3;
        atBottom = false;
      } else if (el) {
        el.scrollTop = el.scrollHeight;
      }
    });
  });

  // New lines: follow the bottom if we are there, otherwise count them. Older lines loaded
  // in front are not new: they are drawn by scrolling up (onScroll).
  $effect(() => {
    const count = lines.length;
    const last = lines[count - 1];
    untrack(() => {
      const added = linesAppended(lines, lastId, lastCount);
      if (added > 0 && last) {
        const ownLine = last.self_msg;
        if (atBottom || ownLine) {
          if (endId !== null) {
            endId = null;
            windowSize = STEP;
          } else {
            windowSize = Math.max(windowSize, STEP);
          }
          tick().then(() => el && (el.scrollTop = el.scrollHeight));
        } else {
          newSinceScroll += added;
          // Drawn below the view when the newest are; not when scrolled up past them.
          if (endId === null) {
            windowSize += added;
            tick().then(dropNewest);
          }
        }
      }
      lastCount = count;
      lastId = last?.id ?? null;
    });
  });

  // A line to show (from the Mentions view or a search): find it, loading older lines while
  // it is older than what is loaded, then bring it into view and flash it.
  let revealed = $state<number | null>(null);
  let revealNote = $state<string | null>(null);
  $effect(() => {
    const r = app.reveal;
    if (!r || r.bufferId !== buffer.meta.id) return;
    untrack(() => {
      app.reveal = null;
      revealLine(r);
    });
  });

  // Ended when the component goes: waits and timers stop touching it.
  let mounted = true;
  let noteTimer: ReturnType<typeof setTimeout> | undefined;
  let revealedTimer: ReturnType<typeof setTimeout> | undefined;
  $effect(() => () => {
    mounted = false;
    clearTimeout(anchorTimer);
    clearTimeout(noteTimer);
    clearTimeout(revealedTimer);
  });

  async function revealLine(r: Reveal) {
    // Given up once another buffer is shown here (the component stays across a switch), or
    // the component is gone.
    const gone = () => !mounted || buffer.meta.id !== r.bufferId;
    const wait = (ms: number) => new Promise((res) => setTimeout(res, ms));
    // After the buffer switch has placed the view.
    await tick();
    // A buffer synced without its lines gets them when shown (G24).
    for (let t = 0; t < 200 && !buffer.loaded && !gone(); t++) await wait(50);
    if (gone()) return;
    let line = findLine(buffer.lines, r);
    for (let i = 0; !line && i < 10 && buffer.hasMore && (buffer.lines[0]?.date ?? 0) >= r.date - 1000; i++) {
      const before = buffer.lines.length;
      loading = true;
      await app.loadMore(buffer.meta.id).catch(() => false);
      // The lines come as a delta on the event channel, not with the reply.
      for (let t = 0; t < 40 && buffer.lines.length === before && !gone(); t++) await wait(50);
      loading = false;
      if (gone()) return;
      line = findLine(buffer.lines, r);
    }
    const node = line ? await showLine(line) : null;
    if (gone()) return;
    if (!line || !node) {
      revealNote = 'This message is no longer in WeeChat.';
      clearTimeout(noteTimer);
      noteTimer = setTimeout(() => (revealNote = null), 4000);
      return;
    }
    revealed = line.id;
    const id = line.id;
    clearTimeout(revealedTimer);
    revealedTimer = setTimeout(() => revealed === id && (revealed = null), 2000);
  }

  // Find in the buffer (FindBar): the matches highlighted in place where they are shown
  // (::highlight(find) in app.css), and the one chosen brought into view.
  const PAINTS = typeof CSS !== 'undefined' && 'highlights' in CSS;
  let findShown = '';
  $effect(() => {
    const find = app.find;
    const hits = app.findHits;
    const hit = hits[app.findAt];
    void rows;
    // The highlights are the page's: the pane typed in paints them.
    if (beside) return;
    untrack(() => {
      if (!find || !hit) {
        findShown = '';
        clearFind();
        return;
      }
      const key = `${find.query}\n${hit.lineId}\n${hit.nth}`;
      const line = key !== findShown ? buffer.lines.find((l) => l.id === hit.lineId) : undefined;
      findShown = key;
      (line ? showLine(line) : tick()).then(() => paintFind(find.query, hits, hit));
    });
  });
  $effect(() => (beside ? undefined : clearFind));

  function clearFind() {
    if (!PAINTS) return;
    CSS.highlights.delete('find');
    CSS.highlights.delete('find-current');
  }

  function paintFind(query: string, hits: FindHit[], hit: FindHit) {
    if (!PAINTS || !el || app.find?.query !== query) return;
    const ids = new Set(hits.map((h) => h.lineId));
    const all: Range[] = [];
    let current: Range | undefined;
    for (const row of el.querySelectorAll<HTMLElement>('[data-line-id]')) {
      const id = Number(row.dataset.lineId);
      const message = ids.has(id) ? row.querySelector('.message') : null;
      if (!message) continue;
      const ranges = textRanges(message, query);
      all.push(...ranges);
      if (id === hit.lineId) current = ranges[hit.nth];
    }
    CSS.highlights.set('find', new Highlight(...all));
    if (current) CSS.highlights.set('find-current', new Highlight(current));
    else CSS.highlights.delete('find-current');
  }

  async function showLine(line: LineView): Promise<HTMLElement | null> {
    const index = buffer.lines.indexOf(line);
    if (index >= 0 && (index < start || index >= end)) {
      // Drawn from a little before it, up to a window after it.
      const newEnd = Math.min(buffer.lines.length, index + STEP);
      endId = newEnd >= buffer.lines.length ? null : buffer.lines[newEnd - 1].id;
      windowSize = newEnd - index + 20;
    }
    await tick();
    const node = el?.querySelector<HTMLElement>(`[data-line-id="${line.id}"]`);
    if (!node) return null;
    atBottom = false;
    el.scrollTop += node.getBoundingClientRect().top - el.getBoundingClientRect().top - el.clientHeight * 0.3;
    return node;
  }

  /**
   * Keep the line at the top of the view in place while older lines are inserted above it.
   * Lines loaded from WeeChat arrive as a delta on the event channel, which is not ordered
   * with the load request's reply, so the position is restored on every re-render while
   * the load settles rather than once after it.
   */
  let anchor: { key: string; offset: number } | null = null;
  let anchorTimer: ReturnType<typeof setTimeout> | undefined;

  function captureAnchor() {
    const top = el.getBoundingClientRect().top;
    for (const node of el.querySelectorAll<HTMLElement>('[data-anchor]')) {
      const r = node.getBoundingClientRect();
      if (r.bottom > top) {
        anchor = { key: node.dataset.anchor!, offset: r.top - top };
        return;
      }
    }
    anchor = null;
  }

  function restoreAnchor() {
    if (!anchor || !el) return;
    const node = el.querySelector<HTMLElement>(`[data-anchor="${anchor.key}"]`);
    if (!node) return;
    const delta = node.getBoundingClientRect().top - el.getBoundingClientRect().top - anchor.offset;
    if (Math.abs(delta) >= 1) el.scrollTop += delta;
  }

  $effect(() => {
    void rows;
    if (anchor) restoreAnchor();
  });

  async function anchored(change: () => unknown) {
    clearTimeout(anchorTimer);
    captureAnchor();
    await change();
    await tick();
    restoreAnchor();
    // Late deltas re-render (and re-anchor through the effect) shortly after.
    anchorTimer = setTimeout(() => (anchor = null), 1500);
  }

  // Content that grew after layout (rendered maths): stay at the bottom, or on the anchor.
  $effect(() => {
    const node = el;
    const onReflow = () => {
      if (anchor) restoreAnchor();
      else if (atBottom) node.scrollTop = node.scrollHeight;
    };
    // A preview about to open or close: keep the line at the top of the view where it is
    // (unless following the bottom).
    const onAnchor = () => {
      if (atBottom) return;
      clearTimeout(anchorTimer);
      captureAnchor();
      anchorTimer = setTimeout(() => (anchor = null), 1500);
    };
    node.addEventListener(REFLOW, onReflow);
    node.addEventListener(ANCHOR, onAnchor);
    return () => {
      node.removeEventListener(REFLOW, onReflow);
      node.removeEventListener(ANCHOR, onAnchor);
    };
  });

  /** Any user scrolling ends anchoring. */
  function releaseAnchor() {
    anchor = null;
  }

  async function onScroll() {
    const below = el.scrollHeight - el.scrollTop - el.clientHeight;
    atBottom = endId === null && below < 48;
    if (atBottom) newSinceScroll = 0;
    // One expansion at a time: a second scroll event arriving before the first expansion
    // re-anchored would otherwise expand again from the stale position.
    if (expanding) return;
    // Near the newest line drawn, with newer ones not drawn: they are drawn again below, and
    // the oldest above go past [`MAX_ROWS`] (the view staying on the same line).
    if (endId !== null && below < 400) {
      expanding = true;
      try {
        const next = Math.min(lines.length, end + STEP);
        windowSize += next - end;
        endId = next >= lines.length ? null : lines[next - 1].id;
        if (windowSize > MAX_ROWS) {
          await anchored(() => {
            windowSize = MAX_ROWS;
          });
        }
      } finally {
        expanding = false;
      }
      return;
    }
    if (el.scrollTop > 400) return;
    expanding = true;
    try {
      if (start > 0) {
        await anchored(() => {
          windowSize += STEP;
        });
      } else if (buffer.hasMore) {
        loading = true;
        const id = buffer.meta.id;
        const oldest = lines[0]?.id;
        await anchored(async () => {
          await app.loadMore(id);
          // The lines come as an event, which may follow the answer: waited for (a second at
          // most), so that the view stays on its line and no more than MAX_ROWS are drawn.
          for (let waited = 0; waited < 1000 && buffer.meta.id === id && buffer.hasMore && lines[0]?.id === oldest; waited += 20) {
            await new Promise((r) => setTimeout(r, 20));
          }
          windowSize += STEP * 2;
        });
      }
      dropNewest();
    } finally {
      loading = false;
      expanding = false;
    }
  }

  function toBottom() {
    endId = null;
    windowSize = STEP;
    newSinceScroll = 0;
    tick().then(() => el.scrollTo({ top: el.scrollHeight, behavior: 'smooth' }));
  }

  function nickColor(line: LineView): string | null {
    const span = line.prefix.find((s) => line.nick && s.text.includes(line.nick)) ?? line.prefix.find((s) => s.fg);
    return cssColor(span?.fg);
  }

  function avatarStyle(line: LineView): string {
    const c = nickColor(line);
    const base = line.self_msg ? 'var(--accent)' : (c ?? `hsl(${nickHue(line.nick ?? '?')} 60% 55%)`);
    return `background: color-mix(in oklab, ${base} 22%, var(--bg)); color: ${base}`;
  }

  const initial = (nick: string | null) => (nick ?? '?').replace(/^[^\p{L}\p{N}]+/u, '').charAt(0).toUpperCase() || '?';

  function mention(nick: string | null) {
    if (nick) app.insert(nick);
  }

  function nickMenu(e: MouseEvent, l: LineView) {
    if (l.nick) app.openMenu(e, 'Member', app.nickMenuItems(buffer.meta, l.nick, l.tags));
  }

  function lineMenu(e: MouseEvent, l: LineView) {
    app.openMenu(e, 'Message', app.messageMenuItems(buffer.meta, l, window.getSelection()?.toString() ?? ''));
  }
</script>

<div
  class="timeline"
  class:compact
  class:cozy-grid={cozyGrid}
  role="log"
  aria-label="Messages"
  bind:this={el}
  onscroll={onScroll}
  onwheel={releaseAnchor}
  ontouchstart={releaseAnchor}
>
  <div class="spacer"></div>
  {#if !buffer.loaded}
    <div class="history" data-loading>Loading…</div>
  {:else if buffer.hasMore || start > 0}
    <div class="history">{loading ? 'Loading history…' : 'Scroll up for older messages'}</div>
  {:else if lines.length}
    <div class="history start">Beginning of {buffer.meta.label}</div>
  {/if}

  {#each rows as row (row.key)}
    {#if row.kind === 'day'}
      <div class="day"><span>{row.label}</span></div>
    {:else if row.kind === 'note'}
      <div class="note-marker" data-note={row.key}><span>{row.text}</span></div>
    {:else if row.kind === 'unread'}
      <div class="unread-marker"><span>{unreadLabel ? unreadLabel(unreadCount) : 'New'}</span></div>
    {:else if row.kind === 'events'}
      <div class="events" data-anchor={row.key}>
        <button class="events-toggle" onclick={() => (expanded[row.key] = !expanded[row.key])}>
          <span class="time">{formatTime(row.lines[0].date, h24)}</span>
          <span class="marker">⇄</span>
          <span class="summary">{eventSummary(row.lines)} <span class="more">{expanded[row.key] ? 'hide' : 'show'}</span></span>
        </button>
        {#if expanded[row.key]}
          {#each row.lines as l (l.id)}
            <div class="row system" class:filtered={!l.displayed}>
              <span class="time">{formatTime(l.date, h24)}</span>
              <span class="prefix"><Spans spans={l.prefix} /></span>
              <span class="message"><Spans spans={l.message} context={ctx} /></span>
            </div>
          {/each}
        {/if}
      </div>
    {:else}
      {@const l = row.line}
      {@const msg = isMessage(l)}
      {@const action = l.tags.includes('irc_action')}
      {#if compact}
        <div class="row c" class:filtered={!l.displayed} class:hl={l.highlight} class:self={l.self_msg} class:act={action} data-anchor={row.key} data-line-id={l.id} class:reveal={revealed === l.id} oncontextmenu={(e) => lineMenu(e, l)} role="article">
          <span class="time">{formatTime(l.date, h24)}</span>
          {#if l.nick === null}
            <!-- No one to mention (a join, a server's notice): not a control. -->
            <span class="prefix"><Spans spans={l.prefix} /></span>
          {:else}
            <button class="prefix" onclick={() => mention(l.nick)} oncontextmenu={(e) => nickMenu(e, l)} title={l.nick}><Spans spans={l.prefix} /></button>
          {/if}
          <span class="message"><Spans spans={l.message} context={ctx} /><Embeds line={l} meta={buffer.meta} /></span>
        </div>
      {:else if msg && !action}
        <div class="row msg" class:filtered={!l.displayed} class:continued={row.continued} class:hl={l.highlight} data-anchor={row.key} data-line-id={l.id} class:reveal={revealed === l.id} oncontextmenu={(e) => lineMenu(e, l)} role="article">
          {#if row.continued}
            <span class="gutter-time">{formatTime(l.date, h24)}</span>
          {:else}
            <button class="avatar" style={avatarStyle(l)} onclick={() => mention(l.nick)} oncontextmenu={(e) => nickMenu(e, l)}>{initial(l.nick)}</button>
          {/if}
          <div class="body">
            {#if !row.continued}
              <div class="head">
                <button class="nick" style={nickColor(l) ? `color:${nickColor(l)}` : ''} onclick={() => mention(l.nick)} oncontextmenu={(e) => nickMenu(e, l)}>
                  {l.nick}
                </button>
                <span class="time">{formatTime(l.date, h24)}</span>
              </div>
            {/if}
            <div class="message"><Spans spans={l.message} context={ctx} /></div>
            <Embeds line={l} meta={buffer.meta} />
          </div>
        </div>
      {:else if action}
        <div class="row action" class:filtered={!l.displayed} class:hl={l.highlight} data-anchor={row.key} data-line-id={l.id} class:reveal={revealed === l.id} oncontextmenu={(e) => lineMenu(e, l)} role="article">
          <span class="gutter-time">{formatTime(l.date, h24)}</span>
          <div class="message">
            <span class="star">∗</span>
            <button class="nick" style={nickColor(l) ? `color:${nickColor(l)}` : ''} onclick={() => mention(l.nick)} oncontextmenu={(e) => nickMenu(e, l)}>{l.nick}</button>
            <Spans spans={dropPrefix(l.message, `${l.nick ?? ''} `)} context={ctx} />
            <Embeds line={l} meta={buffer.meta} />
          </div>
        </div>
      {:else}
        <div class="row system" class:filtered={!l.displayed} class:hl={l.highlight} data-anchor={row.key} data-line-id={l.id} class:reveal={revealed === l.id} oncontextmenu={(e) => lineMenu(e, l)} role="article">
          <span class="time">{formatTime(l.date, h24)}</span>
          {#if plain(l.prefix).trim()}<span class="prefix"><Spans spans={l.prefix} /></span>{/if}
          <span class="message"><Spans spans={l.message} context={ctx} /></span>
        </div>
      {/if}
    {/if}
  {/each}
  <div class="end"></div>
</div>

{#if revealNote}<div class="reveal-note" role="status" data-reveal-note>{revealNote}</div>{/if}
{#if !atBottom}
  <button class="jump-latest" onclick={toBottom}>
    <Icon name="arrowDown" size={15} />
    {newSinceScroll ? `${newSinceScroll} new` : 'Latest'}
  </button>
{/if}

<style>
  /* Hidden by a WeeChat filter, shown because "Hide lines filtered by WeeChat" is off. */
  .row.filtered {
    opacity: 0.45;
  }
  .timeline {
    position: relative;
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    overflow-x: hidden;
    display: flex;
    flex-direction: column;
    padding: 0 0 calc(10px * var(--k-messages, 1));
    overflow-anchor: none;
    user-select: text;
  }
  .spacer {
    flex: 1;
  }
  .history {
    text-align: center;
    color: var(--fg-faint);
    font-size: calc(0.82em * var(--f-messages-markers, 1));
    padding: calc(18px * var(--k-messages-markers, 1)) 0 calc(8px * var(--k-messages-markers, 1));
  }
  .history.start {
    padding-top: calc(28px * var(--k-messages-markers, 1));
  }
  .day {
    position: sticky;
    top: calc(6px * var(--k-messages-markers, 1));
    z-index: 2;
    display: flex;
    justify-content: center;
    margin: calc(14px * var(--k-messages-markers, 1)) 0 calc(6px * var(--k-messages-markers, 1));
    pointer-events: none;
  }
  .day span {
    font-size: 0.74em;
    font-weight: 700;
    letter-spacing: 0.04em;
    color: var(--fg-muted);
    background: var(--bg-elev-2);
    border: 1px solid var(--border);
    padding: calc(3px * var(--k-messages-markers, 1)) calc(10px * var(--k-messages-markers, 1));
    border-radius: calc(999px * var(--k-messages-markers, 1));
    box-shadow: 0 2px 8px rgba(0, 0, 0, 0.08);
  }
  .note-marker {
    display: flex;
    align-items: center;
    gap: calc(8px * var(--k-messages-markers, 1));
    margin: calc(8px * var(--k-messages-markers, 1)) calc(16px * var(--k-messages-markers, 1));
    color: var(--fg-muted);
    font-size: calc(0.72em * var(--f-messages-markers, 1));
    font-weight: 700;
  }
  .note-marker::before,
  .note-marker::after {
    content: '';
    flex: 1;
    height: 1px;
    background: var(--border);
  }
  .unread-marker {
    display: flex;
    align-items: center;
    gap: calc(8px * var(--k-messages-markers, 1));
    margin: calc(8px * var(--k-messages-markers, 1)) calc(16px * var(--k-messages-markers, 1));
    color: var(--danger);
    font-size: calc(0.72em * var(--f-messages-markers, 1));
    font-weight: 800;
    text-transform: uppercase;
    letter-spacing: 0.08em;
  }
  .unread-marker::before,
  .unread-marker::after {
    content: '';
    flex: 1;
    height: 1px;
    background: color-mix(in oklab, var(--danger) 60%, transparent);
  }
  .unread-marker::before {
    flex: 0 0 0;
  }
  .unread-marker span {
    order: 2;
  }

  .row {
    position: relative;
    padding: 1px calc(18px * var(--k-messages, 1)) 1px calc(16px * var(--k-messages, 1));
    line-height: 1.5;
    word-wrap: break-word;
    overflow-wrap: anywhere;
  }
  .row:hover {
    background: color-mix(in oklab, var(--bg-hover) 55%, transparent);
  }
  .row.hl {
    background: var(--highlight-bg);
    box-shadow: inset 3px 0 0 var(--highlight-bar);
  }
  /* A line brought into view from the Mentions view or a search. */
  .row.reveal {
    animation: reveal 2s var(--ease);
  }
  @keyframes reveal {
    from,
    40% {
      background: var(--accent-soft);
      box-shadow: inset 3px 0 0 var(--accent);
    }
  }
  .reveal-note {
    position: absolute;
    left: 50%;
    bottom: calc(86px * var(--k-messages, 1));
    transform: translateX(-50%);
    padding: 6px 12px;
    border-radius: 8px;
    background: var(--bg-elev);
    border: 1px solid var(--border);
    box-shadow: var(--shadow);
    color: var(--fg-muted);
    font-size: 0.88em;
    z-index: 3;
  }
  .time {
    color: var(--fg-faint);
    font-size: calc(0.78em * var(--f-messages-time, 1));
    font-variant-numeric: tabular-nums;
    white-space: nowrap;
  }
  .message {
    white-space: pre-wrap;
    min-width: 0;
  }
  .nick {
    font-weight: 650;
    color: var(--r-chat_nick);
  }
  .nick:hover {
    text-decoration: underline;
  }

  /* Cozy messages */
  .row.msg {
    display: grid;
    grid-template-columns: calc(44px * var(--k-messages, 1)) 1fr;
    padding-top: calc(8px * var(--k-messages, 1));
  }
  .row.msg.continued {
    padding-top: 1px;
  }
  .avatar {
    width: calc(34px * var(--k-messages-nick, 1));
    height: calc(34px * var(--k-messages-nick, 1));
    border-radius: calc(11px * var(--k-messages-nick, 1));
    display: grid;
    place-items: center;
    font-weight: 750;
    font-size: calc(0.95em * var(--f-messages-nick, 1));
    margin-top: calc(2px * var(--k-messages-nick, 1));
  }
  .head {
    display: flex;
    align-items: baseline;
    gap: calc(8px * var(--k-messages, 1));
  }
  .gutter-time {
    font-size: calc(0.7em * var(--f-messages-time, 1));
    color: var(--fg-faint);
    opacity: 0;
    padding-top: 0.35em;
    font-variant-numeric: tabular-nums;
  }
  .row:hover .gutter-time {
    opacity: 1;
  }
  .row.action {
    display: grid;
    grid-template-columns: calc(44px * var(--k-messages, 1)) 1fr;
    font-style: italic;
    color: var(--fg-muted);
  }
  .star {
    color: var(--fg-faint);
    margin-right: calc(4px * var(--k-messages-text, 1));
  }

  /* System lines and events */
  .row.system {
    display: grid;
    grid-template-columns: calc(44px * var(--k-messages, 1)) auto 1fr;
    gap: 0 calc(8px * var(--k-messages, 1));
    color: var(--fg-muted);
    font-size: 0.92em;
  }
  .row.system .time {
    padding-top: 0.15em;
  }
  .prefix {
    white-space: nowrap;
    text-align: left;
    align-self: start;
  }
  .events-toggle {
    display: grid;
    grid-template-columns: calc(44px * var(--k-messages-events, 1)) 1fr;
    gap: 0;
    align-items: baseline;
    width: 100%;
    padding: calc(2px * var(--k-messages-events, 1)) calc(16px * var(--k-messages-events, 1));
    text-align: left;
    color: var(--fg-faint);
    font-size: calc(0.86em * var(--f-messages-events, 1));
  }
  .events-toggle:hover {
    background: color-mix(in oklab, var(--bg-hover) 55%, transparent);
    color: var(--fg-muted);
  }
  .events-toggle .marker {
    display: none;
  }
  .events-toggle .more {
    color: var(--accent);
    font-size: 0.9em;
    margin-left: calc(6px * var(--k-messages-events, 1));
    opacity: 0;
    transition: opacity 120ms;
  }
  .events-toggle:hover .more,
  .events-toggle:focus-visible .more {
    opacity: 1;
  }

  /* Compact (classic IRC) layout: time, nick and message. A theme sizes the columns with
     --irc-time-track, --irc-nick-min and --irc-nick-max (the nick column's range); the Layout
     settings (app.css, "the IRC grid's Layout settings") replace the tracks with --irc-time-set
     and --irc-nick-set. */
  .row.c,
  .timeline.compact .row.system,
  .timeline.compact .events-toggle {
    --irc-gap: calc(10px * var(--k-messages, 1));
    --irc-time: var(--irc-time-set, var(--irc-time-track, calc(50px * var(--k-messages-time, 1))));
    --irc-nick: var(--irc-nick-set, var(--nick-col-track, minmax(var(--irc-nick-min, calc(60px * var(--k-messages-nick, 1))), var(--irc-nick-max, calc(140px * var(--k-messages-nick, 1))))));
  }
  .row.c {
    display: grid;
    grid-template-columns: var(--irc-time) var(--irc-nick) 1fr;
    gap: 0 var(--irc-gap);
    padding-top: 0;
    padding-bottom: 0;
  }
  .row.c .time {
    padding-top: 0.2em;
  }
  .row.c .prefix {
    align-self: stretch;
    display: flex;
    justify-content: flex-end;
    align-items: flex-start;
    text-align: right;
    overflow: hidden;
    text-overflow: ellipsis;
    border-right: 1px solid var(--border);
    padding-right: calc(10px * var(--k-messages-nick, 1));
    font-weight: 600;
  }
  .timeline.compact .row.system {
    grid-template-columns: var(--irc-time) var(--irc-nick) 1fr;
    gap: 0 var(--irc-gap);
    font-size: 1em;
  }
  .timeline.compact .row.system .prefix {
    text-align: right;
    border-right: 1px solid var(--border);
    padding-right: calc(10px * var(--k-messages-nick, 1));
  }
  .timeline.compact .events-toggle {
    --irc-gap: calc(10px * var(--k-messages-events, 1));
    grid-template-columns: var(--irc-time) var(--irc-nick) 1fr;
    gap: 0 var(--irc-gap);
    font-size: calc(1em * var(--f-messages-events, 1));
  }
  .timeline.compact .events-toggle .marker {
    display: block;
    text-align: right;
    border-right: 1px solid var(--border);
    padding-right: calc(10px * var(--k-messages-events, 1));
  }

  .jump-latest {
    position: absolute;
    right: calc(22px * var(--k-messages, 1));
    bottom: calc(86px * var(--k-messages, 1));
    display: inline-flex;
    align-items: center;
    gap: calc(6px * var(--k-messages, 1));
    height: calc(32px * var(--k-messages, 1));
    padding: 0 calc(12px * var(--k-messages, 1));
    border-radius: calc(999px * var(--k-messages, 1));
    background: var(--accent);
    color: var(--accent-fg);
    font-size: 0.85em;
    font-weight: 650;
    box-shadow: var(--shadow);
    z-index: 5;
    animation: pop 140ms var(--ease);
  }
  .end {
    height: calc(2px * var(--k-messages, 1));
  }
</style>
