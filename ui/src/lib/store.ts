// Pure reducer applying core deltas to an immutable store (unit-tested with recorded deltas).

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
}

export const emptyStore = (): Store => ({ buffers: {}, order: [], version: null });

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

/** A batch of deltas, in order (their order matters: each applies to the store the last left). */
export function applyDeltas(store: Store, deltas: Delta[]): Store {
  return deltas.reduce(applyDelta, store);
}

export function applyDelta(store: Store, d: Delta): Store {
  switch (d.type) {
    case 'reset': {
      const buffers: Record<number, BufferState> = {};
      for (const s of d.buffers) buffers[s.meta.id] = fromSnapshot(s);
      return { buffers, order: d.buffers.map((s) => s.meta.id), version: d.version };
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
