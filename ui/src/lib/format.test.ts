import type { LineView } from './types';
import { describe, expect, it } from 'vitest';
import { spanStyle, cssColor } from './colors';
import session from './fixtures/session.json';
import {
  RecentMap,
  announcement,
  applyCompletion,
  buildRows,
  dayLabel,
  uniqueKeys,
  linesAppended,
  cpLen,
  dropPrefix,
  eventSummary,
  formatFingerprint,
  fuzzyScore,
  nickSections,
  pace,
  plain,
  sidebarGroups,
  highlightGroup,
  nextHeld,
  topMatch,
  swatchSegments,
  mathSegments,
  linkedChannel,
  isOpenableUrl,
  openableUrl,
  RowCache,
  bufferMentions,
  lineMention,
  keyLabel,
  linkLabel,
  serverMatches,
  inputLines,
  pasteSheet,
  nickIndex,
  paletteEntries,
  completedCommand,
  type Person,
  mentionItems,
  mentionGroups,
  mentionsSince,
  findLine,
  snippetParts,
  channelList,
  networkName,
} from './format';
import { ATTR, type BufferMeta, type BufferSnapshot, type Completion, type Mention } from './types';

const buffers = (session.final as unknown as { buffers: BufferSnapshot[] }).buffers;
const rust = buffers.find((b) => b.meta.name === 'core.#rust')!;

describe('RowCache', () => {
  const opts = { readMarker: null, showEvents: true };
  const next = (id: number, text: string): LineView => ({ ...rust.lines[rust.lines.length - 1], id, message: [{ text }], date: rust.lines[rust.lines.length - 1].date + 1000 });

  it('keeps the rows of earlier lines when a line is added', () => {
    const cache = new RowCache();
    const before = cache.rows(rust.meta.id, rust.lines, opts);
    const after = cache.rows(rust.meta.id, [...rust.lines, next(9001, 'new')], opts);
    expect(after.length).toBe(before.length + 1);
    for (const [i, row] of before.entries()) expect(after[i]).toBe(row);
    expect(before).not.toContain(after[after.length - 1]);
  });

  it('builds the rows again for other options or another buffer', () => {
    const cache = new RowCache();
    const before = cache.rows(rust.meta.id, rust.lines, opts);
    const hidden = cache.rows(rust.meta.id, rust.lines, { ...opts, showEvents: false });
    expect(hidden.some((r) => before.includes(r))).toBe(false);
    const again = cache.rows(rust.meta.id, rust.lines, { ...opts, showEvents: false });
    for (const [i, row] of again.entries()) expect(row).toBe(hidden[i]);
    const other = cache.rows(rust.meta.id + 1, rust.lines, { ...opts, showEvents: false });
    expect(other.some((r) => hidden.includes(r))).toBe(false);
  });

  it('gives the same rows as buildRows', () => {
    const cache = new RowCache();
    cache.rows(rust.meta.id, rust.lines.slice(0, -1), opts);
    expect(cache.rows(rust.meta.id, rust.lines, opts)).toEqual(buildRows(rust.lines, opts));
  });
});

