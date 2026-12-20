// Shared WebDriver helpers for the e2e suites (tauri-driver + WebKitWebDriver), no dependencies.
import { execFileSync, spawn } from 'node:child_process';
import { createHmac } from 'node:crypto';
import { existsSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { createInterface } from 'node:readline';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

export const ROOT = resolve(dirname(fileURLToPath(import.meta.url)), '../..');
/**
 * The app under test: the release build from `cargo tauri build --no-bundle --features test-hooks` (cargo test and
 * clippy rebuild target/debug without the embedded UI), or e.g. a packaged AppImage via BLETHER_APP. Without the
 * test-hooks feature (any packaged build) BLETHER_MEDIA_ALLOW is ignored: media previews from the local test server
 * are refused, so app.e2e.mjs's preview steps fail there.
 */
export let APP = process.env.BLETHER_APP ?? join(ROOT, 'target/release/blether');
/** Test another program from the next startApp on (e.g. an AppImage after a build). */
export function setApp(path) {
  APP = path;
}
const DRIVER = 'http://127.0.0.1:4444';
const ELEMENT = 'element-6066-11e4-a52e-4f735466cecf'; // W3C web element identifier
export const KEY = { enter: '', tab: '', ctrl: '', escape: '', none: '' , up: '\uE013', down: '\uE015', shift: '\uE008' };

export const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

let shotsDir = '/tmp';
let passed = 0;
let sid = null;
let driver = null;

export function setShotsDir(dir) {
  shotsDir = dir;
  mkdirSync(dir, { recursive: true });
}

export async function step(name, fn) {
  const t = Date.now();
  try {
    await fn();
    passed++;
    console.log(`  ✓ ${name} (${Date.now() - t} ms)`);
  } catch (e) {
    console.log(`  ✗ ${name}\n    ${e.stack ?? e}`);
    if (e && typeof e === 'object') e.reported = true;
    await shot(`failure-${name.replace(/\W+/g, '-').slice(0, 40)}`).catch(() => {});
    const log = await js('return window.__e2eLog ?? null').catch(() => null);
    if (log?.length) console.log(`    recent UI input (oldest first):\n      ${log.slice(-25).join('\n      ')}`);
    throw e;
  }
}
export const passedCount = () => passed;

/** False with `BLETHER_E2E_NO_PLASMA=1` (CI): no Plasma session, so no notification server
 *  with actions and sounds, and no tray host. The steps that need one are skipped, by name. */
export const PLASMA = process.env.BLETHER_E2E_NO_PLASMA !== '1';
let skipped = 0;
/** A step left out: said in the log, and counted in the total. */
export function skipStep(name, why) {
  skipped++;
  console.log(`  – ${name} (skipped: ${why})`);
}
/** `n passed`, with the steps skipped if any. */
export const passedSummary = () => `${passed} passed${skipped ? `, ${skipped} skipped` : ''}`;

/** For a suite's top-level catch: the error, unless a failing step already printed it. */
export function reportFailure(e) {
  if (!e?.reported) console.log(`  ✗ ${e?.stack ?? e}`);
}

async function wd(method, path, body) {
  const res = await fetch(DRIVER + path, {
    method,
    headers: { 'content-type': 'application/json' },
    body: body === undefined ? undefined : JSON.stringify(body),
  });
  const json = await res.json();
  if (!res.ok) throw new Error(`${method} ${path}: ${JSON.stringify(json.value).slice(0, 400)}`);
  return json.value;
}

const s = (p) => `/session/${sid}${p}`;

/**
 * A private headless KWin (`kwin_wayland --virtual`) the app is displayed on, so tests do not
 * depend on the user's desktop: on a real session a new window may land on another virtual
 * desktop or behind a fullscreen window, where it gets no frames, and WebKit screenshots then
 * wait forever. KWin runs on its own D-Bus so it cannot touch the desktop KWin's bus names;
 * the app still uses the real session bus (notifications, tray, keyring).
 * `BLETHER_E2E_DISPLAY=host` uses the user's display instead.
 */
let compositor = null;
export function displayEnv() {
  if (process.env.BLETHER_E2E_DISPLAY === 'host') return {};
  const socket = `blether-e2e-${process.pid}`;
  if (!compositor) {
    // BLETHER_E2E_SCALE=2: a HiDPI screen (the same logical size), for sharp screenshots.
    // The virtual backend ignores --scale; the output's scale is set with kscreen-doctor below.
    // BLETHER_E2E_SCREEN=WxH: the screen's logical size (default 1280x860).
    const scale = Number(process.env.BLETHER_E2E_SCALE) || 1;
    const [sw, sh] = (process.env.BLETHER_E2E_SCREEN ?? '1280x860').split('x').map(Number);
    const size = ['--width', String(sw * scale), '--height', String(sh * scale)];
    compositor = spawn('dbus-run-session', ['--', 'kwin_wayland', '--virtual', '--no-lockscreen', '--socket', socket, ...size], {
      stdio: 'ignore',
      detached: true,
    });
    // Must not keep node alive: the suite's end (and the 'exit' handler below) stops it.
    compositor.unref();
    const stop = () => {
      try {
        process.kill(-compositor.pid, 'SIGTERM');
      } catch {
        /* already gone */
      }
    };
    process.on('exit', stop);
    for (const sig of ['SIGINT', 'SIGTERM']) process.on(sig, () => process.exit(130));
    const path = join(process.env.XDG_RUNTIME_DIR, socket);
    const end = Date.now() + 10000;
    while (!existsSync(path)) {
      if (Date.now() > end) throw new Error('headless kwin_wayland did not start (set BLETHER_E2E_DISPLAY=host to use your display)');
      Atomics.wait(new Int32Array(new SharedArrayBuffer(4)), 0, 0, 50);
    }
    if (scale !== 1)
      execFileSync('kscreen-doctor', [`output.1.scale.${scale}`], { env: { ...process.env, WAYLAND_DISPLAY: socket }, stdio: 'ignore', timeout: 10000 });
  }
  return { WAYLAND_DISPLAY: socket, DISPLAY: '', GDK_BACKEND: 'wayland' };
}

/** `XDG_DATA_HOME` beside a test's own `XDG_CONFIG_HOME` (none for suites using the real one). */
const dataHome = (env) => (env?.XDG_CONFIG_HOME && !env.XDG_DATA_HOME ? { XDG_DATA_HOME: `${env.XDG_CONFIG_HOME}-data` } : {});

/** The environment the app is started with (by tauri-driver, or by a test as a second launch). */
export const appEnv = (env = lastEnv) => ({ ...process.env, ...displayEnv(), BLETHER_INSTANCE: 'e2e', ...dataHome(env), ...env });

/** Start tauri-driver (if needed) and a new app session with the given environment and arguments. */
export async function startApp(env, args = []) {
  lastEnv = env;
  if (!driver) {
    // BLETHER_E2E_BUS=private: the app gets its own session bus, so a Blether already running
    // on this desktop (single instance, by bus name) does not take over the launch. Only for
    // suites that do not test notifications or the tray.
    const [cmd, args] =
      process.env.BLETHER_E2E_BUS === 'private'
        ? ['dbus-run-session', ['--', 'tauri-driver', '--port', '4444']]
        : ['tauri-driver', ['--port', '4444']];
    driver = spawn(cmd, args, {
      // BLETHER_INSTANCE: its own single-instance name, so a Blether already running on this
      // desktop does not take over the launch.
      // A test's own config directory gets its own data directory too (drafts.json), next to it.
      env: appEnv(env),
      // BLETHER_E2E_APP_LOG=1: the app's log (it writes to stdout) in the suite's output.
      stdio: ['ignore', process.env.BLETHER_E2E_APP_LOG ? 'inherit' : 'ignore', 'inherit'],
      detached: true,
    });
    await until('tauri-driver', () => fetch(`${DRIVER}/status`).then((r) => r.ok), 10000);
  }
  sid = (await wd('POST', '/session', { capabilities: { alwaysMatch: { 'tauri:options': { application: APP, args } } } })).sessionId;
  const href = await js('return location.href');
  if (href.startsWith('http://localhost')) {
    await stopApp();
    throw new Error(`${APP} loads the Vite dev server (${href}); build it with \`cargo tauri build --no-bundle --features test-hooks\``);
  }
  await js(RECORDER);
}

/**
 * Records keys, clicks and dialogs opening, printed when a step fails, so that UI state
 * nobody asked for (e.g. a dialog intercepting clicks) can be traced to its cause.
 */
const RECORDER = `
  if (window.__e2eLog) return;
  const log = (window.__e2eLog = []);
  const t0 = performance.now();
  const add = (s) => { log.push(((performance.now() - t0) / 1000).toFixed(2) + 's ' + s); if (log.length > 200) log.shift(); };
  const desc = (el) => el && el.closest ? (el.closest('[class]')?.className?.toString().slice(0, 60) || el.tagName) : String(el);
  addEventListener('keydown', (e) => add('keydown ' + JSON.stringify(e.key) + (e.key === 'Unidentified' ? ' (code ' + JSON.stringify(e.code) + ', keyCode ' + e.keyCode + ')' : '') + (e.shiftKey ? ' +shift' : '') + (e.ctrlKey ? ' +ctrl' : '') + (e.altKey ? ' +alt' : '')
    + (e.metaKey ? ' +meta' : '') + (e.isTrusted ? '' : ' (synthetic)') + ' on ' + desc(e.target)), true);
  addEventListener('click', (e) => add('click on ' + desc(e.target) + (e.button ? ' button ' + e.button : '') + (e.isTrusted ? '' : ' (synthetic)')), true);
  addEventListener('contextmenu', (e) => add('contextmenu on ' + desc(e.target) + ' button ' + e.button), true);
  new MutationObserver(() => {
    for (const d of document.querySelectorAll('[role=dialog],[role=alertdialog],[role=menu]')) {
      if (!d.__seen) { d.__seen = true; add('dialog opened: ' + d.getAttribute('aria-label')); }
    }
  }).observe(document.body, { childList: true, subtree: true });
`;

/** End the app session (the app exits) and stop tauri-driver. */
export async function stopApp() {
  if (sid) await wd('DELETE', `/session/${sid}`).catch(() => {});
  sid = null;
  // The whole group: with a private bus, tauri-driver runs under dbus-run-session.
  if (driver) {
    try {
      process.kill(-driver.pid, 'SIGTERM');
    } catch {
      driver.kill();
    }
  }
  driver = null;
  await sleep(500);
}

export const js = (script, ...args) => wd('POST', s('/execute/sync'), { script, args });
export async function find(css) {
  const ref = await wd('POST', s('/element'), { using: 'css selector', value: css });
  return ref[ELEMENT] ?? Object.values(ref)[0];
}
export const click = async (css) => wd('POST', s(`/element/${await find(css)}/click`), {});
/** A real right-click (WebDriver actions: pointer button 2) on an element. */
export async function rightClick(css) {
  const el = await find(css);
  await wd('POST', s('/actions'), {
    actions: [
      {
        type: 'pointer',
        id: 'mouse',
        parameters: { pointerType: 'mouse' },
        actions: [
          { type: 'pointerMove', origin: { [ELEMENT]: el }, x: 0, y: 0 },
          { type: 'pointerDown', button: 2 },
          { type: 'pointerUp', button: 2 },
        ],
      },
    ],
  });
  await wd('DELETE', s('/actions')).catch(() => {});
}
export const type = async (css, text) => wd('POST', s(`/element/${await find(css)}/value`), { text });
/** Press keys together (`KEY.shift, KEY.tab`) on whatever has the focus, as a keyboard does
 *  (KEY.none lets the modifiers go after). */
export async function press(...keys) {
  const ref = await wd('GET', s('/element/active'));
  const el = ref[ELEMENT] ?? Object.values(ref)[0];
  await wd('POST', s(`/element/${el}/value`), { text: keys.join('') + KEY.none });
}
export const clear = async (css) => wd('POST', s(`/element/${await find(css)}/clear`), {});
/** Resize the app window (WebDriver window rect); returns the page's inner size afterwards. */
export async function windowSize(width, height) {
  await wd('POST', s('/window/rect'), { width, height });
  await until(`window ${width}×${height}`, () => js('return innerWidth === arguments[0]', width), 5000).catch(() => {});
  await sleep(250);
  return js('return [innerWidth, innerHeight]');
}
export async function shot(name) {
  if (!sid) return;
  const png = await wd('GET', s('/screenshot'));
  writeFileSync(join(shotsDir, `${name}.png`), Buffer.from(png, 'base64'));
}

export async function until(desc, fn, timeout = 15000) {
  const end = Date.now() + timeout;
  let last;
  while (Date.now() < end) {
    try {
      last = await fn();
      if (last) return last;
    } catch (e) {
      last = e;
    }
    await sleep(150);
  }
  throw new Error(`timed out waiting for ${desc} (last: ${last})`);
}

export const text = (css) => js(`return [...document.querySelectorAll(arguments[0])].map(e => e.textContent.trim())`, css);
export const clickText = (css, t) =>
  js(
    `const el = [...document.querySelectorAll(arguments[0])].find(e => e.textContent.trim() === arguments[1]);
     if (!el) return false; el.click(); return true;`,
    css,
    t,
  );
/** JS expression for the sidebar button of a buffer, by full name (e.g. "irc.ergo.#blether"). */
export const sidebarItem = (name) => `document.querySelector('.sidebar .item[title=${JSON.stringify(name)}]')`;
/** Select a buffer with a real click (pointer events matter: they mark the window as in use). */
export const selectBuffer = (name) => click(`.sidebar .item[title=${JSON.stringify(name)}]`);
export const bufferTitle = () => js(`return document.querySelector('.main header h1')?.textContent.trim()`);
export const composerValue = () => js(`return document.querySelector('.composer textarea').value`);
export const clearComposer = () =>
  js(`const t = document.querySelector('.composer textarea'); t.value = ''; t.dispatchEvent(new Event('input')); t.focus();`);
export const statusText = async () => (await text('.sidebar .meta small'))[0] ?? '';

/** Type into the composer and press Enter. */
export async function send(textToSend) {
  await clearComposer();
  await type('.composer textarea', textToSend + KEY.enter);
}

/** Answer "Run /command?", asked before a dangerous command typed in the message box runs. */
export async function runAsked(command) {
  await until(`"Run ${command}?"`, () => js(`return document.querySelector('.dialog.confirm h2')?.textContent === arguments[0]`, `Run ${command}?`));
  await click('.dialog.confirm [data-confirm-ok]');
}

/** RFC 6238 TOTP code for a base32 secret (what an authenticator app shows). */
/** A TOTP code that stays current for a few seconds more: waits for the next one when the
 *  current one is about to change (WeeChat would get it after it changed, and refuse it). */
export async function freshTotp(secretB32) {
  const left = 30_000 - (Date.now() % 30_000);
  if (left < 5_000) await sleep(left + 200);
  return totp(secretB32);
}

export function totp(secretB32, at = Date.now()) {
  const alphabet = 'ABCDEFGHIJKLMNOPQRSTUVWXYZ234567';
  let bits = '';
  for (const c of secretB32.replace(/=+$/, '').toUpperCase()) bits += alphabet.indexOf(c).toString(2).padStart(5, '0');
  const key = Buffer.from(bits.match(/.{8}/g).map((b) => parseInt(b, 2)));
  const counter = Buffer.alloc(8);
  counter.writeBigUInt64BE(BigInt(Math.floor(at / 1000 / 30)));
  const h = createHmac('sha1', key).update(counter).digest();
  const off = h[19] & 0xf;
  return String((h.readUInt32BE(off) & 0x7fffffff) % 1_000_000).padStart(6, '0');
}

/**
 * A real weechat-headless (and optionally a private sshd) from weechat-testkit's `serve`
 * example. `ctl(line)` sends a control command (`command …`, `restart`, …).
 */
export async function serveWeechat(args = []) {
  const bin = join(ROOT, 'target/debug/examples/serve');
  const p = spawn(bin, args, { stdio: ['pipe', 'pipe', 'inherit'] });
  const rl = createInterface({ input: p.stdout });
  const lines = [];
  const waiters = [];
  rl.on('line', (l) => (waiters.length ? waiters.shift()(l) : lines.push(l)));
  const next = () => (lines.length ? Promise.resolve(lines.shift()) : new Promise((r) => waiters.push(r)));
  const info = JSON.parse(await next());
  info.ctl = async (line) => {
    p.stdin.write(line + '\n');
    const ack = await next();
    if (ack !== 'ok') throw new Error(`serve: ${ack}`);
  };
  /** GET a relay resource as JSON (e.g. `/api/hotlist`). */
  info.get = async (path) => {
    p.stdin.write(`get ${path}\n`);
    const ack = await next();
    if (!ack.startsWith('ok ')) throw new Error(`serve: ${ack}`);
    return JSON.parse(ack.slice(3));
  };
  info.stop = () => {
    p.stdin.end();
    return new Promise((r) => p.on('exit', r));
  };
  return info;
}

export function sh(cmd, args, opts = {}) {
  return execFileSync(cmd, args, { stdio: 'pipe', ...opts }).toString();
}

/**
 * The largest image of a StatusNotifierItem `IconPixmap` (busctl JSON data: [[w, h, bytes]],
 * ARGB32 in network byte order) as { width, height, px(x, y) → [r, g, b, a] }.
 */
export function sniPixmap(data) {
  const [width, height, bytes] = [...data].sort((a, b) => b[0] * b[1] - a[0] * a[1])[0];
  return {
    width,
    height,
    px: (x, y) => {
      const i = (y * width + x) * 4;
      return [bytes[i + 1], bytes[i + 2], bytes[i + 3], bytes[i]];
    },
  };
}

/**
 * A real Up1 server (podman) from the testkit's `up1` example: `{url, api_key, stop()}`, or
 * null when podman or the image is unavailable.
 */
/** A real IRC server (ergo in podman, `cargo build -p weechat-testkit --example ergo`):
 *  `{ port, stop }`, or null without podman. */
export async function serveErgo() {
  const p = spawn(join(ROOT, 'target/debug/examples/ergo'), [], { stdio: ['pipe', 'pipe', 'inherit'] });
  const line = await new Promise((r) => createInterface({ input: p.stdout }).once('line', r));
  const info = JSON.parse(line);
  if (!info) return null;
  info.stop = () => {
    p.stdin.end();
    return new Promise((r) => p.on('exit', r));
  };
  return info;
}

export async function serveUp1() {
  const p = spawn(join(ROOT, 'target/debug/examples/up1'), [], { stdio: ['pipe', 'pipe', 'inherit'] });
  const line = await new Promise((r) => createInterface({ input: p.stdout }).once('line', r));
  const info = JSON.parse(line);
  if (!info) return null;
  info.stop = () => {
    p.stdin.end();
    return new Promise((r) => p.on('exit', r));
  };
  return info;
}

/** The native window title (what the taskbar shows), through Tauri's window API. */
export const windowTitle = () => js(`return window.__TAURI_INTERNALS__.invoke('plugin:window|title', { label: 'main' })`);

const SETTINGS_BUTTON = '.sidebar header [title^="Settings"]';

/** Open the settings dialog with a real click on the sidebar button. */
export async function openSettings() {
  if (!(await js(`return !!document.querySelector('.dialog.settings')`))) await click(SETTINGS_BUTTON);
  await until('settings dialog', () => js(`return !!document.querySelector('.dialog.settings')`));
}

export async function closeSettings() {
  await js(`document.querySelector('.dialog.settings header .icon-btn')?.click()`);
  await until('settings closed', () => js(`return !document.querySelector('.dialog.settings')`));
}

/**
 * Turn a boolean preference on or off through the settings dialog (`data-setting` key, as in
 * Prefs), clicking its checkbox like a user, then wait until the backend saved it.
 */
export async function setPref(key, on, settingsFile) {
  await openSettings();
  const sections = await js(`return [...document.querySelectorAll('.dialog.settings nav [data-section-link]')].map((b) => b.dataset.sectionLink)`);
  let found = false;
  for (const section of sections) {
    await click(`.dialog.settings nav [data-section-link="${section}"]`);
    if (await until(`section ${section}`, () => js(`return document.querySelector('.dialog.settings .body').dataset.section === arguments[0]`, section)).then(() =>
      js(`return !!document.querySelector('.dialog.settings [data-setting="${key}"] input[type=checkbox]')`),
    )) {
      found = true;
      break;
    }
  }
  if (!found) throw new Error(`no setting ${key}`);
  const input = `.dialog.settings [data-setting="${key}"] input[type=checkbox]`;
  // Long sections scroll: bring the row into view first.
  await js(`document.querySelector(arguments[0]).scrollIntoView({ block: 'center' })`, input);
  if ((await js(`return document.querySelector(arguments[0]).checked`, input)) !== on) await click(input);
  if (settingsFile)
    await until(`${key} saved as ${on}`, () => JSON.parse(readFileSync(settingsFile, 'utf8')).prefs[key] === on);
  await closeSettings();
}

let lastEnv = {};
/** Quit the app and start it again with the same environment (and tauri-driver). */
export async function restartApp(env = lastEnv, args = []) {
  await stopApp();
  await startApp(env, args);
}

const notifyMonitors = [];
process.on('exit', () => {
  for (const m of notifyMonitors) m.kill();
});

/** Watch freedesktop notifications on the session bus (the real D-Bus path the app uses). */
export function watchNotifications() {
  const p = spawn('dbus-monitor', ['--session', "type='method_call',interface='org.freedesktop.Notifications',member='Notify'"], {
    stdio: ['ignore', 'pipe', 'ignore'],
  });
  let out = '';
  p.stdout.on('data', (d) => (out += d));
  notifyMonitors.push(p);
  return { output: () => out, stop: () => p.kill() };
}
