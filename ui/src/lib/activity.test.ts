import { describe, expect, it } from 'vitest';
import { active, badge, gauge, heat } from './activity';
import type { LineView } from './types';

describe('badge', () => {
  it('counts mentions, then private messages, then messages in channels and queries only', () => {
    expect(badge('channel', [5, 3, 0, 1])).toEqual({ n: 4, cls: 'hl' });
    expect(badge('private', [0, 1, 2, 0])).toEqual({ n: 3, cls: 'priv' });
    expect(badge('channel', [9, 4, 0, 0])).toEqual({ n: 4, cls: 'msg' });
    expect(badge('server', [0, 4, 0, 0])).toBeNull();
    expect(badge('channel', [7, 0, 0, 0])).toBeNull();
  });
});

describe('active', () => {
  it('orders mentions first, then private messages, then the busiest, keeping order on ties', () => {
    const items = [
      { kind: 'channel' as const, name: 'quiet', c: [3, 0, 0, 0] as const },
      { kind: 'channel' as const, name: 'busy', c: [0, 9, 0, 0] as const },
      { kind: 'channel' as const, name: 'some', c: [0, 2, 0, 0] as const },
      { kind: 'private' as const, name: 'pm', c: [0, 0, 1, 0] as const },
      { kind: 'channel' as const, name: 'mention', c: [0, 1, 0, 1] as const },
      { kind: 'channel' as const, name: 'also9', c: [0, 9, 0, 0] as const },
    ];
    expect(active(items, (i) => i.c).map((a) => a.item.name)).toEqual(['mention', 'pm', 'busy', 'also9', 'some']);
  });
});

describe('heat', () => {
  it('is 0 when quiet, at least 8 otherwise, and 100 for the busiest', () => {
    expect(heat(0, 10)).toBe(0);
    expect(heat(3, 0)).toBe(0);
    expect(heat(1, 100)).toBe(8);
    expect(heat(5, 10)).toBe(50);
    expect(heat(10, 10)).toBe(100);
    expect(heat(20, 10)).toBe(100);
  });
});

describe('gauge', () => {
  const H = 3600_000;
  const now = 100 * H;
  let id = 0;
  const line = (date: number, o: Partial<LineView> = {}): LineView => ({
    id: id++, y: 0, date, displayed: true, highlight: false, notify_level: 1, prefix: [], message: [], tags: [], nick: 'n', self_msg: false, event: false, ...o,
  });

  it('buckets the last day by hour, oldest first, skipping events, hidden and older lines', () => {
    const lines = [
      line(now - 30 * H),
      line(now - 23.5 * H),
      line(now - 0.5 * H),
      line(now - 0.4 * H),
      line(now - 0.3 * H, { event: true }),
      line(now - 0.2 * H, { displayed: false }),
    ];
    const g = gauge(lines, now);
    expect(g).toHaveLength(24);
    expect(g[0].from).toBe(now - 24 * H);
    expect(g.map((s) => s.count)).toEqual([1, ...new Array(22).fill(0), 2]);
    expect(g[0].level).toBe(2);
    expect(g[23].level).toBe(2);
    expect(g[5].level).toBe(0);
  });

  it('marks busy hours and hours with a mention', () => {
    const lines = [line(now - 10.5 * H), ...Array.from({ length: 6 }, () => line(now - 2.5 * H)), line(now - 5.5 * H, { highlight: true })];
    const g = gauge(lines, now);
    expect(g[13].level).toBe(1);
    expect(g[21].level).toBe(2);
    expect(g[18].level).toBe(3);
  });
});
