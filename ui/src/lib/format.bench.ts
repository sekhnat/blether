// The timeline's and the Mentions view's helpers on large inputs:
//   pnpm -C ui bench
import { bench, describe } from 'vitest';
import { RowCache, buildRows, formatTime, mentionItems, type MentionItem } from './format';
import type { BufferSnapshot, LineView } from './types';
import session from './fixtures/session.json';

const snapshot = (session.final.buffers as unknown as BufferSnapshot[]).find((b) => b.meta.name === 'core.#rust')!;
const template = snapshot.lines.find((l) => !l.event)!;
const DAY = 86_400_000;
// 4000 lines over about four days.
const lines: LineView[] = Array.from({ length: 4000 }, (_, i) => ({ ...template, id: i + 1, date: template.date + i * 90_000 }));

describe('timeline rows', () => {
  bench('buildRows over 4000 lines', () => {
    buildRows(lines, { readMarker: 3900, showEvents: true });
  });
  const cache = new RowCache();
  let n = 0;
  bench('RowCache, a line added to 4000', () => {
    const more = [...lines, { ...template, id: 5000 + n, date: template.date + 4000 * 90_000 + n++ }];
    cache.rows(1, more, { readMarker: 3900, showEvents: true });
  });
  bench('formatTime of 4000 dates', () => {
    for (const l of lines) formatTime(l.date, true);
  });
});

describe('mentions', () => {
  // 3000 rows of the same text in one buffer: the same key for all of them.
  const live: MentionItem[] = Array.from({ length: 3000 }, (_, i) => ({
    buffer: 'irc.libera.#rust',
    label: '#rust',
    server: 'libera',
    bufferId: 1,
    date: template.date + i * DAY,
    lineId: i,
    nick: 'alice',
    text: 'blether: ping',
    private: false,
  }));
  bench('mentionItems, 3000 alike', () => {
    mentionItems([], live, [snapshot.meta], template.date);
  });
});
