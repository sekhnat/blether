// Pure reducer applying core deltas to an immutable store (unit-tested with recorded deltas).

import { bufferMentions, lineMention, type MentionItem } from './format';
import type { Away, BufferMeta, BufferSnapshot, Delta, Hotlist, LineView, Nicklist, Version } from './types';

export interface BufferState {
  meta: BufferMeta;
  lines: LineView[];
  nicklist: Nicklist;
  hotlist: Hotlist;
  hasMore: boolean;
  /** Lines and nicklist fetched; a buffer synced without them loads when first shown (G24). */
  loaded: boolean;
  /** The gap filled since the last visit (G19). */
  away: Away | null;
}

export interface Store {
  buffers: Record<number, BufferState>;
  /** Buffer ids in WeeChat order. */
  order: number[];
  version: Version | null;
  /**
   * Per buffer id, its loaded lines that belong in the Mentions view (highlights, private
   * messages), oldest first; buffers with none are absent. Kept up to date by
   * [`applyDelta`], so the view does not scan every line at each update.
   */
  mentions: Record<number, MentionItem[]>;
}

export const emptyStore = (): Store => ({ buffers: {}, order: [], version: null, mentions: {} });

const EMPTY_HOT: Hotlist = { counts: [0, 0, 0, 0] };

function fromSnapshot(s: BufferSnapshot): BufferState {
  return {
    meta: s.meta,
    lines: s.lines,
    nicklist: s.nicklist,
    hotlist: s.hotlist ?? EMPTY_HOT,
    hasMore: s.has_more,
    loaded: s.loaded ?? true,
    away: s.away ?? null,
  };
}

function sortOrder(buffers: Record<number, BufferState>, order: number[]): number[] {
  const pos = new Map(order.map((id, i) => [id, i]));
  return Object.values(buffers)
    .map((b) => b.meta.id)
    .sort((a, b) => {
      const na = buffers[a].meta.number;
      const nb = buffers[b].meta.number;
      return na - nb || (pos.get(a) ?? Infinity) - (pos.get(b) ?? Infinity);
    });
}

function update(store: Store, id: number, f: (b: BufferState) => BufferState): Store {
  const b = store.buffers[id];
  if (!b) return store;
  return { ...store, buffers: { ...store.buffers, [id]: f(b) } };
}

/** A batch of deltas, in order (their order matters: each applies to the store the last left).
 * Consecutive `line_added` of one buffer (a burst of backlog) are appended at once: the same
 * store as one at a time, without copying the buffer's lines for each. */
export function applyDeltas(store: Store, deltas: Delta[]): Store {
  let s = store;
  for (let i = 0; i < deltas.length; ) {
    const d = deltas[i];
    let j = i + 1;
    if (d.type === 'line_added') {
      while (j < deltas.length) {
        const n = deltas[j];
        if (n.type !== 'line_added' || n.buffer_id !== d.buffer_id) break;
        j++;
      }
    }
    if (j - i > 1 && d.type === 'line_added') {
      s = addLines(s, d.buffer_id, deltas.slice(i, j).map((x) => (x as typeof d).line));
    } else {
      s = applyDelta(s, d);
    }
    i = j;
  }
  return s;
}

/** Several `line_added` to buffer `id`, with their mentions. */
function addLines(store: Store, id: number, lines: LineView[]): Store {
  const next = update(store, id, (b) => ({ ...b, lines: [...b.lines, ...lines] }));
  if (next === store) return store;
  const meta = next.buffers[id].meta;
  const items = lines.map((l) => lineMention(meta, l)).filter((it): it is MentionItem => !!it);
  return items.length ? withMentions(next, id, [...(next.mentions[id] ?? []), ...items]) : next;
}

export function applyDelta(store: Store, d: Delta): Store {
  const next = applyToBuffers(store, d);
  return next === store ? store : trackMentions(store, next, d);
}

/** `store` with buffer `id`'s mentions replaced (absent when there are none). */
function withMentions(store: Store, id: number, items: MentionItem[]): Store {
  if (!items.length && !(id in store.mentions)) return store;
  const mentions = { ...store.mentions };
  if (items.length) mentions[id] = items;
  else delete mentions[id];
  return { ...store, mentions };
}

/** Buffer `id`'s mentions found again from its lines. */
function rebuildMentions(store: Store, id: number): Store {
  const b = store.buffers[id];
  return withMentions(store, id, b ? bufferMentions(b.meta, b.lines) : []);
}

/** The fields of a buffer's meta its mentions carry. */
const mentionMetaChanged = (a: BufferMeta, b: BufferMeta) => a.name !== b.name || a.label !== b.label || a.server !== b.server || a.kind !== b.kind;

/** Keep `next.mentions` in step with what `d` changed from `prev`. */
function trackMentions(prev: Store, next: Store, d: Delta): Store {
  switch (d.type) {
    case 'reset': {
      const mentions: Record<number, MentionItem[]> = {};
      for (const s of d.buffers) {
        const items = bufferMentions(s.meta, s.lines);
        if (items.length) mentions[s.meta.id] = items;
      }
      return { ...next, mentions };
    }
    case 'buffer_opened':
    case 'buffer_loaded':
      return rebuildMentions(next, d.buffer.meta.id);
    case 'buffer_updated': {
      const before = prev.buffers[d.meta.id]?.meta;
      return before && mentionMetaChanged(before, d.meta) ? rebuildMentions(next, d.meta.id) : next;
    }
    case 'line_added': {
      const b = next.buffers[d.buffer_id];
      const it = b && lineMention(b.meta, d.line);
      return it ? withMentions(next, d.buffer_id, [...(next.mentions[d.buffer_id] ?? []), it]) : next;
    }
    case 'line_updated':
    case 'line_inserted':
    case 'lines_prepended':
      return rebuildMentions(next, d.buffer_id);
    case 'lines_trimmed':
      return withMentions(next, d.buffer_id, (next.mentions[d.buffer_id] ?? []).filter((it) => it.lineId === null || it.lineId >= d.before_id));
    case 'lines_cleared':
    case 'buffer_closed':
      return withMentions(next, d.buffer_id, []);
    default:
      return next;
  }
}

