// Formatting and grouping helpers (pure; unit-tested).

import type { Away, BufferMeta, Completion, IrcLink, LineView, Mention, NickGroupView, Nicklist, NickView, Span } from './types';
import { platformText } from './platform';

export const plain = (spans: Span[]): string => spans.map((s) => s.text).join('');

/** The time formats, 24-hour and 12-hour: made once (a format is slow to make, quick to use). */
const TIME_FORMATS = new Map<boolean, Intl.DateTimeFormat>();

export function formatTime(ms: number, h24 = true): string {
  let f = TIME_FORMATS.get(h24);
  if (!f) TIME_FORMATS.set(h24, (f = new Intl.DateTimeFormat(undefined, { hour: '2-digit', minute: '2-digit', hour12: !h24 })));
  return f.format(ms);
}

/** Text as UTF-8 (its size in bytes). */
export const UTF8 = new TextEncoder();

/** A map that keeps its `max` latest entries (by when each was last set). */
export class RecentMap<K, V> extends Map<K, V> {
  constructor(private readonly max: number) {
    super();
  }

  override set(key: K, value: V): this {
    this.delete(key);
    super.set(key, value);
    if (this.size > this.max) this.delete(this.keys().next().value as K);
    return this;
  }
}

/** The local midnight starting a line's day, per line: rows are built again at every change. */
const DAY_STARTS = new WeakMap<LineView, number>();

function dayStartOf(line: LineView): number {
  let start = DAY_STARTS.get(line);
  if (start === undefined) {
    start = line.date > 0 ? new Date(line.date).setHours(0, 0, 0, 0) : -Infinity;
    DAY_STARTS.set(line, start);
  }
  return start;
}

/**
 * Messages in the hour before `now`: lines with a nick that are not join/part/quit events
 * (own lines and actions count). `more`: older lines exist that are not loaded, and even the
 * oldest loaded line is inside the hour, so the true count may be higher.
 */
export function pace(lines: LineView[], now: number, hasMore: boolean): { count: number; more: boolean } {
  const since = now - 3600_000;
  let count = 0;
  let i = lines.length - 1;
  for (; i >= 0; i--) {
    const l = lines[i];
    if (l.date < since) break;
    if (!l.event && l.nick) count++;
  }
  return { count, more: hasMore && i < 0 && lines.length > 0 };
}

export function dayKey(ms: number): string {
  const d = new Date(ms);
  return `${d.getFullYear()}-${d.getMonth()}-${d.getDate()}`;
}

export function dayLabel(ms: number, now = Date.now()): string {
  if (dayKey(ms) === dayKey(now)) return 'Today';
  // The calendar day before (a day is not always 24 hours: daylight saving time).
  const today = new Date(now);
  if (dayKey(ms) === dayKey(new Date(today.getFullYear(), today.getMonth(), today.getDate() - 1).getTime())) return 'Yesterday';
  const d = new Date(ms);
  const sameYear = d.getFullYear() === new Date(now).getFullYear();
  return d.toLocaleDateString(undefined, {
    weekday: 'long',
    month: 'long',
    day: 'numeric',
    ...(sameYear ? {} : { year: 'numeric' }),
  });
}

const GROUP_NAMES: Record<string, string> = {
  q: 'Owners',
  a: 'Admins',
  o: 'Operators',
  h: 'Half-operators',
  v: 'Voiced',
  '...': 'Members',
  '': 'Members',
};

export const groupTitle = (g: NickGroupView | undefined): string => (g ? GROUP_NAMES[g.name] ?? g.name : 'Members');

/** Nicklist sections in WeeChat order, nicks sorted alphabetically. */
export function nickSections(
  groups: NickGroupView[],
  nicks: NickView[],
  caseSensitive = false,
): { group: NickGroupView | undefined; title: string; nicks: NickView[] }[] {
  const byGroup = new Map<number, NickView[]>();
  for (const n of nicks) {
    if (!n.visible) continue;
    const list = byGroup.get(n.group_id) ?? [];
    list.push(n);
    byGroup.set(n.group_id, list);
  }
  const cmp = (a: NickView, b: NickView) =>
    caseSensitive ? a.name.localeCompare(b.name) : a.name.toLowerCase().localeCompare(b.name.toLowerCase());
  const known = new Set(groups.map((g) => g.id));
  const sorted = [...groups].sort((a, b) => a.sort_key.localeCompare(b.sort_key));
  const sections: { group: NickGroupView | undefined; title: string; nicks: NickView[] }[] = [];
  // Nicks directly in the (unlisted) root group come first, as in WeeChat.
  const root = [...byGroup].filter(([id]) => !known.has(id)).flatMap(([, list]) => list);
  if (root.length) sections.push({ group: undefined, title: 'Members', nicks: root.sort(cmp) });
  for (const g of sorted) {
    const list = byGroup.get(g.id);
    if (list?.length) sections.push({ group: g, title: groupTitle(g), nicks: list.sort(cmp) });
  }
  return sections;
}

export interface SidebarItem {
  meta: BufferMeta;
  pinned: boolean;
  /** Secondary text (the server) where the label alone would be ambiguous. */
  detail: string | null;
}

export interface SidebarGroup {
  key: string;
  title: string;
  /** The server buffer heading the group, if any. */
  header: BufferMeta | null;
  items: SidebarItem[];
}

type Counts = readonly [number, number, number, number];

