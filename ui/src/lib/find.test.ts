import { describe, expect, it } from 'vitest';
import { findHits, occurrences } from './find';
import type { LineView } from './types';

const line = (id: number, text: string | LineView['message'], over: Partial<LineView> = {}): LineView => ({
  id,
  y: -1,
  date: id * 1000,
  displayed: true,
  highlight: false,
  notify_level: 1,
  prefix: [],
  message: typeof text === 'string' ? [{ text }] : text,
  tags: [],
  nick: 'alice',
  self_msg: false,
  event: false,
  ...over,
});

describe('find in the buffer', () => {
  it('finds every occurrence, ignoring case, without overlaps', () => {
    expect(occurrences('Rust and rust and RUST', 'rust')).toEqual([0, 9, 18]);
    expect(occurrences('aaaa', 'aa')).toEqual([0, 2]);
    expect(occurrences('nothing here', 'rust')).toEqual([]);
    expect(occurrences('anything', '')).toEqual([]);
  });

  it('keeps to the exact case where lower case changes the length', () => {
    expect(occurrences('İstanbul istanbul', 'istanbul')).toEqual([9]);
  });

  it('lists the hits of the messages, oldest first, one per occurrence', () => {
    const lines = [line(1, 'a rust crate'), line(2, 'no match'), line(3, [{ text: 'Ru' }, { text: 'st and rust' }])];
    expect(findHits(lines, ' rust ', { showFiltered: false })).toEqual([
      { lineId: 1, nth: 0 },
      { lineId: 3, nth: 0 },
      { lineId: 3, nth: 1 },
    ]);
    expect(findHits(lines, '   ', { showFiltered: false })).toEqual([]);
  });

  it('skips events, and lines hidden by filters unless those are shown', () => {
    const lines = [line(1, 'rust joined', { event: true }), line(2, 'filtered rust', { displayed: false }), line(3, 'rust')];
    expect(findHits(lines, 'rust', { showFiltered: false }).map((h) => h.lineId)).toEqual([3]);
    expect(findHits(lines, 'rust', { showFiltered: true }).map((h) => h.lineId)).toEqual([2, 3]);
  });
});
