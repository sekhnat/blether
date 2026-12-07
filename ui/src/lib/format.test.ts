import { describe, expect, it } from 'vitest';
import { spanStyle, cssColor } from './colors';
import session from './fixtures/session.json';
import {
  applyCompletion,
  buildRows,
  cpLen,
  dropPrefix,
  eventSummary,
  formatFingerprint,
  fuzzyScore,
  nickSections,
  plain,
  sidebarGroups,
} from './format';
import { ATTR, type BufferMeta, type BufferSnapshot, type Completion } from './types';

const buffers = (session.final as unknown as { buffers: BufferSnapshot[] }).buffers;
const rust = buffers.find((b) => b.meta.name === 'core.#rust')!;

describe('buildRows (recorded #rust lines)', () => {
  it('collapses join/quit runs, groups consecutive messages and keeps actions separate', () => {
    const rows = buildRows(rust.lines, { readMarker: null, showEvents: true });
    const kinds = rows.map((r) => (r.kind === 'line' ? `line:${r.line.nick}${r.continued ? '+' : ''}` : r.kind));
    expect(kinds).toEqual(['day', 'events', 'line:alice', 'line:alice+', 'line:bob', 'line:me', 'line:alice']);
    const ev = rows[1];
    expect(ev.kind === 'events' && eventSummary(ev.lines)).toBe('2 joined · 1 left');
  });

  it('hides events when join/part display is off', () => {
    const rows = buildRows(rust.lines, { readMarker: null, showEvents: false });
    expect(rows.some((r) => r.kind === 'events' || (r.kind === 'line' && r.line.event))).toBe(false);
  });

  it('places the unread marker after the read line and breaks grouping there', () => {
    const firstAlice = rust.lines.find((l) => l.nick === 'alice' && !l.event)!;
    const rows = buildRows(rust.lines, { readMarker: firstAlice.id, showEvents: true });
    const i = rows.findIndex((r) => r.kind === 'unread');
    expect(i).toBeGreaterThan(0);
    const next = rows[i + 1];
    expect(next.kind === 'line' && next.line.nick === 'alice' && !next.continued).toBe(true);
  });

  it('marks the highlight line', () => {
    expect(rust.lines.filter((l) => l.highlight).map((l) => l.nick)).toEqual(['bob']);
  });
});

describe('nickSections (recorded nicklist)', () => {
  it('orders root nicks, then groups by sort key, with friendly titles', () => {
    const s = nickSections(rust.nicklist.groups, rust.nicklist.nicks);
    expect(s.map((x) => [x.title, x.nicks.map((n) => n.prefix + n.name)])).toEqual([
      ['Members', ['carol']],
      ['Operators', ['@alice']],
      ['Voiced', ['+bob']],
    ]);
  });
});

describe('sidebarGroups', () => {
  const meta = (over: Partial<BufferMeta>): BufferMeta => ({ ...rust.meta, hidden: false, ...over });
  it('groups IRC buffers under their server and others under WeeChat', () => {
    const g = sidebarGroups([
      meta({ id: 1, plugin: 'core', kind: 'formatted', server: null, label: 'weechat' }),
      meta({ id: 2, plugin: 'irc', kind: 'server', server: 'libera', label: 'libera' }),
      meta({ id: 3, plugin: 'irc', kind: 'channel', server: 'libera', label: '#rust' }),
      meta({ id: 4, plugin: 'irc', kind: 'private', server: 'libera', label: 'bob' }),
      meta({ id: 5, plugin: 'irc', kind: 'channel', server: 'oftc', label: '#debian', hidden: true }),
    ]);
    expect(g.map((x) => [x.title, x.header?.id ?? null, x.items.map((m) => m.id)])).toEqual([
      ['WeeChat', null, [1]],
      ['libera', 2, [3, 4]],
    ]);
  });
});

describe('spans and colors', () => {
  it('maps WeeChat colors to theme variables and attrs to classes', () => {
    const red = rust.lines.find((l) => plain(l.message).includes('red'))!.message.find((s) => s.text === 'red')!;
    expect(spanStyle(red)).toEqual({ cls: '', style: 'color:var(--c-lightred)' });
    expect(spanStyle({ text: 'x', attrs: ATTR.BOLD | ATTR.ITALIC })).toEqual({ cls: 'b i', style: '' });
    expect(cssColor('@chat_nick')).toBe('var(--r-chat_nick, inherit)');
    expect(cssColor('9')).toBe('var(--t-9)');
    expect(cssColor('214')).toContain('#ffaf00');
    expect(cssColor('default')).toBeNull();
    const rev = spanStyle({ text: 'x', fg: 'red', attrs: ATTR.REVERSE });
    expect(rev.style).toBe('color:var(--bg);background:var(--c-red)');
  });

  it('keeps links from the Rust linkifier', () => {
    expect(rust.meta.title.find((s) => s.href)?.href).toBe('https://www.rust-lang.org');
  });

  it('drops the nick from action messages', () => {
    const action = rust.lines.find((l) => l.tags.includes('irc_action'))!;
    expect(plain(dropPrefix(action.message, 'alice '))).toBe('waves');
    expect(dropPrefix(action.message, 'bob ')).toBe(action.message);
  });
});

describe('completion', () => {
  const c = (over: Partial<Completion>): Completion => ({
    context: 'nick',
    base_word: 'al',
    position_replace: 0,
    add_space: true,
    list: ['alice'],
    ...over,
  });
  it('replaces from WeeChat code-point positions, even after emoji', () => {
    const text = '🙂 hi al';
    const cursor = text.length;
    const r = applyCompletion(text, cursor, c({ position_replace: cpLen('🙂 hi ') }), 'alice');
    expect(r.text).toBe('🙂 hi alice ');
    expect(r.cursor).toBe(r.text.length);
  });
  it('keeps text after the cursor', () => {
    const r = applyCompletion('/hel foo', 4, c({ position_replace: 1, add_space: true }), 'help');
    expect(r.text).toBe('/help  foo');
  });
});

describe('misc', () => {
  it('fuzzy matching prefers substrings', () => {
    expect(fuzzyScore('rus', '#rust')).toBeGreaterThan(fuzzyScore('rst', '#rust'));
    expect(fuzzyScore('xyz', '#rust')).toBe(-1);
  });
  it('formats fingerprints', () => {
    expect(formatFingerprint('abcd01')).toBe('AB:CD:01');
  });
});
