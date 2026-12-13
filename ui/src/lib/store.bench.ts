// The page's reducer on the updates that come in numbers:
//   pnpm -C ui bench
import { bench, describe } from 'vitest';
import { applyDelta, applyDeltas, emptyStore, type Store } from './store';
import type { BufferSnapshot, Delta, LineView } from './types';
import session from './fixtures/session.json';

const deltas = session.deltas as unknown as Delta[];
const snapshot = (session.final.buffers as unknown as BufferSnapshot[]).find((b) => b.meta.name === 'core.#rust')!;
const template = snapshot.lines.find((l) => !l.event)!;
const line = (id: number): LineView => ({ ...template, id, date: template.date + id });

/** One buffer holding 4000 lines. */
function withLines(n: number): Store {
  const buffer: BufferSnapshot = { ...snapshot, lines: Array.from({ length: n }, (_, i) => line(i + 1)) };
  return applyDelta(emptyStore(), { type: 'reset', buffers: [buffer], version: null });
}

describe('applyDelta', () => {
  const nicks: Delta[] = Array.from({ length: 500 }, (_, i) => ({
    type: 'nick_upsert',
    buffer_id: snapshot.meta.id,
    nick: { id: 1000 + i, group_id: 0, name: `nick${i}`, prefix: '', prefix_color: null, color: null, visible: true },
  })) as unknown as Delta[];
  const loaded = deltas.reduce(applyDelta, emptyStore());
  bench('a batch of 500 nick_upsert', () => {
    applyDeltas(loaded, nicks);
  });

  const big = withLines(4000);
  const added: Delta[] = Array.from({ length: 100 }, (_, i) => ({ type: 'line_added', buffer_id: snapshot.meta.id, line: line(5000 + i) }));
  bench('100 line_added to a buffer of 4000 lines', () => {
    applyDeltas(big, added);
  });
});
