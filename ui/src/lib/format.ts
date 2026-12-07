// Formatting and grouping helpers (pure; unit-tested).

import type { BufferMeta, Completion, LineView, NickGroupView, NickView, Span } from './types';

export const plain = (spans: Span[]): string => spans.map((s) => s.text).join('');

export function formatTime(ms: number, h24 = true): string {
  return new Date(ms).toLocaleTimeString(undefined, { hour: '2-digit', minute: '2-digit', hour12: !h24 });
}

export function dayKey(ms: number): string {
  const d = new Date(ms);
  return `${d.getFullYear()}-${d.getMonth()}-${d.getDate()}`;
}

export function dayLabel(ms: number, now = Date.now()): string {
  if (dayKey(ms) === dayKey(now)) return 'Today';
  if (dayKey(ms) === dayKey(now - 86_400_000)) return 'Yesterday';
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

export interface SidebarGroup {
  key: string;
  title: string;
  /** The server buffer heading the group, if any. */
  header: BufferMeta | null;
  items: BufferMeta[];
}

/** Group buffers by IRC server (other plugins under "WeeChat"), keeping WeeChat order. */
export function sidebarGroups(metas: BufferMeta[]): SidebarGroup[] {
  const groups: SidebarGroup[] = [];
  const index = new Map<string, SidebarGroup>();
  for (const m of metas) {
    if (m.hidden) continue;
    const key = m.plugin === 'irc' && m.server ? `irc:${m.server}` : 'weechat';
    let g = index.get(key);
    if (!g) {
      g = { key, title: key === 'weechat' ? 'WeeChat' : m.server!, header: null, items: [] };
      index.set(key, g);
      groups.push(g);
    }
    if (m.plugin === 'irc' && m.kind === 'server') g.header = m;
    else g.items.push(m);
  }
  return groups;
}

export type Row =
  | { kind: 'day'; key: string; label: string }
  | { kind: 'unread'; key: string }
  | { kind: 'line'; key: string; line: LineView; continued: boolean }
  | { kind: 'events'; key: string; lines: LineView[] };

export const isMessage = (l: LineView): boolean =>
  !!l.nick && !l.event && (l.tags.includes('irc_privmsg') || l.tags.includes('irc_action') || !l.tags.some((t) => t.startsWith('irc_')));

/**
 * Turn lines into display rows: day separators, the unread marker, grouping of
 * consecutive messages by the same nick (within 5 minutes), and runs of join/part/quit
 * lines collapsed into one row.
 */
export function buildRows(lines: LineView[], opts: { readMarker: number | null; showEvents: boolean; now?: number }): Row[] {
  const rows: Row[] = [];
  let lastDay = '';
  let prev: LineView | null = null;
  let markerPlaced = false;
  let pendingEvents: LineView[] = [];
  const flushEvents = () => {
    if (!pendingEvents.length) return;
    if (pendingEvents.length === 1) {
      rows.push({ kind: 'line', key: `l${pendingEvents[0].id}`, line: pendingEvents[0], continued: false });
    } else {
      rows.push({ kind: 'events', key: `e${pendingEvents[0].id}`, lines: pendingEvents });
    }
    pendingEvents = [];
  };
  for (const line of lines) {
    if (!line.displayed) continue;
    const day = dayKey(line.date);
    if (day !== lastDay) {
      flushEvents();
      rows.push({ kind: 'day', key: `d${day}`, label: dayLabel(line.date, opts.now) });
      lastDay = day;
      prev = null;
    }
    if (!markerPlaced && opts.readMarker !== null && opts.readMarker >= 0 && line.id > opts.readMarker && !line.self_msg) {
      flushEvents();
      rows.push({ kind: 'unread', key: 'unread' });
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
    rows.push({ kind: 'line', key: `l${line.id}`, line, continued });
    prev = line;
  }
  flushEvents();
  return rows;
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
