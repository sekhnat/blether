// The page's state, with the backend's commands answered here.
import { beforeEach, describe, expect, it, vi } from 'vitest';
import session from './fixtures/session.json';
import type { BufferSnapshot } from './types';

const calls: { cmd: string; args: unknown }[] = [];
let finishUpload: (link: string) => void = () => {};
let failUpload: (e: string) => void = () => {};
/** A command answered with this error once. */
const failing = new Map<string, string>();

vi.mock('@tauri-apps/api/core', () => ({
  Channel: class {},
  invoke: (cmd: string, args?: unknown) => {
    calls.push({ cmd, args });
    const fail = failing.get(cmd);
    if (fail !== undefined) {
      failing.delete(cmd);
      return Promise.reject(new Error(fail));
    }
    if (cmd === 'drafts') return Promise.resolve({});
    if (cmd === 'mentions' || cmd === 'saved_lines') return Promise.resolve([]);
    if (cmd === 'upload_start')
      return new Promise((resolve, reject) => {
        finishUpload = (link) => resolve({ link, ident: 'x' });
        failUpload = reject;
      });
    return Promise.resolve(null);
  },
}));

const { app } = await import('./app.svelte');

const [a, b] = (session.final.buffers as unknown as BufferSnapshot[]).slice(0, 2);
const buffer = (s: BufferSnapshot) => ({ meta: s.meta, lines: [], nicklist: [], hotlist: s.hotlist, hasMore: false });

describe('an upload', () => {
  beforeEach(() => {
    calls.length = 0;
    app.store = { order: [a.meta.id, b.meta.id], buffers: { [a.meta.id]: buffer(a), [b.meta.id]: buffer(b) } } as never;
    app.owner = { [a.meta.id]: 'p', [b.meta.id]: 'p' };
    app.current = a.meta.id;
    app.split = null;
    app.insertRequest = null;
    app.upload = { file: { id: 'f1', name: 'cat.png', size: 1, mime: 'image/png', preview: null }, busy: false, error: null };
  });

  it('cancelled while uploading, it stops there: no sheet comes back, no link is sent', async () => {
    app.settings = { ...app.settings, prefs: { ...app.settings.prefs, upload_auto_send: true } };
    const done = app.confirmUpload();
    expect(app.upload?.busy).toBe(true);
    app.cancelUpload();
    expect(calls.some((c) => c.cmd === 'upload_cancel')).toBe(true);
    failUpload('the upload was cancelled');
    await done;
    expect(app.upload).toBeNull();
    // Finished just before the cancel reached it: its link is not sent either.
    app.upload = { file: { id: 'f2', name: 'dog.png', size: 1, mime: 'image/png', preview: null }, busy: false, error: null };
    const second = app.confirmUpload();
    app.cancelUpload();
    finishUpload('https://up/dog');
    await second;
    expect(app.upload).toBeNull();
    expect(calls.filter((c) => c.cmd === 'send_input')).toEqual([]);
  });

  it("sends its link to the buffer it was made in, though another was opened meanwhile", async () => {
    app.settings = { ...app.settings, prefs: { ...app.settings.prefs, upload_auto_send: true } };
    const done = app.confirmUpload();
    app.current = b.meta.id;
    finishUpload('https://up/cat');
    await done;
    expect(calls.filter((c) => c.cmd === 'send_input').map((c) => c.args)).toEqual([{ bufferId: a.meta.id, text: 'https://up/cat' }]);
  });

  it("puts its link in that buffer's draft, not in the composer open now", async () => {
    app.settings = { ...app.settings, prefs: { ...app.settings.prefs, upload_auto_send: false } };
    const done = app.confirmUpload();
    app.current = b.meta.id;
    finishUpload('https://up/cat');
    await done;
    expect(app.insertRequest).toBeNull();
    expect(app.draft(a.meta)).toBe('https://up/cat ');
  });

  it('is inserted in the composer when its buffer is still shown', async () => {
    app.settings = { ...app.settings, prefs: { ...app.settings.prefs, upload_auto_send: false } };
    const done = app.confirmUpload();
    finishUpload('https://up/cat');
    await done;
    expect(app.insertRequest).toEqual({ bufferId: a.meta.id, text: 'https://up/cat', raw: true });
  });
});

describe('two connections', () => {
  const page = app as unknown as { onEvent(e: unknown): void; readMarkers: Map<number, number> };
  const status = (profileId: string) => ({ state: 'connected', profile_id: profileId, latency_ms: null, message: null, offline_history: false, problem: null });
  const closed = { state: 'idle', profile_id: null, latency_ms: null, message: null, offline_history: false, problem: null };
  const snap = (id: number, name: string) => ({ ...a, meta: { ...a.meta, id, name, kind: 'channel' as const } });
  const open = (profileId: string, ...buffers: ReturnType<typeof snap>[]) => {
    page.onEvent({ kind: 'status', profile_id: profileId, status: status(profileId) });
    page.onEvent({ kind: 'deltas', profile_id: profileId, deltas: [{ type: 'reset', buffers, version: null }] });
  };
  const close = (profileId: string) => page.onEvent({ kind: 'status', profile_id: profileId, status: closed });

  beforeEach(() => {
    calls.length = 0;
    for (const c of [...app.conns]) close(c.profileId);
    app.current = null;
    app.split = null;
    open('p1', snap(101, 'irc.libera.#one'), snap(102, 'irc.libera.#two'));
    open('p2', snap(201, 'irc.oftc.#three'));
  });

  it('shows a channel joined when it opens in the connection it was joined in, not another', async () => {
    await app.joinChannel('p1', 'libera', '#new');
    const opened = (profileId: string, id: number) =>
      page.onEvent({ kind: 'deltas', profile_id: profileId, deltas: [{ type: 'buffer_opened', buffer: snap(id, 'irc.libera.#new') }] });
    app.select(201);
    opened('p2', 202);
    expect(app.current).toBe(201);
    opened('p1', 103);
    expect(app.current).toBe(103);
  });

  it('shows again, when its connection is back, the buffer read when it went, though another went after', () => {
    app.select(102);
    close('p1');
    // Reading the other connection's buffer, which goes too.
    app.select(201);
    close('p2');
    open('p1', snap(101, 'irc.libera.#one'), snap(102, 'irc.libera.#two'));
    expect(app.current).toBe(102);
    // The latest read when connections went.
    open('p2', snap(201, 'irc.oftc.#three'));
    expect(app.current).toBe(201);
  });

  it('puts a pin back when it cannot be saved', async () => {
    const before = app.settings.pins.p1;
    failing.set('set_pins', 'disk full');
    await expect(app.setPinned(app.store.buffers[101].meta, true)).rejects.toThrow('disk full');
    expect(app.settings.pins.p1).toEqual(before);
    await app.setPinned(app.store.buffers[101].meta, true);
    expect(app.settings.pins.p1).toEqual(['irc.libera.#one']);
  });

  it('leaves the buffer shown as it is when the one asked for is gone', () => {
    app.select(101);
    page.readMarkers.delete(101);
    app.select(999);
    expect(app.current).toBe(101);
    expect(page.readMarkers.has(101)).toBe(false);
  });
});