export interface SidebarOpts {
  /** Only buffers with unread messages, plus the current and pinned ones. */
  unreadOnly?: boolean;
  /** Low-level activity (joins, parts) counts as unread. */
  includeLow?: boolean;
  /** Full names of buffers pinned in Blether. */
  pins?: ReadonlySet<string>;
  /** A buffer with WeeChat's `pinned` local variable set to "true" counts as pinned. */
  respectWeechatPinned?: boolean;
  /** Pinned buffers form their own group at the top. */
  pinnedSection?: boolean;
  /** Group by IRC server (default); otherwise one flat list in WeeChat order. */
  groupByServer?: boolean;
  /** Fuzzy filter on label and full name. */
  filter?: string;
  /** Buffers hidden in WeeChat get a "Hidden" group at the bottom. */
  includeHidden?: boolean;
  /** Buffers listed in the Highlights section (`highlightGroup`), left out here. */
  lifted?: ReadonlySet<number>;
  current?: number | null;
  counts?: (id: number) => Counts | undefined;
}

export const isWeechatPinned = (m: BufferMeta): boolean => m.local_variables?.pinned === 'true';

export function isPinned(m: BufferMeta, opts: Pick<SidebarOpts, 'pins' | 'respectWeechatPinned'>): boolean {
  return !!opts.pins?.has(m.name) || ((opts.respectWeechatPinned ?? true) && isWeechatPinned(m));
}

/** Best fuzzy score of `filter` against a buffer's label and full name (-1: no match). */
export const bufferScore = (filter: string, m: BufferMeta): number => Math.max(fuzzyScore(filter, m.label), fuzzyScore(filter, m.name));

/**
 * The sidebar's sections. Buffers keep WeeChat order (so merged buffers stay together);
 * IRC buffers are grouped under their server and the rest under "WeeChat", unless
 * `groupByServer` is off. Buffers hidden in WeeChat appear only with `includeHidden`, in a
 * group of their own at the bottom.
 */
export function sidebarGroups(metas: BufferMeta[], opts: SidebarOpts = {}): SidebarGroup[] {
  const filter = opts.filter?.trim() ?? '';
  const pinnedSection = opts.pinnedSection ?? true;
  const pinned = (m: BufferMeta) => isPinned(m, opts);
  const unread = (m: BufferMeta) => {
    const c = opts.counts?.(m.id);
    return !!c && (c[1] + c[2] + c[3] > 0 || (!!opts.includeLow && c[0] > 0));
  };
  const keep = (m: BufferMeta) =>
    (!opts.unreadOnly || unread(m) || m.id === opts.current || pinned(m)) && (!filter || bufferScore(filter, m) >= 0);

  const visible = metas.filter((m) => !m.hidden && !opts.lifted?.has(m.id));
  const groups: SidebarGroup[] = [];
  const pinGroup: SidebarGroup = { key: 'pinned', title: 'Pinned', header: null, items: [] };
  const item = (m: BufferMeta): SidebarItem => ({ meta: m, pinned: pinned(m), detail: null });

  if (opts.groupByServer ?? true) {
    const index = new Map<string, SidebarGroup>();
    for (const m of visible) {
      const key = m.plugin === 'irc' && m.server ? `irc:${m.server}` : 'weechat';
      let g = index.get(key);
      if (!g) {
        g = { key, title: key === 'weechat' ? 'WeeChat' : m.server!, header: null, items: [] };
        index.set(key, g);
        groups.push(g);
      }
      const isHeader = m.plugin === 'irc' && m.kind === 'server';
      if (isHeader) g.header = m;
      if (!keep(m)) continue;
      if (pinnedSection && pinned(m)) pinGroup.items.push(item(m));
      else if (!isHeader) g.items.push(item(m));
    }
    // A group shows while it has items, or its server buffer itself passes the filters.
    const shown = groups.filter((g) => g.items.length || (g.header && keep(g.header) && !(pinnedSection && pinned(g.header))));
    groups.length = 0;
    groups.push(...shown);
  } else {
    const all: SidebarGroup = { key: 'all', title: '', header: null, items: [] };
    for (const m of visible) {
      if (!keep(m)) continue;
      (pinnedSection && pinned(m) ? pinGroup : all).items.push(item(m));
    }
    if (all.items.length) groups.push(all);
  }
  if (pinGroup.items.length) groups.unshift(pinGroup);
  if (opts.includeHidden) {
    const hidden = metas.filter((m) => m.hidden && (!filter || bufferScore(filter, m) >= 0));
    if (hidden.length) groups.push({ key: 'hidden', title: 'Hidden', header: null, items: hidden.map(item) });
  }

  // Name the server where two items of a mixed list would otherwise look the same.
  for (const g of groups) {
    const seen = new Map<string, number>();
    for (const it of g.items) seen.set(shortLabel(it.meta).toLowerCase(), (seen.get(shortLabel(it.meta).toLowerCase()) ?? 0) + 1);
    for (const it of g.items) {
      if ((seen.get(shortLabel(it.meta).toLowerCase()) ?? 0) > 1) it.detail = it.meta.server ?? it.meta.plugin;
    }
  }
  return groups;
}

/** Unread activity that notifies: a private message or a highlight. */
export const notifies = (c: Counts | undefined): boolean => !!c && c[2] + c[3] > 0;

/**
 * The buffers held in the Highlights section while shown: one that comes into a pane while it
 * notifies stays held until it leaves every pane. One already shown when activity arrives is not
 * held, so it does not move while being read.
 */
export function nextHeld(
  held: ReadonlySet<number>,
  shownBefore: ReadonlySet<number>,
  shownNow: readonly number[],
  counts: (id: number) => Counts | undefined,
): Set<number> {
  return new Set(shownNow.filter((id) => held.has(id) || (!shownBefore.has(id) && notifies(counts(id)))));
}

export interface HighlightOpts {
  counts: (id: number) => Counts | undefined;
  /** Buffers shown in a pane. */
  shown: ReadonlySet<number>;
  /** Shown buffers kept in the section (`nextHeld`). */
  held: ReadonlySet<number>;
  filter?: string;
  /** Pinned buffers keep their pin mark here. */
  pinned?: (m: BufferMeta) => boolean;
}

