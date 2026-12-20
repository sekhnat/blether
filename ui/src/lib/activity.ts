// Unread activity, as the sidebar, the themes' bars and the Abyss gauge show it.

import type { BufferMeta, LineView } from './types';

/** WeeChat hotlist counts: [low, message, private, highlight]. */
export type Counts = readonly [number, number, number, number];

export interface Badge {
  n: number;
  /** 'hl' a mention, 'priv' a private message, 'msg' messages. */
  cls: 'hl' | 'priv' | 'msg';
}

/** The unread badge for a buffer, or null when there is nothing worth counting. */
export function badge(kind: BufferMeta['kind'], [, msg, priv, hl]: Counts): Badge | null {
  if (hl) return { n: hl + priv + msg, cls: 'hl' };
  if (priv) return { n: priv + msg, cls: 'priv' };
  if (msg && (kind === 'channel' || kind === 'private')) return { n: msg, cls: 'msg' };
  return null;
}

const RANK = { hl: 0, priv: 1, msg: 2 } as const;

/** Buffers with a badge, mentions first, then private messages, then the busiest. */
export function active<T extends { kind: BufferMeta['kind'] }>(items: T[], counts: (item: T) => Counts): { item: T; badge: Badge }[] {
  const out: { item: T; badge: Badge; i: number }[] = [];
  items.forEach((item, i) => {
    const b = badge(item.kind, counts(item));
    if (b) out.push({ item, badge: b, i });
  });
  out.sort((a, b) => RANK[a.badge.cls] - RANK[b.badge.cls] || (a.badge.cls === 'msg' ? b.badge.n - a.badge.n : 0) || a.i - b.i);
  return out.map(({ item, badge }) => ({ item, badge }));
}

/** A heat bar's fill, in percent of the busiest buffer: 0 when quiet, otherwise at least 8. */
export function heat(count: number, max: number): number {
  if (!(count > 0) || !(max > 0)) return 0;
  return Math.min(100, Math.max(8, Math.round((count / max) * 100)));
}

export interface GaugeSlot {
  /** Start of the slot, ms since epoch. */
  from: number;
  /** Message lines in the slot. */
  count: number;
  /** 0 none, 1 some, 2 busy (at least half the busiest slot), 3 holds a mention. */
  level: 0 | 1 | 2 | 3;
}

/**
 * The lines of the last `spanMs` before `now` in `slots` equal slots, oldest first: what the
 * Abyss theme's gauge draws as dots. Joins, parts and other events are not counted.
 */
export function gauge(lines: readonly LineView[], now: number, slots = 24, spanMs = 24 * 3600_000): GaugeSlot[] {
  const size = spanMs / slots;
  const start = now - spanMs;
  const out: GaugeSlot[] = Array.from({ length: slots }, (_, i) => ({ from: start + i * size, count: 0, level: 0 }));
  const hl = new Array<boolean>(slots).fill(false);
  for (const l of lines) {
    if (l.event || !l.displayed || l.date < start || l.date > now) continue;
    const i = Math.min(slots - 1, Math.floor((l.date - start) / size));
    out[i].count++;
    if (l.highlight) hl[i] = true;
  }
  const max = Math.max(0, ...out.map((s) => s.count));
  for (const [i, s] of out.entries()) s.level = hl[i] ? 3 : s.count === 0 ? 0 : s.count * 2 >= max ? 2 : 1;
  return out;
}
