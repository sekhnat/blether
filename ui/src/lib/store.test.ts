// The TS reducer must reproduce the Rust model's state from the delta stream recorded
// against a real weechat-headless (see crates/weechat-model/examples/record_ui_fixture.rs).
import { describe, expect, it } from 'vitest';
import session from './fixtures/session.json';
import { bufferMentions, mentionItems } from './format';
import { applyDelta, applyDeltas, emptyStore } from './store';
import type { BufferMeta, BufferSnapshot, Delta, LineView } from './types';

const deltas = session.deltas as unknown as Delta[];
const final = session.final as unknown as { order: number[]; buffers: BufferSnapshot[] };

describe('applyDelta on a recorded session', () => {
  const store = deltas.reduce(applyDelta, emptyStore());

  it('ends with the same buffers, in the same order, as the Rust model', () => {
    expect(store.order).toEqual(final.order);
    expect(Object.keys(store.buffers).map(Number).sort()).toEqual([...final.order].sort());
  });

  it('has identical metadata, lines, nicklists and hotlists per buffer', () => {
    for (const snap of final.buffers) {
      const b = store.buffers[snap.meta.id];
      expect(b.meta).toEqual(snap.meta);
      expect(b.lines).toEqual(snap.lines);
      expect(b.nicklist).toEqual(snap.nicklist);
      expect(b.hotlist).toEqual(snap.hotlist);
      expect(b.hasMore).toBe(snap.has_more);
    }
  });

  it('never mutates previous states (Svelte $state.raw relies on new references)', () => {
    let s = emptyStore();
    for (const d of deltas) {
      const before = JSON.stringify(s);
      const next = applyDelta(s, d);
      expect(JSON.stringify(s)).toBe(before);
      s = next;
    }
  });

  it('applies a batch as applying its deltas one by one', () => {
    const batch = deltas.slice(0, 10);
    expect(applyDeltas(emptyStore(), batch)).toEqual(batch.reduce(applyDelta, emptyStore()));
    expect(applyDeltas(emptyStore(), deltas)).toEqual(deltas.reduce(applyDelta, emptyStore()));
  });

  it('ignores deltas for unknown buffers', () => {
    const s = deltas.reduce(applyDelta, emptyStore());
    expect(applyDelta(s, { type: 'lines_cleared', buffer_id: 42 })).toBe(s);
    expect(applyDelta(s, { type: 'buffer_closed', buffer_id: 42 })).toBe(s);
  });

  it('replaces a buffer synced without lines when it is loaded, in place', () => {
    const rust = final.buffers.find((b) => b.meta.name === 'core.#rust')!;
    const s = deltas.reduce(applyDelta, emptyStore());
    const bare = applyDelta(s, {
      type: 'buffer_loaded',
      buffer: { ...rust, lines: [], nicklist: { groups: [], nicks: [] }, loaded: false },
    });
    expect(bare.buffers[rust.meta.id].loaded).toBe(false);
    const loaded = applyDelta(bare, { type: 'buffer_loaded', buffer: { ...rust, loaded: true } });
    expect(loaded.buffers[rust.meta.id]).toMatchObject({ loaded: true, lines: rust.lines, nicklist: rust.nicklist });
    expect(loaded.order).toEqual(s.order);
    expect(applyDelta(s, { type: 'buffer_loaded', buffer: { ...rust, meta: { ...rust.meta, id: 42 } } })).toBe(s);
  });

  it('dedupes prepended history by line id', () => {
    const rust = final.buffers.find((b) => b.meta.name === 'core.#rust')!;
    const s = deltas.reduce(applyDelta, emptyStore());
    const all = rust.lines;
    const trimmed = applyDelta(s, { type: 'lines_trimmed', buffer_id: rust.meta.id, before_id: all[3].id });
    expect(trimmed.buffers[rust.meta.id].lines).toEqual(all.slice(3));
    const back = applyDelta(trimmed, { type: 'lines_prepended', buffer_id: rust.meta.id, lines: all, has_more: false });
    expect(back.buffers[rust.meta.id].lines).toEqual(all);
  });
});

describe('mentions kept by the reducer', () => {
  it('equal what scanning the final buffers finds', () => {
    const store = deltas.reduce(applyDelta, emptyStore());
    const metas = final.buffers.map((b) => b.meta);
    const scanned = final.buffers.flatMap((b) => bufferMentions(b.meta, b.lines));
    expect(scanned.length).toBeGreaterThan(0);
    const now = Date.now();
    expect(mentionItems([], Object.values(store.mentions).flat(), metas, now)).toEqual(mentionItems([], scanned, metas, now));
  });

  it('follow lines added and cleared', () => {
    const base = deltas.reduce(applyDelta, emptyStore());
    const [a, b] = base.order.map((id) => base.buffers[id].meta as BufferMeta);
    const hl = (id: number, text: string): LineView => ({
      id, y: -1, date: 1, displayed: true, highlight: true, notify_level: 3, prefix: [], message: [{ text }], tags: ['irc_privmsg'], nick: 'zed', self_msg: false, event: false,
    });
    let store = applyDeltas(base, [
      { type: 'lines_cleared', buffer_id: a.id },
      { type: 'lines_cleared', buffer_id: b.id },
      { type: 'line_added', buffer_id: a.id, line: hl(9001, 'me: in a') },
      { type: 'line_added', buffer_id: b.id, line: hl(9002, 'me: in b') },
    ]);
    const texts = (s: typeof store) => Object.values(s.mentions).flat().map((m) => m.text).sort();
    expect(texts(store)).toEqual(['me: in a', 'me: in b']);
    store = applyDelta(store, { type: 'lines_cleared', buffer_id: a.id });
    expect(texts(store)).toEqual(['me: in b']);
    store = applyDelta(store, { type: 'buffer_closed', buffer_id: b.id });
    expect(texts(store)).toEqual([]);
  });
});