/**
 * The Highlights section, under Mentions: buffers with a private message or a highlight, in
 * WeeChat order. A shown buffer stays only while held. Hidden buffers and IRC server buffers
 * (which head their group) are never lifted. Each item names its server, being out of its group.
 */
export function highlightGroup(metas: BufferMeta[], opts: HighlightOpts): SidebarGroup | null {
  const filter = opts.filter?.trim() ?? '';
  const items = metas
    .filter(
      (m) =>
        !m.hidden &&
        !(m.plugin === 'irc' && m.kind === 'server') &&
        (opts.shown.has(m.id) ? opts.held.has(m.id) : notifies(opts.counts(m.id))) &&
        (!filter || bufferScore(filter, m) >= 0),
    )
    .map((m): SidebarItem => ({ meta: m, pinned: !!opts.pinned?.(m), detail: m.server ?? null }));
  return items.length ? { key: 'highlights', title: 'Highlights', header: null, items } : null;
}

/** The best match for the sidebar filter, for Enter in the filter field. */
export function topMatch(groups: SidebarGroup[], filter: string): BufferMeta | null {
  const f = filter.trim();
  if (!f) return null;
  let best: { m: BufferMeta; score: number } | null = null;
  for (const g of groups) {
    for (const m of [...(g.header ? [g.header] : []), ...g.items.map((i) => i.meta)]) {
      const score = bufferScore(f, m);
      if (score >= 0 && (!best || score > best.score)) best = { m, score };
    }
  }
  return best?.m ?? null;
}

export type Row =
  | { kind: 'day'; key: string; label: string }
  | { kind: 'unread'; key: string }
  /** A divider with a text: the lines from the local history end, the gap while away began (G19). */
  | { kind: 'note'; key: string; text: string }
  | { kind: 'line'; key: string; line: LineView; continued: boolean }
  | { kind: 'events'; key: string; lines: LineView[] };

export const isMessage = (l: LineView): boolean =>
  !!l.nick && !l.event && (l.tags.includes('irc_privmsg') || l.tags.includes('irc_action') || !l.tags.some((t) => t.startsWith('irc_')));

/** Lines from the local history put before WeeChat's get ids of their own, below -1 (G19). */
export const fromHistory = (l: LineView): boolean => l.id < -1;

/**
 * Turn lines into display rows: day separators, the unread marker, grouping of
 * consecutive messages by the same nick (within 5 minutes), and runs of join/part/quit
 * lines collapsed into one row. With the local history (G19): a note where its lines end
 * and WeeChat's begin, and one where the lines from while Blether was away begin. Lines
 * WeeChat's filters hide are left out, unless `showFiltered`.
 */
export function buildRows(
  lines: LineView[],
  opts: { readMarker: number | null; showEvents: boolean; now?: number; away?: Away | null; showFiltered?: boolean },
): Row[] {
  const rows: Row[] = [];
  // Every row gets its own key: a repeated one stops Svelte's keyed {#each}, and the page is
  // no longer updated at all. Repeats (the history note, when lines from this computer and
  // WeeChat's alternate) get a suffix; the first keeps its key.
  const used = new Map<string, number>();
  const push = (row: Row) => {
    const n = used.get(row.key) ?? 0;
    used.set(row.key, n + 1);
    rows.push(n ? { ...row, key: `${row.key}~${n}` } : row);
  };
  let stored = false;
  let awayPlaced = !opts.away;
  // The start of the day of the last separator: a day starts only with a later one, so lines
  // without a date (0, as in a free buffer such as core.secured_data) or back in time start none.
  let lastDayStart = -Infinity;
  let prev: LineView | null = null;
  let markerPlaced = false;
  let pendingEvents: LineView[] = [];
  const flushEvents = () => {
    if (!pendingEvents.length) return;
    if (pendingEvents.length === 1) {
      push({ kind: 'line', key: `l${pendingEvents[0].id}`, line: pendingEvents[0], continued: false });
    } else {
      push({ kind: 'events', key: `e${pendingEvents[0].id}`, lines: pendingEvents });
    }
    pendingEvents = [];
  };
  for (const line of lines) {
    if (!line.displayed && !opts.showFiltered) continue;
    if (fromHistory(line)) stored = true;
    else if (stored) {
      flushEvents();
      push({ kind: 'note', key: 'stored', text: platformText('The messages above come from this computer') });
      stored = false;
      prev = null;
    }
    if (!awayPlaced && opts.away && line.date > opts.away.after) {
      flushEvents();
      const text = opts.away.complete
        ? 'While you were away'
        : 'While you were away · earlier messages are no longer in WeeChat';
      push({ kind: 'note', key: 'away', text });
      awayPlaced = true;
      prev = null;
    }
    const dayStart = dayStartOf(line);
    if (dayStart > lastDayStart) {
      flushEvents();
      push({ kind: 'day', key: `d${dayKey(line.date)}`, label: dayLabel(line.date, opts.now) });
      lastDayStart = dayStart;
      prev = null;
    }
    if (!markerPlaced && opts.readMarker !== null && opts.readMarker >= 0 && line.id > opts.readMarker && !line.self_msg) {
      flushEvents();
      push({ kind: 'unread', key: 'unread' });
      markerPlaced = true;
      prev = null;
    }
    if (line.event) {
      if (opts.showEvents) pendingEvents.push(line);
      continue;
    }
    flushEvents();
    const continued =
      !!prev &&
      isMessage(line) &&
      isMessage(prev) &&
      prev.nick === line.nick &&
      !line.tags.includes('irc_action') &&
      line.date - prev.date < 5 * 60_000;
    push({ kind: 'line', key: `l${line.id}`, line, continued });
    prev = line;
  }
  flushEvents();
  return rows;
}

/** Options of [`buildRows`]. */
export type RowOptions = Parameters<typeof buildRows>[1];

