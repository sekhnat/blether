// The page's state, with the backend's commands answered here.
import { beforeEach, describe, expect, it, vi } from 'vitest';
import session from './fixtures/session.json';
import type { BufferSnapshot } from './types';

const calls: { cmd: string; args: unknown }[] = [];
let finishUpload: (link: string) => void = () => {};
let failUpload: (e: string) => void = () => {};

vi.mock('@tauri-apps/api/core', () => ({
  Channel: class {},
  invoke: (cmd: string, args?: unknown) => {
    calls.push({ cmd, args });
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