describe('buildRows (recorded #rust lines)', () => {
  it('collapses join/quit runs, groups consecutive messages and keeps actions separate', () => {
    const rows = buildRows(rust.lines, { readMarker: null, showEvents: true });
    const kinds = rows.map((r) => (r.kind === 'line' ? `line:${r.line.nick}${r.continued ? '+' : ''}` : r.kind));
    expect(kinds).toEqual(['day', 'events', 'line:alice', 'line:alice+', 'line:bob', 'line:me', 'line:alice']);
    const ev = rows[1];
    expect(ev.kind === 'events' && eventSummary(ev.lines)).toBe('2 joined · 1 left');
  });

  it('leaves out lines WeeChat filters, or keeps them when asked (shown dimmed)', () => {
    const msgs = rust.lines.filter((l) => !l.event);
    const filtered = msgs.map((l, i) => (i === 1 ? { ...l, displayed: false } : l));
    const ids = (rows: ReturnType<typeof buildRows>) => rows.flatMap((r) => (r.kind === 'line' ? [r.line.id] : []));
    expect(ids(buildRows(filtered, { readMarker: null, showEvents: true }))).toEqual(msgs.filter((_, i) => i !== 1).map((l) => l.id));
    expect(ids(buildRows(filtered, { readMarker: null, showEvents: true, showFiltered: true }))).toEqual(msgs.map((l) => l.id));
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

  it('notes where the lines from this computer end and where the time away began (G19)', () => {
    // A second apart (recorded lines can share one).
    const lines = rust.lines.filter((l) => !l.event).map((l, i) => ({ ...l, date: 1_000_000 + i * 1000 }));
    // The first two as if loaded from the local history: ids of their own, below -1.
    const stored = lines.slice(0, 2).map((l, i) => ({ ...l, id: -10 + i }));
    const all = [...stored, ...lines.slice(2)];
    const after = lines[3].date - 1;
    const rows = buildRows(all, { readMarker: null, showEvents: true, away: { after, complete: false } });
    const notes = rows.flatMap((r, i) => (r.kind === 'note' ? [[i, r.key, r.text]] : []));
    expect(notes.map((n) => n[1])).toEqual(['stored', 'away']);
    expect(notes[1][2]).toContain('no longer in WeeChat');
    const afterStored = rows[(notes[0][0] as number) + 1];
    expect(afterStored.kind === 'line' && afterStored.line.id).toBe(lines[2].id);
    const afterAway = rows[(notes[1][0] as number) + 1];
    expect(afterAway.kind === 'line' && afterAway.line.id).toBe(lines[3].id);
    const plainRows = buildRows(all, { readMarker: null, showEvents: true, away: { after, complete: true } });
    expect(plainRows.find((r) => r.kind === 'note' && r.key === 'away')).toMatchObject({ text: 'While you were away' });
    expect(buildRows(lines, { readMarker: null, showEvents: true }).some((r) => r.kind === 'note')).toBe(false);
  });

  it('marks the highlight line', () => {
    expect(rust.lines.filter((l) => l.highlight).map((l) => l.nick)).toEqual(['bob']);
  });

  // A repeated key stops Svelte's keyed {#each}: the page is no longer updated at all.
  const keysOf = (rows: ReturnType<typeof buildRows>) => rows.map((r) => r.key);

  it('gives every row its own key when dates go back, as in a free buffer (core.secured_data)', () => {
    // A free buffer's blank lines have no date (0) between dated ones.
    const day = new Date(2026, 11, 16, 20).getTime();
    const lines = rust.lines.filter((l) => !l.event).map((l, i) => ({ ...l, id: i, date: i % 2 ? 0 : day + i * 1000 }));
    const rows = buildRows(lines, { readMarker: null, showEvents: true });
    expect(new Set(keysOf(rows)).size).toBe(rows.length);
    // One separator: undated lines and lines back in time start no day.
    expect(rows.filter((r) => r.kind === 'day').map((r) => r.kind === 'day' && r.label)).toEqual([dayLabel(day)]);
  });

  it('gives every row its own key when lines from this computer and from WeeChat alternate', () => {
    const lines = rust.lines.filter((l) => !l.event).map((l, i) => ({ ...l, date: 1_000_000 + i * 1000, id: i % 2 ? i : -10 - i }));
    const rows = buildRows(lines, { readMarker: null, showEvents: true });
    expect(rows.filter((r) => r.kind === 'note').length).toBeGreaterThan(1);
    expect(new Set(keysOf(rows)).size).toBe(rows.length);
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
  const meta = (over: Partial<BufferMeta>): BufferMeta => ({ ...rust.meta, hidden: false, local_variables: {}, ...over });
  // WeeChat order: core buffer, libera (server, merged channel pair at number 3), oftc.
  const metas = [
    meta({ id: 1, number: 1, plugin: 'core', kind: 'formatted', server: null, name: 'core.weechat', label: 'weechat' }),
    meta({ id: 2, number: 2, plugin: 'irc', kind: 'server', server: 'libera', name: 'irc.server.libera', label: 'libera' }),
    meta({ id: 3, number: 3, plugin: 'irc', kind: 'channel', server: 'libera', name: 'irc.libera.#rust', label: '#rust' }),
    meta({ id: 4, number: 3, plugin: 'irc', kind: 'channel', server: 'libera', name: 'irc.libera.#go', label: '#go' }),
    meta({ id: 5, number: 4, plugin: 'irc', kind: 'private', server: 'libera', name: 'irc.libera.bob', label: 'bob' }),
    meta({ id: 6, number: 5, plugin: 'irc', kind: 'server', server: 'oftc', name: 'irc.server.oftc', label: 'oftc' }),
    meta({ id: 7, number: 6, plugin: 'irc', kind: 'channel', server: 'oftc', name: 'irc.oftc.#rust', label: '#rust' }),
    meta({ id: 8, number: 7, plugin: 'irc', kind: 'channel', server: 'oftc', name: 'irc.oftc.#debian', label: '#debian', hidden: true }),
    meta({ id: 9, number: 8, plugin: 'irc', kind: 'channel', server: 'oftc', name: 'irc.oftc.#pin', label: '#pin', local_variables: { pinned: 'true' } }),
  ];
  const COUNTS: Record<number, [number, number, number, number]> = {
    3: [0, 2, 0, 0],
    4: [5, 0, 0, 0],
    5: [0, 0, 1, 0],
    7: [0, 0, 0, 1],
  };
  const counts = (id: number) => COUNTS[id] ?? [0, 0, 0, 0];
  const shape = (g: ReturnType<typeof sidebarGroups>) =>
    g.map((x) => [x.title, x.header?.id ?? null, x.items.map((i) => (i.detail ? `${i.meta.id}:${i.detail}` : i.meta.id))]);

  it('groups IRC buffers under their server and others under WeeChat (pinned first)', () => {
    expect(shape(sidebarGroups(metas))).toEqual([
      ['Pinned', null, [9]],
      ['WeeChat', null, [1]],
      ['libera', 2, [3, 4, 5]],
      ['oftc', 6, [7]],
    ]);
  });

  it('lists hidden buffers last, only when asked, and filters them too', () => {
    const groups = sidebarGroups(metas, { includeHidden: true });
    expect(shape(groups).at(-1)).toEqual(['Hidden', null, [8]]);
    expect(shape(groups).slice(0, -1)).toEqual(shape(sidebarGroups(metas)));
    expect(shape(sidebarGroups(metas, { includeHidden: true, unreadOnly: true })).at(-1)).toEqual(['Hidden', null, [8]]);
    expect(shape(sidebarGroups(metas, { includeHidden: true, filter: 'rust' })).map((g) => g[0])).not.toContain('Hidden');
    expect(shape(sidebarGroups(metas, { includeHidden: true, filter: 'debian' })).at(-1)).toEqual(['Hidden', null, [8]]);
  });

  it('respects or ignores WeeChat\'s pinned variable, and pins by name', () => {
    expect(shape(sidebarGroups(metas, { respectWeechatPinned: false }))).toEqual([
      ['WeeChat', null, [1]],
      ['libera', 2, [3, 4, 5]],
      ['oftc', 6, [7, 9]],
    ]);
    const pins = new Set(['irc.libera.bob', 'irc.server.oftc']);
    const g = sidebarGroups(metas, { pins });
    expect(shape(g)).toEqual([
      ['Pinned', null, [5, 6, 9]],
      ['WeeChat', null, [1]],
      ['libera', 2, [3, 4]],
      ['oftc', 6, [7]],
    ]);
    expect(g[0].items.every((i) => i.pinned)).toBe(true);
    // Without the section, pinned buffers stay in place (marked).
    const inPlace = sidebarGroups(metas, { pins, pinnedSection: false });
    expect(shape(inPlace)).toEqual([
      ['WeeChat', null, [1]],
      ['libera', 2, [3, 4, 5]],
      ['oftc', 6, [7, 9]],
    ]);
    expect(inPlace[1].items.find((i) => i.meta.id === 5)!.pinned).toBe(true);
  });

  it('only unread: keeps unread, current and pinned buffers; drops empty groups', () => {
    expect(shape(sidebarGroups(metas, { unreadOnly: true, counts, current: 1 }))).toEqual([
      ['Pinned', null, [9]],
      ['WeeChat', null, [1]],
      ['libera', 2, [3, 5]],
      ['oftc', 6, [7]],
    ]);
    // Joins/parts count only when asked; nothing current; nothing pinned.
    expect(shape(sidebarGroups(metas, { unreadOnly: true, counts, includeLow: true, respectWeechatPinned: false }))).toEqual([
      ['libera', 2, [3, 4, 5]],
      ['oftc', 6, [7]],
    ]);
    expect(sidebarGroups(metas, { unreadOnly: true, counts: () => [0, 0, 0, 0], respectWeechatPinned: false })).toEqual([]);
    // A group whose server buffer is current stays, with only its header.
    expect(shape(sidebarGroups(metas, { unreadOnly: true, counts: () => [0, 0, 0, 0], current: 6, respectWeechatPinned: false }))).toEqual([
      ['oftc', 6, []],
    ]);
  });

  it('flat list in WeeChat order names the server for ambiguous labels', () => {
    expect(shape(sidebarGroups(metas, { groupByServer: false, pinnedSection: false }))).toEqual([
      ['', null, [1, 2, '3:libera', 4, 5, 6, '7:oftc', 9]],
    ]);
  });

  it('filters fuzzily and picks the top match', () => {
    const g = sidebarGroups(metas, { filter: 'deb', pinnedSection: false });
    expect(shape(g)).toEqual([]);
    const r = sidebarGroups(metas, { filter: 'rust' });
    expect(shape(r)).toEqual([
      ['libera', 2, [3]],
      ['oftc', 6, [7]],
    ]);
    expect(topMatch(r, 'rust')!.id).toBe(3);
    expect(topMatch(sidebarGroups(metas), 'bob')!.id).toBe(5);
    expect(topMatch(sidebarGroups(metas), 'zzz')).toBeNull();
    expect(topMatch(sidebarGroups(metas), '  ')).toBeNull();
  });

  describe('Highlights section', () => {
    const none = new Set<number>();
    const lift = (over: Partial<Parameters<typeof highlightGroup>[1]> = {}) => highlightGroup(metas, { counts, shown: none, held: none, ...over });
    const ids = (g: ReturnType<typeof highlightGroup>) => g?.items.map((i) => (i.detail ? `${i.meta.id}:${i.detail}` : i.meta.id)) ?? [];

    it('lifts buffers with a private message or a highlight, naming their server', () => {
      // 3 has plain messages, 4 joins only: they stay where they are.
      expect(ids(lift())).toEqual(['5:libera', '7:oftc']);
      expect(lift({ counts: () => [3, 3, 0, 0] })).toBeNull();
    });

    it('leaves them out of their own group, pinned ones included', () => {
      const all = (id: number) => (id === 9 ? ([0, 0, 0, 2] as const) : counts(id));
      const g = lift({ counts: all, pinned: (m) => m.id === 9 });
      expect(ids(g)).toEqual(['5:libera', '7:oftc', '9:oftc']);
      expect(g!.items.map((i) => i.pinned)).toEqual([false, false, true]);
      const lifted = new Set(g!.items.map((i) => i.meta.id));
      expect(shape(sidebarGroups(metas, { counts: all, lifted }))).toEqual([
        ['WeeChat', null, [1]],
        ['libera', 2, [3, 4]],
        ['oftc', 6, []],
      ]);
    });

    it('never lifts a server buffer or a hidden one', () => {
      expect(ids(lift({ counts: () => [0, 0, 1, 1] }))).toEqual([1, '3:libera', '4:libera', '5:libera', '7:oftc', '9:oftc']);
    });

    it('keeps a shown buffer only while it is held', () => {
      expect(ids(lift({ shown: new Set([7]) }))).toEqual(['5:libera']);
      expect(ids(lift({ shown: new Set([7]), held: new Set([7]) }))).toEqual(['5:libera', '7:oftc']);
      // Read (no counts left) but still shown and held: it stays until left.
      expect(ids(lift({ counts: () => [0, 0, 0, 0], shown: new Set([7]), held: new Set([7]) }))).toEqual(['7:oftc']);
    });

    it('applies the filter', () => {
      expect(ids(lift({ filter: 'bob' }))).toEqual(['5:libera']);
      expect(lift({ filter: 'zzz' })).toBeNull();
    });

    it('holds a buffer opened while it notifies, until it leaves every pane', () => {
      // Opening #rust on oftc (a highlight): held.
      let held = nextHeld(none, new Set([3]), [7], counts);
      expect([...held]).toEqual([7]);
      // Read now, still shown (beside another one): still held.
      held = nextHeld(held, new Set([7]), [7, 3], () => [0, 0, 0, 0]);
      expect([...held]).toEqual([7]);
      // Left: no longer held.
      expect([...nextHeld(held, new Set([7, 3]), [3], counts)]).toEqual([]);
      // Already shown when the highlight arrives: not held.
      expect([...nextHeld(none, new Set([7]), [7], counts)]).toEqual([]);
    });
  });
});

describe('spans and colors', () => {
  it('maps WeeChat colors to theme variables and attrs to classes', () => {
    const red = rust.lines.find((l) => plain(l.message).includes('red'))!.message.find((s) => s.text === 'red')!;
    expect(spanStyle(red)).toEqual({ cls: '', style: 'color:var(--c-lightred)' });
    expect(spanStyle({ text: 'x', attrs: ATTR.BOLD | ATTR.ITALIC })).toEqual({ cls: 'b i', style: '' });
    expect(cssColor('@chat_nick')).toBe('var(--r-chat_nick, inherit)');
    // Nothing but a role name goes into the CSS value.
    expect(cssColor('@x) ; background: url(https://e.example/)')).toBeNull();
    expect(cssColor('@')).toBeNull();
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

describe('paste guard', () => {
  it('counts lines as the backend sends them', () => {
    // The cases of split_multiline_input in src-tauri/src/core.rs.
    expect(inputLines('a\n\n/b\nc\n')).toBe(3);
    expect(inputLines('one line\n\n')).toBe(1);
    expect(inputLines('a\r\nb\r\n')).toBe(2);
    expect(inputLines('')).toBe(0);
    expect(inputLines('\n\n')).toBe(0);
  });
  it('asks above the threshold, never on multiline buffers or with 0', () => {
    const six = 'a\nb\nc\nd\ne\nf';
    expect(pasteSheet(six, { multiline: false, confirmLines: 5 })).toMatchObject({ lines: 6, messages: 6, offerUpload: false });
    expect(pasteSheet('a\nb\nc\nd\ne', { multiline: false, confirmLines: 5 })).toBeNull();
    expect(pasteSheet('a\n\n\nb\nc\nd\ne\n', { multiline: false, confirmLines: 5 })).toBeNull();
    expect(pasteSheet(six, { multiline: true, confirmLines: 5 })).toBeNull();
    expect(pasteSheet(six, { multiline: false, confirmLines: 0 })).toBeNull();
  });
  it('offers an upload for long pastes when uploads are on (G14)', () => {
    const lines = (n: number) => Array.from({ length: n }, (_, i) => `line ${i}`).join('\n');
    const o = { multiline: false, confirmLines: 5, uploadLines: 15, uploadsOn: true };
    expect(pasteSheet(lines(16), o)).toMatchObject({ lines: 16, messages: 16, offerUpload: true });
    expect(pasteSheet(lines(15), o)).toMatchObject({ offerUpload: false });
    expect(pasteSheet(lines(16), { ...o, uploadsOn: false })).toMatchObject({ offerUpload: false });
    expect(pasteSheet(lines(16), { ...o, uploadLines: 0 })).toMatchObject({ offerUpload: false });
    // Size alone: one long line, asked even though it is one message.
    const long = 'x'.repeat(10 * 1024 + 1);
    expect(pasteSheet(long, o)).toEqual({ lines: 1, messages: 1, bytes: long.length, offerUpload: true });
    expect(pasteSheet('é'.repeat(5200), o)?.offerUpload).toBe(true);
    // Multiline buffers send one message: asked only for the upload offer.
    expect(pasteSheet(lines(16), { ...o, multiline: true })).toMatchObject({ messages: 1, offerUpload: true });
    expect(pasteSheet(lines(8), { ...o, multiline: true })).toBeNull();
    // Only the pasted part counts for the offer; the whole text for the messages.
    expect(pasteSheet(`${lines(20)}\nshort`, o, 'short')).toMatchObject({ lines: 21, offerUpload: false });
  });
});

describe('palette (G13)', () => {
  const meta = (over: Partial<BufferMeta>): BufferMeta => ({ ...rust.meta, hidden: false, local_variables: {}, nick: 'me', ...over });
  const rustChan = meta({ id: 1, number: 2, plugin: 'irc', kind: 'channel', server: 'libera', name: 'irc.libera.#rust', label: '#rust' });
  const goChan = meta({ id: 2, number: 3, plugin: 'irc', kind: 'channel', server: 'libera', name: 'irc.libera.#go', label: '#go' });
  const bobQuery = meta({ id: 3, number: 4, plugin: 'irc', kind: 'private', server: 'libera', name: 'irc.libera.bob', label: 'bob' });
  const oftcChan = meta({ id: 4, number: 5, plugin: 'irc', kind: 'channel', server: 'oftc', name: 'irc.oftc.#rust', label: '#rust' });
  const server = meta({ id: 5, number: 1, plugin: 'irc', kind: 'server', server: 'libera', name: 'irc.server.libera', label: 'libera' });
  const line = (nick: string, date: number, over: Partial<LineView> = {}): LineView => ({
    id: date, y: -1, date, displayed: true, highlight: false, notify_level: 1, prefix: [], message: [], tags: [], nick, self_msg: false, event: false, ...over,
  });
  const nicks = (...names: string[]) => ({ groups: [], nicks: names.map((name, i) => ({ id: i, group_id: 0, name, prefix: '', prefix_color: null, color: null, visible: true })) });
  const buffers = [
    { meta: server, lines: [line('NickServ', 50)], nicklist: nicks() },
    { meta: rustChan, lines: [line('alice', 10), line('carol', 20), line('me', 30, { self_msg: true })], nicklist: nicks('alice', 'bob', 'carol', 'me', 'dave') },
    { meta: goChan, lines: [line('alice', 40), line('erin', 45, { event: true })], nicklist: nicks('alice', 'erin') },
    { meta: bobQuery, lines: [line('bob', 5)], nicklist: nicks() },
    { meta: oftcChan, lines: [], nicklist: nicks('alice') },
  ];
  const people = nickIndex(buffers);
  const target = (nick: string, srv = 'libera') => people.find((p) => p.nick === nick && p.target.server === srv);

  it('finds people in nicklists and recent lines, own nick left out', () => {
    expect(people.map((p) => `${p.nick}@${p.target.server}`).sort()).toEqual(
      ['alice@libera', 'alice@oftc', 'bob@libera', 'carol@libera', 'dave@libera', 'erin@libera'].sort(),
    );
    expect(people.some((p) => p.nick === 'NickServ')).toBe(false);
  });
  it('goes to the query first, else the newest line, else a nicklist', () => {
    expect(target('bob')).toMatchObject({ target: bobQuery, query: true });
    expect(target('alice')).toMatchObject({ target: goChan, query: false });
    expect(target('carol')?.target).toBe(rustChan);
    expect(target('dave')?.target).toBe(rustChan);
    // A join is no line of theirs: the nicklist decides.
    expect(target('erin')?.target).toBe(goChan);
    expect(target('alice', 'oftc')?.target).toBe(oftcChan);
  });
  const opts = (over: Partial<Parameters<typeof paletteEntries>[1]> = {}) => ({
    metas: [server, rustChan, goChan, bobQuery, oftcChan],
    counts: (id: number): [number, number, number, number] => (id === 4 ? [0, 0, 0, 2] : [0, 0, 0, 0]),
    current: 1,
    people,
    commands: [] as string[],
    ...over,
  });
  const keys = (q: string, over = {}) => paletteEntries(q, opts(over)).map((e) => e.key);
  it('lists buffers, activity first, without the current one, when empty', () => {
    expect(keys('')[0]).toBe('buffer:4');
    expect(keys('')).not.toContain('buffer:1');
    expect(keys('').every((k) => k.startsWith('buffer:'))).toBe(true);
  });
  it('adds people from two characters on, below matching buffers', () => {
    expect(keys('b').some((k) => k.startsWith('person:'))).toBe(false);
    expect(keys('car')).toEqual(['person:libera:carol']);
    // "go" matches #go and no one: the buffer only.
    expect(keys('go')).toEqual(['buffer:2']);
    // dave matches as a person; a buffer named like him would come first.
    const dave = meta({ id: 6, number: 6, plugin: 'irc', kind: 'channel', server: 'libera', name: 'irc.libera.#dave', label: '#dave' });
    const both = keys('dave', { metas: [server, rustChan, dave] });
    expect(both).toEqual(['buffer:6', 'person:libera:dave']);
  });
  it('shows an open query once, as its buffer', () => {
    expect(keys('bob')).toEqual(['buffer:3']);
    // Not listed (hidden buffers off): the person row leads to it.
    expect(keys('bob', { metas: [server, rustChan] })).toEqual(['person:libera:bob']);
  });
  it('lists commands only for a slash query, the typed line last', () => {
    expect(keys('/jo', { commands: ['/join'] })).toEqual(['command:/join', 'command:/jo']);
    expect(keys('/join', { commands: ['/join'] })).toEqual(['command:/join']);
    expect(keys('/')).toEqual([]);
    expect(keys('/xyz')).toEqual(['command:/xyz']);
  });
  it('builds the command line of a completion', () => {
    const c: Completion = { context: 'command', base_word: 'jo', position_replace: 1, add_space: true, list: ['join'] };
    expect(completedCommand('/jo', c, 'join')).toBe('/join');
    const arg: Completion = { context: 'command_arg', base_word: '#r', position_replace: 6, add_space: true, list: ['#rust'] };
    expect(completedCommand('/join #r', arg, '#rust')).toBe('/join #rust');
  });
  it('keeps people apart per server', () => {
    const p: Person[] = paletteEntries('alice', opts()).flatMap((e) => (e.kind === 'person' ? [e.person] : []));
    expect(p.map((x) => x.target.server).sort()).toEqual(['libera', 'oftc']);
  });
});

describe('mentions (G16)', () => {
  const meta = (over: Partial<BufferMeta>): BufferMeta => ({ ...rust.meta, hidden: false, local_variables: {}, ...over });
  const chan = meta({ id: 1, kind: 'channel', server: 'libera', name: 'irc.libera.#rust', label: '#rust' });
  const query = meta({ id: 2, kind: 'private', server: 'libera', name: 'irc.libera.bob', label: 'bob' });
  const NOW = 10 * 86_400_000;
  const span = (text: string): LineView['message'] => [{ text }];
  const line = (id: number, date: number, text: string, over: Partial<LineView> = {}): LineView => ({
    id, y: -1, date, displayed: true, highlight: false, notify_level: 1, prefix: [], message: span(text), tags: [], nick: 'alice', self_msg: false, event: false, ...over,
  });
  const buffers = [
    { meta: chan, lines: [line(1, NOW - 5000, 'me: hi', { highlight: true }), line(2, NOW - 4000, 'plain'), line(3, NOW - 3000, 'me: own', { highlight: true, self_msg: true })] },
    { meta: query, lines: [line(7, NOW - 2 * 86_400_000, 'old private', { nick: 'bob' }), line(8, NOW - 1000, 'psst', { nick: 'bob' })] },
  ];
  const mention = (buffer: string, date: number, text: string): Mention => ({ profile: 'p', date, buffer, label: buffer.split('.').pop()!, line_id: 99, nick: 'carol', text });
  const history = [
    mention('irc.libera.#rust', NOW - 5000 + 400, 'me: hi'), // the loaded line again, seconds only (WeeChat's backlog)
    mention('irc.libera.#rust', NOW - 9 * 86_400_000, 'me: long ago'),
    mention('irc.oftc.#gone', NOW - 86_400_000, 'me: closed buffer'),
  ];
  const live = buffers.flatMap((b) => bufferMentions(b.meta, b.lines));
  const items = mentionItems(history, live, buffers.map((b) => b.meta), NOW);

  it('merges history and loaded lines, each line once, oldest first', () => {
    expect(items.map((i) => i.text)).toEqual(['me: long ago', 'me: closed buffer', 'me: hi', 'psst']);
    expect(items.find((i) => i.text === 'me: hi')).toMatchObject({ bufferId: 1, lineId: 1, private: false });
    expect(items.find((i) => i.text === 'me: long ago')).toMatchObject({ bufferId: 1, lineId: null, label: '#rust', server: 'libera' });
    expect(items.find((i) => i.text === 'me: closed buffer')?.bufferId).toBeNull();
    expect(items.find((i) => i.text === 'psst')?.private).toBe(true);
  });
  it('keeps highlights and private messages by others, displayed, not events', () => {
    expect(bufferMentions(chan, buffers[0].lines).map((i) => i.text)).toEqual(['me: hi']);
    expect(lineMention(chan, line(4, NOW, 'me: event', { highlight: true, event: true }))).toBeNull();
    expect(lineMention(chan, line(5, NOW, 'me: hidden', { highlight: true, displayed: false }))).toBeNull();
    // Private messages are kept whatever their age: mentionItems shows those of the last day.
    expect(bufferMentions(query, buffers[1].lines).map((i) => i.text)).toEqual(['old private', 'psst']);
  });
  it('counts mentions since the view was opened, not private messages', () => {
    expect(mentionsSince(items, 0)).toBe(3);
    expect(mentionsSince(items, NOW - 6000)).toBe(1);
    expect(mentionsSince(items, NOW)).toBe(0);
  });
  it('groups by buffer with the newest group last', () => {
    expect(mentionGroups(items).map((g) => [g.buffer, g.items.length])).toEqual([
      ['irc.oftc.#gone', 1],
      ['irc.libera.#rust', 2],
      ['irc.libera.bob', 1],
    ]);
  });
  it('finds a line by id, or by text and date for earlier sessions', () => {
    const lines = buffers[0].lines;
    expect(findLine(lines, { lineId: 1, date: NOW - 5000, text: 'x' })?.id).toBe(1);
    expect(findLine(lines, { lineId: null, date: NOW - 5000 + 400, text: 'me: hi' })?.id).toBe(1);
    expect(findLine(lines, { lineId: 42, date: NOW - 4000, text: 'plain' })?.id).toBe(2);
    expect(findLine(lines, { lineId: null, date: NOW - 4000, text: 'other' })).toBeUndefined();
  });
  it('offers Blether views in the palette from two characters on', () => {
    const o = { metas: [chan], counts: () => [0, 0, 0, 0] as [number, number, number, number], current: null, people: [], commands: [], actions: [{ key: 'mentions', label: 'Mentions' }] };
    expect(paletteEntries('men', o).map((e) => e.key)).toEqual(['action:mentions']);
    expect(paletteEntries('m', o).some((e) => e.kind === 'action')).toBe(false);
  });
  it('a buffer named like a palette action still comes first', () => {
    const core = meta({ id: 9, number: 1, plugin: 'core', kind: 'server', server: null, name: 'core.weechat', label: 'weechat' });
    const o = { metas: [core], counts: () => [0, 0, 0, 0] as [number, number, number, number], current: null, people: [], commands: [], actions: [{ key: 'filters', label: 'Reapply WeeChat filters' }] };
    expect(paletteEntries('weech', o).map((e) => e.key)).toEqual(['buffer:9', 'action:filters']);
    expect(paletteEntries('filters', o).map((e) => e.key)).toEqual(['action:filters']);
  });
});

describe('search (G15)', () => {
  it('marks the matches of a snippet, counting characters', () => {
    expect(snippetParts('🙂 rust and Rust', [[2, 6], [11, 15]])).toEqual([
      { text: '🙂 ', mark: false },
      { text: 'rust', mark: true },
      { text: ' and ', mark: false },
      { text: 'Rust', mark: true },
    ]);
    expect(snippetParts('abc', [])).toEqual([{ text: 'abc', mark: false }]);
    expect(snippetParts('abc', [[1, 9]])).toEqual([{ text: 'abc', mark: false }]);
  });
});

describe('IRC setup (G18)', () => {
  it('reads channels however they are typed', () => {
    expect(channelList('weechat, #rust  &local #Rust\n')).toEqual(['#weechat', '#rust', '&local']);
    expect(channelList('  ')).toEqual([]);
  });
  it('names networks as the backend does', () => {
    expect(networkName('irc.libera.chat')).toBe('libera');
    expect(networkName('IRC.OFTC.net')).toBe('oftc');
    expect(networkName('127.0.0.1')).toBe('net127');
    expect(networkName('')).toBe('net');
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

describe('text extras', () => {
  const colours = (t: string) => swatchSegments(t).filter((p) => p.colour).map((p) => p.colour);

  it('finds colour values for swatches', () => {
    expect(colours('red is #ff0000, translucent #FF000080 and rgb(0, 128, 255)')).toEqual(['#ff0000', '#FF000080', 'rgb(0, 128, 255)']);
    expect(colours('rgba(0,0,0,.5) hsl(120deg 50% 50%) hsla(120, 50%, 50%, 0.3) rgb(1 2 3 / 50%)')).toEqual([
      'rgba(0,0,0,.5)',
      'hsl(120deg 50% 50%)',
      'hsla(120, 50%, 50%, 0.3)',
      'rgb(1 2 3 / 50%)',
    ]);
    // Not: 3-digit, 7 digits, inside words, non-numeric arguments, channel-like.
    expect(colours('#abc #ff00001 a#ff0000 rgb(var(--x)) rgb(1,2) xrgb(1,2,3) #channel &ff0000')).toEqual([]);
    expect(swatchSegments('plain').map((p) => p.text)).toEqual(['plain']);
    expect(swatchSegments('').map((p) => p.text)).toEqual(['']);
    expect(swatchSegments('a #123456 b').map((p) => p.text).join('')).toBe('a #123456 b');
  });

  it('splits maths from text, across style boundaries', () => {
    const s = (text: string, extra: object = {}) => ({ text, ...extra });
    expect(mathSegments([s('x is \\(x^2\\) and $$\\sum_i i$$!')])).toEqual([
      { kind: 'spans', spans: [s('x is ')] },
      { kind: 'math', tex: 'x^2', display: false },
      { kind: 'spans', spans: [s(' and ')] },
      { kind: 'math', tex: '\\sum_i i', display: true },
      { kind: 'spans', spans: [s('!')] },
    ]);
    // Across a colour change: the formula takes the text of both spans.
    expect(mathSegments([s('a $$x', { fg: 'red' }), s('+1$$ b')])).toEqual([
      { kind: 'spans', spans: [s('a ', { fg: 'red' })] },
      { kind: 'math', tex: 'x+1', display: true },
      { kind: 'spans', spans: [s(' b')] },
    ]);
    // Untouched: prices, unclosed, empty, inside links.
    for (const text of ['costs $5 and $6', 'open $$x', 'empty $$ $$', 'a \\(b']) {
      const spans = [s(text)];
      expect(mathSegments(spans)).toEqual([{ kind: 'spans', spans }]);
    }
    const link = [s('https://x.org/$$a$$', { href: 'https://x.org/$$a$$' })];
    expect(mathSegments(link)).toEqual([{ kind: 'spans', spans: link }]);
  });

  it('links channels only in IRC buffers, when on', () => {
    const span = { text: '#weechat', channel: '#weechat' };
    expect(linkedChannel(span, { linkChannels: true, plugin: 'irc', server: 'ergo' })).toBe('#weechat');
    expect(linkedChannel(span, { linkChannels: false, plugin: 'irc', server: 'ergo' })).toBeNull();
    expect(linkedChannel(span, { linkChannels: true, plugin: 'core', server: null })).toBeNull();
    expect(linkedChannel(span, { linkChannels: true, plugin: 'irc', server: null })).toBeNull();
    expect(linkedChannel({ text: 'x' }, { linkChannels: true, plugin: 'irc', server: 'ergo' })).toBeNull();
  });
});

describe('pace', () => {
  const now = 1_800_000_000_000;
  const line = (minsAgo: number, over: Partial<LineView> = {}): LineView => ({
    id: minsAgo, y: 0, date: now - minsAgo * 60_000, displayed: true, highlight: false, notify_level: 1,
    prefix: [], message: [], tags: [], nick: 'kofi', self_msg: false, event: false, ...over,
  });

  it('counts the messages of the last hour, own lines and actions included', () => {
    const lines = [line(90), line(61), line(59), line(30, { self_msg: true }), line(1, { tags: ['irc_action'] })];
    expect(pace(lines, now, false)).toEqual({ count: 3, more: false });
  });

  it('skips events and lines without a nick', () => {
    const lines = [line(10, { event: true }), line(5, { nick: null }), line(2)];
    expect(pace(lines, now, false).count).toBe(1);
  });

  it('counts a line exactly one hour old', () => {
    expect(pace([line(60)], now, false).count).toBe(1);
  });

  it('says there may be more only when unloaded lines could fall inside the hour', () => {
    const recent = [line(50), line(20)];
    expect(pace(recent, now, true)).toEqual({ count: 2, more: true });
    expect(pace(recent, now, false).more).toBe(false);
    expect(pace([line(70), ...recent], now, true).more).toBe(false);
  });

  it('is 0 for an empty buffer', () => {
    expect(pace([], now, true)).toEqual({ count: 0, more: false });
  });
});

describe('keyLabel', () => {
  it('names WeeChat keys as people read them', () => {
    expect(keyLabel('meta-+')).toBe('Alt++');
    expect(keyLabel('meta--')).toBe('Alt+-');
    expect(keyLabel('ctrl-l')).toBe('Ctrl+L');
    expect(keyLabel('down')).toBe('↓');
    expect(keyLabel('shift-down')).toBe('Shift+↓');
    expect(keyLabel('meta-ctrl-x')).toBe('Ctrl+Alt+X');
    expect(keyLabel('f5')).toBe('F5');
    expect(keyLabel('meta-w,meta-up')).toBe('Alt+W Alt+↑');
    expect(keyLabel('meta-,')).toBe('Alt+,');
    expect(keyLabel('meta-space')).toBe('Alt+Space');
    expect(keyLabel('x')).toBe('x');
  });
});

describe('isOpenableUrl', () => {
  it('accepts the schemes linkify produces', () => {
    for (const url of [
      'https://example.org/a',
      'HTTP://example.org',
      'ftp://ftp.example.org/f',
      'ircs://irc.libera.chat/#a',
      'irc://irc.oftc.net/#b',
      'gemini://example.org/',
      'mailto:a@example.org',
    ])
      expect(isOpenableUrl(url), url).toBe(true);
  });
  it('refuses any other scheme, and a string without one', () => {
    for (const url of ['javascript:alert(1)', 'data:text/html,x', 'file:///etc/passwd', 'example.org', ' https://example.org'])
      expect(isOpenableUrl(url), url).toBe(false);
  });
  it('lowercases only the scheme, as the opener scope matches it', () => {
    expect(openableUrl('HTTPS://Example.org/A')).toBe('https://Example.org/A');
    expect(openableUrl('IRC://irc.oftc.net/#B')).toBe('irc://irc.oftc.net/#B');
    expect(openableUrl('MailTo:A@example.org')).toBe('mailto:A@example.org');
    expect(openableUrl('file:///etc/passwd')).toBeNull();
  });
});

describe('irc:// links', () => {
  const srv = (server: string, title: string): BufferMeta => ({ ...rust.meta, plugin: 'irc', kind: 'server', server, title: [{ text: title }] });
  const link = (host: string, port: number | null = null) => ({ tls: false, host, port, channels: ['#a'], nick: null });
  it('match a server by the address in its title, else by name', () => {
    const ergo = srv('ergo', 'IRC: 127.0.0.1/16667 (127.0.0.1)');
    expect(serverMatches(ergo, link('127.0.0.1'))).toBe(true);
    expect(serverMatches(ergo, link('127.0.0.1', 16667))).toBe(true);
    expect(serverMatches(ergo, link('127.0.0.1', 6697))).toBe(false);
    expect(serverMatches(ergo, link('irc.ergo.chat'))).toBe(false);
    const libera = srv('libera', '');
    expect(serverMatches(libera, link('irc.libera.chat'))).toBe(true);
    expect(serverMatches(libera, link('libera'))).toBe(true);
    expect(serverMatches(libera, link('irc.oftc.net'))).toBe(false);
  });
  it('label a link', () => {
    expect(linkLabel({ tls: true, host: '::1', port: 6697, channels: ['#a', '#b'], nick: null })).toBe('ircs://[::1]:6697/#a,#b');
  });
});

describe('announcement', () => {
  const rust = (session.final.buffers as unknown as BufferSnapshot[]).find((b) => b.meta.name === 'core.#rust')!;
  const msg = rust.lines.find((l) => !l.event && l.nick === 'alice' && !l.highlight)!;
  const join = rust.lines.find((l) => l.event)!;
  const mention = rust.lines.find((l) => l.highlight && !l.event)!;

  it('tells every message in the buffer shown, and mentions elsewhere', () => {
    expect(announcement(rust.meta, msg, true)).toBe(`alice: ${plain(msg.message)}`);
    expect(announcement(rust.meta, msg, false)).toBeNull();
    expect(announcement(rust.meta, mention, false)).toMatch(/^Mention in #rust from bob: /);
  });

  it('never tells joins, parts and quits, or lines of one\'s own', () => {
    expect(join).toBeTruthy();
    expect(announcement(rust.meta, join, true)).toBeNull();
    expect(announcement(rust.meta, { ...msg, self_msg: true }, true)).toBeNull();
    expect(announcement(rust.meta, { ...msg, displayed: false }, true)).toBeNull();
  });
});


describe('mentions of several connections', () => {
  const meta = (id: number, name: string): BufferMeta => ({ ...({} as BufferMeta), id, name, label: name.split('.').pop()!, server: 'libera', kind: 'channel' });
  it('keeps buffers of the same name apart, by connection', () => {
    const a = meta(1, 'irc.libera.#rust');
    const b = meta(2, 'irc.libera.#rust');
    const owner = { 1: 'one', 2: 'two' };
    const history: Mention[] = [
      { profile: 'one', date: 1000, buffer: 'irc.libera.#rust', label: '#rust', line_id: 1, nick: 'x', text: 'hi' },
      { profile: 'two', date: 1000, buffer: 'irc.libera.#rust', label: '#rust', line_id: 1, nick: 'x', text: 'hi' },
    ];
    // The first connection's line is loaded too: once, in its own buffer.
    const live = [{ buffer: 'irc.libera.#rust', label: '#rust', server: 'libera', bufferId: 1, date: 1000, lineId: 1, nick: 'x', text: 'hi', private: false }];
    const items = mentionItems(history, live, [a, b], 2000, owner);
    expect(items.map((it) => [it.profile, it.bufferId])).toEqual([
      ['one', 1],
      ['two', 2],
    ]);
    expect(mentionGroups(items).map((g) => [g.profile, g.items.length])).toEqual([
      ['one', 1],
      ['two', 1],
    ]);
  });
  it('shows the same row once, so the rows of a group have keys of their own', () => {
    const a = meta(1, 'irc.libera.#rust');
    const owner = { 1: 'one' };
    const kept: Mention = { profile: 'one', date: 5000, buffer: 'irc.libera.#rust', label: '#rust', line_id: 1, nick: 'x', text: 'old' };
    const row = { buffer: 'irc.libera.#rust', label: '#rust', server: 'libera', bufferId: 1, date: 9000, lineId: 7, nick: 'x', text: 'new', private: false };
    const items = mentionItems([kept, { ...kept }], [row, { ...row }], [a], 10_000, owner);
    expect(items.map((it) => it.text)).toEqual(['old', 'new']);
    // As MentionsView keys them.
    const keys = mentionGroups(items).flatMap((g) => g.items.map((it) => `${it.date}:${it.lineId}:${it.text}`));
    expect(new Set(keys).size).toBe(keys.length);
  });
});

describe('RecentMap', () => {
  it('keeps the latest entries set, a set again counting as the latest', () => {
    const m = new RecentMap<string, number>(2);
    m.set('a', 1).set('b', 2);
    m.set('a', 3);
    m.set('c', 4);
    expect([...m]).toEqual([
      ['a', 3],
      ['c', 4],
    ]);
  });
});

describe('dayLabel', () => {
  it('says Yesterday by the calendar, across a change to daylight saving time', () => {
    // Node's (vitest runs there): its time zone follows TZ when it changes.
    const env = (globalThis as unknown as { process: { env: Record<string, string | undefined> } }).process.env;
    const tz = env.TZ;
    env.TZ = 'Europe/Berlin';
    try {
      // 29 March 2026 has 23 hours there: half past midnight on the 30th, the 29th is yesterday.
      const now = new Date(2026, 2, 30, 0, 30).getTime();
      expect(dayLabel(new Date(2026, 2, 29, 12, 0).getTime(), now)).toBe('Yesterday');
      expect(dayLabel(new Date(2026, 2, 30, 0, 10).getTime(), now)).toBe('Today');
      expect(dayLabel(new Date(2026, 2, 28, 23, 0).getTime(), now)).not.toBe('Yesterday');
      // And after the 25 hours of 25 October.
      expect(dayLabel(new Date(2026, 9, 25, 0, 30).getTime(), new Date(2026, 9, 26, 0, 30).getTime())).toBe('Yesterday');
    } finally {
      if (tz === undefined) delete env.TZ;
      else env.TZ = tz;
    }
  });
});

describe('uniqueKeys', () => {
  it('tells apart items that would have the same key', () => {
    const rows = [{ date: 0, text: 'hi' }, { date: 0, text: 'hi' }, { date: 5, text: 'hi' }, { date: 0, text: 'hi' }];
    const keys = uniqueKeys(rows, (r) => `${r.date}:${r.text}`);
    expect(keys).toEqual(['0:hi', '0:hi#1', '5:hi', '0:hi#2']);
    expect(new Set(keys).size).toBe(rows.length);
  });
});

describe('linesAppended', () => {
  const ids = (...n: number[]) => n.map((id) => ({ id }));
  it('counts only lines after the last one, not older ones loaded in front', () => {
    expect(linesAppended(ids(1, 2, 3, 4), 3, 3)).toBe(1);
    // A page of older lines: more lines, none new.
    expect(linesAppended(ids(-2, -1, 1, 2, 3), 3, 3)).toBe(0);
    // Both at once.
    expect(linesAppended(ids(0, 1, 2, 3, 4, 5), 3, 3)).toBe(2);
  });
  it('falls back on the count when the last line is gone', () => {
    expect(linesAppended(ids(7, 8), 3, 1)).toBe(1);
    expect(linesAppended(ids(7, 8), null, 0)).toBe(2);
    expect(linesAppended([], 3, 3)).toBe(0);
  });
});