/** Whether two rows under the same key show the same thing (lines compared by identity). */
function sameRow(a: Row, b: Row): boolean {
  switch (b.kind) {
    case 'line':
      return a.kind === 'line' && a.line === b.line && a.continued === b.continued;
    case 'events':
      return a.kind === 'events' && a.lines.length === b.lines.length && a.lines.every((l, i) => l === b.lines[i]);
    case 'day':
      return a.kind === 'day' && a.label === b.label;
    case 'note':
      return a.kind === 'note' && a.text === b.text;
    case 'unread':
      return a.kind === 'unread';
  }
}

/**
 * [`buildRows`] for one timeline, returning the row objects of the previous call where they
 * show the same thing: a keyed `{#each}` then leaves those rows alone, so a new line costs
 * one row whatever the size of the window. Starts again for another buffer or other options.
 */
export class RowCache {
  private byKey = new Map<string, Row>();
  private buffer: number | null = null;
  private opts = '';

  rows(bufferId: number, lines: LineView[], opts: RowOptions): Row[] {
    const optsKey = JSON.stringify([opts.readMarker, opts.showEvents, opts.showFiltered ?? false, opts.away ?? null, opts.now ?? null]);
    if (bufferId !== this.buffer || optsKey !== this.opts) {
      this.byKey.clear();
      this.buffer = bufferId;
      this.opts = optsKey;
    }
    const next = new Map<string, Row>();
    const rows = buildRows(lines, opts).map((r) => {
      const old = this.byKey.get(r.key);
      const row = old && sameRow(old, r) ? old : r;
      next.set(r.key, row);
      return row;
    });
    this.byKey = next;
    return rows;
  }
}

/** "3 joined · 1 left · bob is now bobby" style summary of collapsed events. */
export function eventSummary(lines: LineView[]): string {
  const count = (pred: (l: LineView) => boolean) => lines.filter(pred).length;
  const joined = count((l) => l.tags.includes('irc_join'));
  const left = count((l) => l.tags.includes('irc_part') || l.tags.includes('irc_quit'));
  const renamed = count((l) => l.tags.includes('irc_nick'));
  const other = lines.length - joined - left - renamed;
  const parts: string[] = [];
  if (joined) parts.push(`${joined} joined`);
  if (left) parts.push(`${left} left`);
  if (renamed) parts.push(`${renamed} renamed`);
  if (other) parts.push(`${other} other`);
  return parts.join(' · ');
}

/** Count code points (WeeChat positions are in characters, JS strings in UTF-16 units). */
export const cpLen = (s: string): number => Array.from(s).length;

/** Index in UTF-16 units of the `cp`-th code point. */
export function cpToIndex(s: string, cp: number): number {
  let i = 0;
  let n = 0;
  for (const ch of s) {
    if (n === cp) return i;
    i += ch.length;
    n++;
  }
  return s.length;
}

/** Apply a completion candidate. Returns the new text and cursor (UTF-16 index). */
export function applyCompletion(text: string, cursor: number, c: Completion, word: string): { text: string; cursor: number } {
  const start = cpToIndex(text, c.position_replace);
  const insert = word + (c.add_space ? ' ' : '');
  const next = text.slice(0, start) + insert + text.slice(cursor);
  return { text: next, cursor: start + insert.length };
}

/** Simple fuzzy score: substring beats subsequence; -1 if no match. */
export function fuzzyScore(query: string, target: string): number {
  const q = query.toLowerCase();
  const t = target.toLowerCase();
  if (!q) return 0;
  const idx = t.indexOf(q);
  if (idx >= 0) return 1000 - idx * 10 - (t.length - q.length);
  let ti = 0;
  let score = 0;
  for (const ch of q) {
    const found = t.indexOf(ch, ti);
    if (found < 0) return -1;
    score += found === ti ? 5 : 1;
    ti = found + 1;
  }
  return score;
}

export function bufferIcon(m: BufferMeta): string {
  if (m.kind === 'channel') return '#';
  if (m.kind === 'private') return '@';
  if (m.kind === 'server') return '⌁';
  return '•';
}

/** Name shown for a channel without its prefix char doubled (e.g. "#rust" → "rust"). */
/** A one-character mark for a buffer's kind (Cyber theme): # channel, @ private, ≡ server, ◆ other. */
export function kindGlyph(kind: string): string {
  return kind === 'channel' ? '#' : kind === 'private' ? '@' : kind === 'server' ? '≡' : '◆';
}

