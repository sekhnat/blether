// Managing the rest of a connected WeeChat from Settings and the buffer menus, against a real
// WeeChat (weechat-testkit `serve`) and a real IRC server (ergo, podman): filters, ignores,
// channel settings, sign-in tools, aliases, triggers, plugins, secured data, the relay, proxies,
// WeeChat's files and logs.
//
//   cargo build -p weechat-testkit --example serve --example ergo && cargo tauri build --no-bundle
//   node ui/e2e/manage.e2e.mjs [screenshot-dir]
import { readFileSync, mkdtempSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import {
  click,
  closeSettings,
  js,
  openSettings,
  passedCount,
  reportFailure,
  serveErgo,
  serveWeechat,
  setShotsDir,
  shot,
  sidebarItem,
  startApp,
  statusText,
  step,
  stopApp,
  type,
  until,
} from './lib.mjs';

const SHOTS = resolve(process.argv[2] ?? join(tmpdir(), 'blether-e2e'));
setShotsDir(SHOTS);
const config = mkdtempSync(join(tmpdir(), 'blether-e2e-config-'));

/** Set an input's value as typing would (Svelte listens to `input`), then `change` if asked. */
const setValue = (css, value, change = false) =>
  js(
    `const i = document.querySelector(arguments[0]); i.value = arguments[1]; i.dispatchEvent(new Event('input', { bubbles: true }));
     if (arguments[2]) i.dispatchEvent(new Event('change', { bubbles: true }));`,
    css,
    value,
    change,
  );
const exists = (css) => js(`return !!document.querySelector(arguments[0])`, css);
const textOf = (css) => js(`return document.querySelector(arguments[0])?.textContent.trim() ?? null`, css);
const count = (css) => js(`return document.querySelectorAll(arguments[0]).length`, css);
const checked = (css) => js(`return !!document.querySelector(arguments[0])?.checked`, css);
/** Click once the control is there and enabled (sections disable theirs while WeeChat answers). */
async function press(css) {
  await until(`${css} enabled`, () => js(`const e = document.querySelector(arguments[0]); return !!e && !e.disabled`, css), 15000);
  await click(css);
}

async function section(name) {
  await openSettings();
  await click(`.dialog.settings nav [data-section-link="${name}"]`);
  await until(`section ${name}`, () => js(`return document.querySelector('.dialog.settings .body')?.dataset.section === arguments[0]`, name));
}

/** Confirm the dialog that asks first. */
async function confirm() {
  await until('asked', () => exists('.dialog.confirm [data-confirm-ok]'));
  await click('.dialog.confirm [data-confirm-ok]');
}

let ERGO = null;
let P = null;
try {
  console.log(`Blether WeeChat management e2e (filters, ignores, channels…) — screenshots in ${SHOTS}`);
  ERGO = await serveErgo();
  if (!ERGO) throw new Error('no IRC server (podman and the ergo image are needed)');
  P = await serveWeechat();
  const conf = (file) => readFileSync(join(P.dir, file), 'utf8');
  await startApp({ XDG_CONFIG_HOME: config, BLETHER_SECRETS: 'file' });

  await step('connects to the relay', async () => {
    await until('connect form', () => exists('.kinds'));
    await type('input[placeholder="https://chat.example.org:9001"]', P.url);
    await type('.form input[type="password"]', P.password);
    await click('.form button.primary');
    await until('connected', async () => (await statusText()).startsWith('Connected'), 20000);
  });

  await step('Filters: a preset added, one added by hand, edited, switched off, filtering off, deleted', async () => {
    await section('Filters');
    await until('none', () => exists('[data-filters-none]'), 10000);
    await click('[data-filter-preset="irc_smart"] button');
    await until('preset added', () => exists('[data-filter="irc_smart"]'), 10000);
    await press('[data-filter-add]');
    await setValue('[data-filter-name]', 'bots');
    await setValue('[data-filter-buffers]', 'irc.ergo.#a, irc.ergo.#b');
    await setValue('[data-filter-regex]', '^bot\\t');
    await click('[data-filter-save]');
    await until('added', () => exists('[data-filter="bots"]'), 10000);
    const text = await textOf('[data-filter="bots"] small');
    if (!text.includes('matching ^bot\\t') || !text.includes('irc.ergo.#a, irc.ergo.#b')) throw new Error(text);
    await until('saved', () => conf('weechat.conf').includes('bots = on;irc.ergo.#a,irc.ergo.#b;*;^bot\\t'), 10000);
    await shot('60-filters');

    await press('[data-filter="bots"] [data-filter-edit]');
    await until('form filled in', async () => (await js(`return document.querySelector('[data-filter-name]').value`)) === 'bots');
    await setValue('[data-filter-name]', 'robots');
    await setValue('[data-filter-tags]', 'irc_privmsg');
    await click('[data-filter-save]');
    await until('renamed', async () => (await exists('[data-filter="robots"]')) && !(await exists('[data-filter="bots"]')), 10000);

    await press('[data-filter="robots"] [data-filter-switch]');
    await until('switched off', async () => !(await checked('[data-filter="robots"] [data-filter-switch]')), 10000);
    await until('saved off', () => conf('weechat.conf').includes('robots = off;'), 10000);
    await press('[data-filtering-switch]');
    await until('filtering off', async () => (await textOf('[data-filtering] small')).startsWith('Off'), 10000);
    await press('[data-filtering-switch]');
    await until('filtering on', async () => !(await textOf('[data-filtering] small')).startsWith('Off'), 10000);

    await press('[data-filter="robots"] [data-filter-delete]');
    await confirm();
    await until('deleted', async () => !(await exists('[data-filter="robots"]')), 10000);
    if ((await count('[data-filter]')) !== 1) throw new Error('one filter left');
  });

  await step('an IRC network on ergo, with a channel', async () => {
    await P.ctl(`command /server add ergo 127.0.0.1/${ERGO.port} -notls -nicks=mgr -autojoin=#manage`);
    await P.ctl('command /connect ergo');
    await until('channel joined', () => js(`return !!${sidebarItem('irc.ergo.#manage')}`), 30000);
  });

  await step('Ignores: added everywhere and on a network, listed in words, one deleted', async () => {
    await section('Ignores');
    await until('none', () => exists('[data-ignores-none]'), 10000);
    await setValue('[data-ignore-mask]', 'troll');
    await press('[data-ignore-add]');
    await until('troll', () => exists('[data-ignore="troll"]'), 10000);
    await setValue('[data-ignore-mask]', '*!*@spam.example');
    await setValue('[data-ignore-server]', 'ergo', true);
    await until('channel field', () => exists('[data-ignore-channel]'));
    await setValue('[data-ignore-channel]', '#manage');
    await press('[data-ignore-add]');
    await until('mask', () => exists('[data-ignore="*!*@spam.example"]'), 10000);
    const t = await textOf('[data-ignore="*!*@spam.example"] small');
    if (t !== 'in #manage on ergo') throw new Error(t);
    if ((await textOf('[data-ignore="troll"] small')) !== 'everywhere') throw new Error('troll everywhere');
    await until('saved', () => conf('irc.conf').includes('spam'), 10000);
    await shot('61-ignores');
    await press('[data-ignore="troll"] [data-ignore-delete]');
    await confirm();
    await until('deleted', async () => !(await exists('[data-ignore="troll"]')), 10000);
    if ((await count('[data-ignore]')) !== 1) throw new Error('one ignore left');
  });

  await closeSettings();
  console.log(`\n${passedCount()} passed`);
} catch (e) {
  reportFailure(e);
  console.log(`\n${passedCount()} passed, 1 failed`);
  process.exitCode = 1;
} finally {
  await stopApp();
  await P?.stop?.();
  await ERGO?.stop();
}