function applyToBuffers(store: Store, d: Delta): Store {
  switch (d.type) {
    case 'reset': {
      const buffers: Record<number, BufferState> = {};
      for (const s of d.buffers) buffers[s.meta.id] = fromSnapshot(s);
      return { buffers, order: d.buffers.map((s) => s.meta.id), version: d.version, mentions: {} };
    }
    case 'buffer_opened': {
      const buffers = { ...store.buffers, [d.buffer.meta.id]: fromSnapshot(d.buffer) };
      return { ...store, buffers, order: sortOrder(buffers, [...store.order, d.buffer.meta.id]) };
    }
    case 'buffer_updated': {
      const next = update(store, d.meta.id, (b) => ({ ...b, meta: d.meta }));
      return next === store ? store : { ...next, order: sortOrder(next.buffers, next.order) };
    }
    case 'buffer_closed': {
      if (!store.buffers[d.buffer_id]) return store;
      const buffers = { ...store.buffers };
      delete buffers[d.buffer_id];
      return { ...store, buffers, order: store.order.filter((id) => id !== d.buffer_id) };
    }
    case 'buffer_loaded':
      return update(store, d.buffer.meta.id, () => fromSnapshot(d.buffer));
    case 'buffer_away':
      return update(store, d.buffer_id, (b) => ({ ...b, away: d.away }));
    case 'buffer_order':
      return { ...store, order: d.ids.filter((id) => store.buffers[id]) };
    case 'line_added':
      return update(store, d.buffer_id, (b) => ({ ...b, lines: [...b.lines, d.line] }));
    case 'line_updated':
      return update(store, d.buffer_id, (b) => ({
        ...b,
        lines: b.lines.map((l) => (l.id === d.line.id ? d.line : l)),
      }));
    case 'line_inserted':
      return update(store, d.buffer_id, (b) => {
        // Before the first line of a higher id (ids are in order).
        let i = b.lines.length;
        while (i > 0 && b.lines[i - 1].id > d.line.id) i--;
        if (i > 0 && b.lines[i - 1].id === d.line.id) return b;
        return { ...b, lines: [...b.lines.slice(0, i), d.line, ...b.lines.slice(i)] };
      });
    case 'lines_prepended':
      return update(store, d.buffer_id, (b) => {
        const oldest = b.lines[0]?.id ?? Infinity;
        const older = d.lines.filter((l) => l.id < oldest);
        return { ...b, lines: [...older, ...b.lines], hasMore: d.has_more };
      });
    case 'lines_trimmed':
      return update(store, d.buffer_id, (b) => ({
        ...b,
        lines: b.lines.filter((l) => l.id >= d.before_id),
        hasMore: true,
      }));
    case 'lines_cleared':
      return update(store, d.buffer_id, (b) => ({ ...b, lines: [], hasMore: false }));
    case 'nick_group_upsert':
      return update(store, d.buffer_id, (b) => ({
        ...b,
        nicklist: { ...b.nicklist, groups: upsert(b.nicklist.groups, d.group) },
      }));
    case 'nick_group_removed':
      return update(store, d.buffer_id, (b) => ({
        ...b,
        nicklist: {
          groups: b.nicklist.groups.filter((g) => g.id !== d.group_id),
          nicks: b.nicklist.nicks.filter((n) => n.group_id !== d.group_id),
        },
      }));
    case 'nick_upsert':
      return update(store, d.buffer_id, (b) => ({
        ...b,
        nicklist: { ...b.nicklist, nicks: upsert(b.nicklist.nicks, d.nick) },
      }));
    case 'nick_removed':
      return update(store, d.buffer_id, (b) => ({
        ...b,
        nicklist: { ...b.nicklist, nicks: b.nicklist.nicks.filter((n) => n.id !== d.nick_id) },
      }));
    case 'hotlist':
      return update(store, d.buffer_id, (b) => ({ ...b, hotlist: d.hotlist }));
  }
}

function upsert<T extends { id: number }>(items: T[], item: T): T[] {
  const i = items.findIndex((x) => x.id === item.id);
  if (i < 0) return [...items, item];
  const copy = items.slice();
  copy[i] = item;
  return copy;
}

/** The buffers of several connections as one store, and which connection each buffer is of. */
export interface Merged {
  store: Store;
  /** Buffer id → the profile id of its connection. */
  owner: Record<number, string>;
}

/** Several connections' stores as one, in the order given (each one's buffers in its order).
 *  Buffer ids are the app's, unique across connections. `version` is the first's. */
export function mergeStores(stores: { profile: string; store: Store }[]): Merged {
  if (stores.length === 1) {
    const [{ profile, store }] = stores;
    const owner: Record<number, string> = {};
    for (const id of store.order) owner[id] = profile;
    return { store, owner };
  }
  const merged: Store = { buffers: {}, order: [], version: stores[0]?.store.version ?? null, mentions: {} };
  const owner: Record<number, string> = {};
  for (const { profile, store } of stores) {
    Object.assign(merged.buffers, store.buffers);
    Object.assign(merged.mentions, store.mentions);
    merged.order.push(...store.order);
    for (const id of store.order) owner[id] = profile;
  }
  return { store: merged, owner };
}