export function shortLabel(m: BufferMeta): string {
  if (m.kind === 'channel' && /^[#&+!]/.test(m.label)) return m.label.slice(1);
  return m.label;
}

/** Format a hex SHA-256 fingerprint as AA:BB:… groups. */
export const formatFingerprint = (fp: string): string => (fp.toUpperCase().match(/.{2}/g) ?? []).join(':');

/** Remove `prefix` from the start of the spans' text, if present (e.g. the nick in actions). */
export function dropPrefix(spans: Span[], prefix: string): Span[] {
  if (!prefix || !plain(spans).startsWith(prefix)) return spans;
  let left = prefix.length;
  const out: Span[] = [];
  for (const s of spans) {
    if (left >= s.text.length) {
      left -= s.text.length;
      continue;
    }
    out.push(left > 0 ? { ...s, text: s.text.slice(left) } : s);
    left = 0;
  }
  return out;
}

// ---- text extras: colour swatches, maths, channel links ----

/** Bubbling DOM event fired by content that changes its size after being laid out (maths). */
export const REFLOW = 'blether-reflow';
/** Bubbling DOM event fired just before content changes its size (a preview opens or
 * closes), so the timeline can keep the reading position. */
export const ANCHOR = 'blether-anchor';

/** A piece of text; `colour` is set when the piece is a CSS colour value (gets a swatch). */
export interface TextPiece {
  text: string;
  colour: string | null;
}

// `#rrggbb` / `#rrggbbaa` (not 3-digit `#abc`: too often a channel), rgb[a]() and hsl[a]()
// with plain numeric arguments only, so the match is safe to use as a CSS value.
const NUM = String.raw`[+-]?(?:\d+\.?\d*|\.\d+)(?:%|deg)?`;
const COLOUR = new RegExp(
  String.raw`(?<![\w#&])#(?:[0-9a-f]{8}|[0-9a-f]{6})(?![\w])|(?<![\w-])(?:rgba?|hsla?)\(\s*${NUM}(?:\s*,\s*|\s+)${NUM}(?:\s*,\s*|\s+)${NUM}(?:\s*[,/]\s*${NUM})?\s*\)`,
  'gi',
);

/** Split text at colour values (for swatches). */
export function swatchSegments(text: string): TextPiece[] {
  const out: TextPiece[] = [];
  let last = 0;
  for (const m of text.matchAll(COLOUR)) {
    if (m.index > last) out.push({ text: text.slice(last, m.index), colour: null });
    out.push({ text: m[0], colour: m[0] });
    last = m.index + m[0].length;
  }
  if (last < text.length || !out.length) out.push({ text: text.slice(last), colour: null });
  return out;
}

export type MathSegment = { kind: 'spans'; spans: Span[] } | { kind: 'math'; tex: string; display: boolean };

const MATH = /\$\$([\s\S]+?)\$\$|\\\(([\s\S]+?)\\\)/g;

/** The part of `spans` in the range [a, b) (UTF-16 indices) of their joined text. */
function sliceSpans(spans: Span[], a: number, b: number): Span[] {
  const out: Span[] = [];
  let pos = 0;
  for (const s of spans) {
    const start = pos;
    const end = pos + s.text.length;
    pos = end;
    const from = Math.max(a, start);
    const to = Math.min(b, end);
    if (from < to) out.push(from === start && to === end ? s : { ...s, text: s.text.slice(from - start, to - start) });
  }
  return out;
}

/**
 * Split spans into text and maths: `$$…$$` (display) and `\(…\)` (inline). Not single `$`
 * (prices). A formula may cross style boundaries; one that touches a link stays text.
 */
export function mathSegments(spans: Span[]): MathSegment[] {
  const full = plain(spans);
  const out: MathSegment[] = [];
  let last = 0;
  for (const m of full.matchAll(MATH)) {
    const tex = (m[1] ?? m[2]).trim();
    const a = m.index;
    const b = a + m[0].length;
    if (!tex || sliceSpans(spans, a, b).some((s) => s.href)) continue;
    if (a > last) out.push({ kind: 'spans', spans: sliceSpans(spans, last, a) });
    out.push({ kind: 'math', tex, display: m[1] !== undefined });
    last = b;
  }
  if (!out.length) return [{ kind: 'spans', spans }];
  if (last < full.length) out.push({ kind: 'spans', spans: sliceSpans(spans, last, full.length) });
  return out;
}

/** The channel a span links to, if channel links are on and the buffer is an IRC one. */
export function linkedChannel(span: Span, ctx: { linkChannels: boolean; plugin: string | null; server: string | null }): string | null {
  return ctx.linkChannels && ctx.plugin === 'irc' && ctx.server && span.channel ? span.channel : null;
}

/**
 * The schemes a link in a message may have, as `SCHEMES` in
 * `crates/weechat-model/src/color.rs` gives them (keep the two in step).
 */
const LINK_SCHEMES = ['https://', 'http://', 'ftp://', 'ircs://', 'irc://', 'gemini://', 'mailto:'] as const;

/** Whether a link may be handed to the system to open: only the schemes `linkify` produces. */
export function isOpenableUrl(href: string): boolean {
  return openableUrl(href) !== null;
}

/**
 * A link as handed to the system to open: its scheme lowercased, as the opener permission's
 * scope (src-tauri/capabilities) matches it; `null` for a scheme `linkify` does not produce.
 */
export function openableUrl(href: string): string | null {
  const lower = href.toLowerCase();
  const scheme = LINK_SCHEMES.find((s) => lower.startsWith(s));
  return scheme ? scheme + href.slice(scheme.length) : null;
}

const KEY_NAMES: Record<string, string> = {
  up: '↑',
  down: '↓',
  left: '←',
  right: '→',
  pgup: 'PgUp',
  pgdn: 'PgDn',
  home: 'Home',
  end: 'End',
  return: 'Enter',
  tab: 'Tab',
  backspace: 'Backspace',
  delete: 'Del',
  insert: 'Ins',
  space: 'Space',
};
const MODIFIERS: [string, string][] = [
  ['ctrl-', 'Ctrl'],
  ['meta-', 'Alt'],
  ['shift-', 'Shift'],
];

/** A WeeChat key name as a label: `meta-+` → `Alt++`, `ctrl-l` → `Ctrl+L`, `down` → `↓`,
 *  `meta-w,meta-up` → `Alt+W Alt+↑`. */
export function keyLabel(key: string): string {
  // A comma separates the keys of a sequence, unless it is the key itself (`meta-,`).
  const chords = key.split(/(?<=[^-]),/).filter(Boolean);
  return chords
    .map((chord) => {
      const mods = new Set<string>();
      let rest = chord;
      for (let found = true; found; ) {
        found = false;
        for (const [prefix, label] of MODIFIERS) {
          if (rest.startsWith(prefix) && rest.length > prefix.length) {
            mods.add(label);
            rest = rest.slice(prefix.length);
            found = true;
          }
        }
      }
      const base = KEY_NAMES[rest] ?? (/^f\d+$/.test(rest) ? rest.toUpperCase() : rest.length === 1 && mods.size ? rest.toUpperCase() : rest);
      return [...MODIFIERS.map(([, l]) => l).filter((l) => mods.has(l)), base].join('+');
    })
    .join(' ');
}

/** `irc://host:port/#a` as shown to the user. */
export const linkLabel = (l: IrcLink) => `${l.tls ? 'ircs' : 'irc'}://${l.host.includes(':') ? `[${l.host}]` : l.host}${l.port ? `:${l.port}` : ''}/${l.channels.join(',')}`;

/** Whether a link's host (and port) is this server's: its buffer title reads
 *  `IRC: host/port (address)` while connected; else the server's name is part of the host. */
export function serverMatches(m: BufferMeta, link: IrcLink): boolean {
  const title = m.title.map((s) => s.text).join('');
  const t = /^IRC:\s*(\S+?)\/(\d+)/.exec(title);
  if (t) return t[1].toLowerCase() === link.host && (!link.port || Number(t[2]) === link.port);
  const name = (m.server ?? '').toLowerCase();
  return !!name && (link.host === name || link.host.split('.').includes(name));
}

/** The number of messages a composer text becomes on a buffer without multiline input:
 *  the same split as `split_input` in src-tauri/src/core.rs (trailing newlines trimmed,
 *  empty lines dropped). */
export function inputLines(text: string): number {
  const t = text.replace(/[\n\r]+$/, '');
  if (!t.includes('\n')) return t ? 1 : 0;
  return t.split('\n').filter((l) => l.replace(/\r$/, '') !== '').length;
}

/** Pasted text above this size is offered as an upload whatever its number of lines. */
export const PASTE_UPLOAD_BYTES = 10 * 1024;

export interface PasteCheck {
  /** Lines of the text, and the messages it becomes (1 on a buffer with multiline input). */
  lines: number;
  messages: number;
  /** Size of the pasted part in UTF-8. */
  bytes: number;
  /** "Upload as a link" is offered (for the pasted part). */
  offerUpload: boolean;
}

/** Whether sending (or pasting) `text` asks first (PasteSheet). `pasted` is the part that was
 *  just pasted (all of `text` when sending). `confirmLines` is `paste_confirm_lines` and
 *  `uploadLines` is `paste_upload_lines` (0 = off for both). */
export function pasteSheet(
  text: string,
  o: { multiline: boolean; confirmLines: number; uploadLines?: number; uploadsOn?: boolean },
  pasted: string = text,
): PasteCheck | null {
  const lines = inputLines(text);
  const messages = o.multiline ? Math.min(lines, 1) : lines;
  const confirm = o.confirmLines > 0 && messages > o.confirmLines;
  const bytes = UTF8.encode(pasted).length;
  const uploadLines = o.uploadLines ?? 0;
  const offerUpload = !!o.uploadsOn && uploadLines > 0 && (inputLines(pasted) > uploadLines || bytes > PASTE_UPLOAD_BYTES);
  return confirm || offerUpload ? { lines, messages, bytes, offerUpload } : null;
}

// ---- the quick switcher as a palette (G13) ----

/** Someone in a loaded nicklist or among the recent speakers, and the buffer to go to. */
export interface Person {
  nick: string;
  /** Their query when one is open, else the buffer of their newest line, else a buffer listing them. */
  target: BufferMeta;
  /** `target` is the query with them. */
  query: boolean;
}

/** People of the loaded buffers (channels and queries), one per nick and server; own nicks left out. */
export function nickIndex(buffers: { meta: BufferMeta; lines: LineView[]; nicklist: Nicklist }[]): Person[] {
  const keyOf = (server: string | null, nick: string) => `${server ?? ''}\u0000${nick.toLowerCase()}`;
  const own = new Set(buffers.filter((b) => b.meta.nick).map((b) => keyOf(b.meta.server, b.meta.nick!)));
  const found = new Map<string, { nick: string; query?: BufferMeta; newest?: { date: number; meta: BufferMeta }; listed?: BufferMeta }>();
  const entry = (m: BufferMeta, nick: string) => {
    const k = keyOf(m.server, nick);
    let e = found.get(k);
    if (!e) found.set(k, (e = { nick }));
    return e;
  };
  for (const { meta: m, lines, nicklist } of buffers) {
    if (m.kind !== 'channel' && m.kind !== 'private') continue;
    if (m.kind === 'private') entry(m, m.label).query = m;
    for (const n of nicklist.nicks) if (n.visible && n.name) entry(m, n.name).listed ??= m;
    for (const l of lines) {
      if (!l.nick || l.self_msg || l.event) continue;
      const e = entry(m, l.nick);
      if (!e.newest || l.date >= e.newest.date) e.newest = { date: l.date, meta: m };
    }
  }
  const people: Person[] = [];
  for (const [k, e] of found) {
    if (own.has(k)) continue;
    const target = e.query ?? e.newest?.meta ?? e.listed;
    if (target) people.push({ nick: e.nick, target, query: target === e.query });
  }
  return people;
}

/** The command line a completion candidate makes of `query` (the cursor at its end). */
export const completedCommand = (query: string, c: Completion, word: string): string =>
  applyCompletion(query, query.length, c, word).text.trimEnd();

export type PaletteEntry =
  | { kind: 'buffer'; key: string; meta: BufferMeta; counts: [number, number, number, number] }
  | { kind: 'command'; key: string; command: string }
  | { kind: 'person'; key: string; person: Person }
  | { kind: 'action'; key: string; label: string };

/**
 * The quick switcher's rows for `query`. A query starting with `/` lists commands only
 * (`commands`: WeeChat's completions of it, plus the query as typed). Otherwise buffers
 * (fuzzy, with activity first on an empty query and the current buffer left out) and, from
 * two characters on, people (but not twice: an open query is its buffer's row), below
 * buffers that match as well, and Blether's own views (`actions`, such as Mentions), above
 * them. At most 50 rows.
 */
export function paletteEntries(
  query: string,
  o: {
    metas: BufferMeta[];
    counts: (id: number) => [number, number, number, number];
    current: number | null;
    people: Person[];
    commands: string[];
    actions?: { key: string; label: string }[];
  },
): PaletteEntry[] {
  if (query.startsWith('/')) {
    const typed = query.trimEnd();
    const all = [...o.commands, ...(typed.length > 1 ? [typed] : [])];
    return [...new Set(all)].slice(0, 50).map((command) => ({ kind: 'command', key: `command:${command}`, command }));
  }
  type Scored = { e: PaletteEntry; score: number; rank: number; activity: number; order: number };
  const rows: Scored[] = [];
  for (const m of o.metas) {
    if (!query && m.id === o.current) continue;
    const score = Math.max(fuzzyScore(query, shortLabel(m)), fuzzyScore(query, m.label), fuzzyScore(query, m.name) - 50);
    if (score < 0) continue;
    const c = o.counts(m.id);
    const activity = c[3] * 1000 + c[2] * 100 + c[1];
    rows.push({ e: { kind: 'buffer', key: `buffer:${m.id}`, meta: m, counts: c }, score: score + (query ? 0 : activity), rank: 0, activity, order: m.number });
  }
  if (query.length >= 2) {
    for (const a of o.actions ?? []) {
      const score = fuzzyScore(query, a.label);
      if (score >= 0) rows.push({ e: { kind: 'action', key: `action:${a.key}`, label: a.label }, score, rank: -1, activity: 0, order: 0 });
    }
    const listed = new Set(o.metas.map((m) => m.id));
    for (const p of o.people) {
      // Their query is a buffer row already.
      if (p.query && listed.has(p.target.id)) continue;
      const score = fuzzyScore(query, p.nick);
      if (score < 0) continue;
      rows.push({ e: { kind: 'person', key: `person:${p.target.server ?? ''}:${p.nick}`, person: p }, score, rank: 1, activity: 0, order: p.target.number });
    }
  }
  rows.sort((a, b) => b.score - a.score || a.rank - b.rank || b.activity - a.activity || a.order - b.order);
  return rows.slice(0, 50).map((r) => r.e);
}

// ---- mentions (G16) ----

/** One row of the Mentions view: a line that mentioned the user, or a private message. */
export interface MentionItem {
  /** The connection (profile id), when known (see [`mentionItems`]). */
  profile?: string | null;
  buffer: string;
  label: string;
  server: string | null;
  /** The buffer in this session, when it is open. */
  bufferId: number | null;
  date: number;
  /** Line id in this session's WeeChat (null for lines from earlier sessions). */
  lineId: number | null;
  nick: string | null;
  text: string;
  private: boolean;
}

/** Private messages shown in the Mentions view: those of the last day. */
export const PRIVATE_WINDOW_MS = 86_400_000;

/**
 * A loaded line as a row of the Mentions view, if it is one: a highlight, or a message in
 * a private buffer (shown while it is of the last day: see [`mentionItems`]). Displayed lines
 * by others only, events excluded.
 */
export function lineMention(m: BufferMeta, l: LineView): MentionItem | null {
  if (!l.displayed || l.self_msg || l.event) return null;
  if (!l.highlight && !(m.kind === 'private' && l.nick)) return null;
  return { buffer: m.name, label: m.label, server: m.server, bufferId: m.id, date: l.date, lineId: l.id, nick: l.nick, text: plain(l.message), private: !l.highlight };
}

/** What a screen reader is told of a new line: in the buffer shown (`shown`), every message;
 *  elsewhere, mentions and private messages. Joins, parts, quits and other events are not
 *  announced, nor lines of one's own or hidden by WeeChat's filters. */
export function announcement(m: BufferMeta, l: LineView, shown: boolean): string | null {
  if (!l.displayed || l.self_msg || l.event) return null;
  const text = plain(l.message);
  if (shown) return l.nick ? `${l.nick}: ${text}` : text;
  const it = lineMention(m, l);
  if (!it) return null;
  return `${it.private ? 'Private message' : 'Mention'} in ${m.label}${l.nick ? ` from ${l.nick}` : ''}: ${text}`;
}

/** Every [`lineMention`] of a buffer's lines, oldest first. */
export function bufferMentions(m: BufferMeta, lines: LineView[]): MentionItem[] {
  const items: MentionItem[] = [];
  for (const l of lines) {
    const it = lineMention(m, l);
    if (it) items.push(it);
  }
  return items;
}

/**
 * The Mentions view's rows, oldest first: the stored history plus what the loaded buffers
 * hold (`live`: the store's [`lineMention`]s; private messages count while of the last day),
 * each line once (by buffer, text and a date within a second: WeeChat's backlog keeps seconds
 * only). `metas`: the open buffers, for the history's labels.
 */
export function mentionItems(history: Mention[], live: MentionItem[], metas: BufferMeta[], now: number, owner?: Record<number, string>): MentionItem[] {
  // With `owner` (several connections), a buffer is known by its connection and name: two
  // WeeChats can have buffers of the same name.
  const conn = (p: string | null | undefined) => (owner ? (p ?? '') : '');
  const byName = new Map(metas.map((m) => [`${conn(owner?.[m.id])}\u0000${m.name}`, m]));
  const items = live
    .filter((it) => !it.private || it.date >= now - PRIVATE_WINDOW_MS)
    .map((it) => (owner && it.bufferId !== null ? { ...it, profile: owner[it.bufferId] ?? null } : it));
  const seen = new Map<string, number[]>();
  for (const it of items) {
    const k = `${conn(it.profile)}\u0000${it.buffer}\u0000${it.text}`;
    let dates = seen.get(k);
    if (!dates) seen.set(k, (dates = []));
    dates.push(it.date);
  }
  for (const h of history) {
    const dates = seen.get(`${conn(h.profile)}\u0000${h.buffer}\u0000${h.text}`);
    if (dates?.some((d) => Math.abs(d - h.date) < 1000)) continue;
    const m = byName.get(`${conn(h.profile)}\u0000${h.buffer}`);
    items.push({ ...(owner ? { profile: h.profile } : {}), buffer: h.buffer, label: m?.label ?? h.label, server: m?.server ?? null, bufferId: m?.id ?? null, date: h.date, lineId: null, nick: h.nick, text: h.text, private: false });
  }
  // The same row twice is shown once: the Mentions view keys its rows by these, and a key
  // seen twice stops it from opening at all.
  const rows = new Set<string>();
  const unique = items.filter((it) => {
    const k = `${conn(it.profile)}\u0000${it.buffer}\u0000${it.date}\u0000${it.lineId}\u0000${it.text}`;
    if (rows.has(k)) return false;
    rows.add(k);
    return true;
  });
  return unique.sort((a, b) => a.date - b.date);
}

/** Mentions (not private messages) after `seen` (ms), for the sidebar entry. */
export const mentionsSince = (items: MentionItem[], seen: number): number => items.filter((i) => !i.private && i.date > seen).length;

/** Rows grouped by buffer; the group with the newest row last. */
export function mentionGroups(
  items: MentionItem[],
): { profile: string | null; buffer: string; label: string; server: string | null; bufferId: number | null; items: MentionItem[] }[] {
  const groups = new Map<string, { profile: string | null; buffer: string; label: string; server: string | null; bufferId: number | null; items: MentionItem[] }>();
  for (const it of items) {
    // By connection too: two WeeChats can have a buffer of the same name.
    const key = `${it.profile ?? ''}\u0000${it.buffer}`;
    let g = groups.get(key);
    if (!g) groups.set(key, (g = { profile: it.profile ?? null, buffer: it.buffer, label: it.label, server: it.server, bufferId: it.bufferId, items: [] }));
    g.items.push(it);
  }
  return [...groups.values()].sort((a, b) => a.items[a.items.length - 1].date - b.items[b.items.length - 1].date);
}

/** Unread lines that count in the window's title (WeeChat's message, private and highlight
 *  levels), as the core counts them. */
export function importantUnread(hotlists: Iterable<{ counts: number[] }>): number {
  let n = 0;
  for (const h of hotlists) n += (h.counts[1] ?? 0) + (h.counts[2] ?? 0) + (h.counts[3] ?? 0);
  return n;
}

/** How many lines came at the end of a buffer: those after the line that was last
 *  (`lastId`). Older lines put in front (scrolling back) are not new. Without it (cleared, or
 *  nothing before), by how many more there are. */
export function linesAppended(lines: readonly { id: number }[], lastId: number | null, lastCount: number): number {
  const count = lines.length;
  if (!count || lines[count - 1].id === lastId) return 0;
  if (lastId !== null) {
    for (let i = count - 2; i >= 0; i--) if (lines[i].id === lastId) return count - 1 - i;
  }
  return Math.max(0, count - lastCount);
}

/** Keys for an `{#each}` that are never the same twice: `key` of each item, followed by how many
 *  items before had that key too (lines without a date, or with an id repeated). */
export function uniqueKeys<T>(items: T[], key: (item: T) => string): string[] {
  const seen = new Map<string, number>();
  return items.map((it) => {
    const k = key(it);
    const n = seen.get(k) ?? 0;
    seen.set(k, n + 1);
    return n ? `${k}#${n}` : k;
  });
}

/** A line to show again: by id in this session, else by text and a date within a second. */
export function findLine(lines: LineView[], r: { lineId: number | null; date: number; text: string }): LineView | undefined {
  if (r.lineId !== null) {
    const byId = lines.find((l) => l.id === r.lineId && l.date === r.date);
    if (byId) return byId;
  }
  return lines.find((l) => Math.abs(l.date - r.date) < 1000 && plain(l.message) === r.text);
}

// ---- message search (G15) ----

/** A search snippet as plain and marked parts (`ranges` in characters, as Rust counts them). */
export function snippetParts(snippet: string, ranges: [number, number][]): { text: string; mark: boolean }[] {
  const chars = Array.from(snippet);
  const parts: { text: string; mark: boolean }[] = [];
  let at = 0;
  for (const [a, b] of [...ranges].sort((x, y) => x[0] - y[0])) {
    if (a < at || b > chars.length || a >= b) continue;
    if (a > at) parts.push({ text: chars.slice(at, a).join(''), mark: false });
    parts.push({ text: chars.slice(a, b).join(''), mark: true });
    at = b;
  }
  if (at < chars.length) parts.push({ text: chars.slice(at).join(''), mark: false });
  return parts;
}

// ---- "Set up your IRC" (G18) ----

/** Channels typed in any way ("weechat, #rust  &local") as WeeChat wants them. */
export function channelList(text: string): string[] {
  const out: string[] = [];
  for (const raw of text.split(/[\s,]+/)) {
    const c = raw.trim();
    if (!c) continue;
    const name = /^[#&+!]/.test(c) ? c : `#${c}`;
    if (!out.some((o) => o.toLowerCase() === name.toLowerCase())) out.push(name);
  }
  return out;
}

/** WeeChat's name for a network from its host ("irc.libera.chat" → "libera"), as
 *  `network_name` in src-tauri/src/irc_setup.rs. */
export function networkName(host: string): string {
  let h = host.trim().toLowerCase();
  if (h.startsWith('irc.')) h = h.slice(4);
  const name = (h.split('.')[0] ?? '').replace(/[^a-z0-9-]/g, '');
  return !name || /^[0-9]/.test(name) ? `net${name}` : name;
}
