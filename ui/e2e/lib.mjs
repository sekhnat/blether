// Shared WebDriver helpers for the e2e suites (tauri-driver + WebKitWebDriver), no dependencies.
import { execFileSync, spawn } from 'node:child_process';
import { createHmac } from 'node:crypto';
import { inflateSync } from 'node:zlib';
import { mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { createInterface } from 'node:readline';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

export const ROOT = resolve(dirname(fileURLToPath(import.meta.url)), '../..');
/**
 * The app under test: the release build from `cargo tauri build --no-bundle` (cargo test and
 * clippy rebuild target/debug without the embedded UI), or e.g. a packaged AppImage via BLETHER_APP.
 */
export const APP = process.env.BLETHER_APP ?? join(ROOT, 'target/release/blether');
const DRIVER = 'http://127.0.0.1:4444';
const ELEMENT = 'element-6066-11e4-a07c-4f68b9b8f20e';
export const KEY = { enter: '', tab: '', ctrl: '', escape: '', none: '' };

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
    await shot(`failure-${name.replace(/\W+/g, '-').slice(0, 40)}`).catch(() => {});
    throw e;
  }
}
export const passedCount = () => passed;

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

/** Start tauri-driver (if needed) and a new app session with the given environment. */
export async function startApp(env) {
  if (!driver) {
    driver = spawn('tauri-driver', ['--port', '4444'], { env: { ...process.env, ...env }, stdio: ['ignore', 'ignore', 'inherit'] });
    await until('tauri-driver', () => fetch(`${DRIVER}/status`).then((r) => r.ok), 10000);
  }
  sid = (await wd('POST', '/session', { capabilities: { alwaysMatch: { 'tauri:options': { application: APP } } } })).sessionId;
  const href = await js('return location.href');
  if (href.startsWith('http://localhost')) {
    await stopApp();
    throw new Error(`${APP} loads the Vite dev server (${href}); build it with \`cargo tauri build --no-bundle\``);
  }
}

/** End the app session (the app exits) and stop tauri-driver. */
export async function stopApp() {
  if (sid) await wd('DELETE', `/session/${sid}`).catch(() => {});
  sid = null;
  driver?.kill();
  driver = null;
  await sleep(500);
}

export const js = (script, ...args) => wd('POST', s('/execute/sync'), { script, args });
export async function find(css) {
  const ref = await wd('POST', s('/element'), { using: 'css selector', value: css });
  return ref[ELEMENT] ?? Object.values(ref)[0];
}
export const click = async (css) => wd('POST', s(`/element/${await find(css)}/click`), {});
export const type = async (css, text) => wd('POST', s(`/element/${await find(css)}/value`), { text });
export const clear = async (css) => wd('POST', s(`/element/${await find(css)}/clear`), {});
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

/** RFC 6238 TOTP code for a base32 secret (what an authenticator app shows). */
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
  info.stop = () => {
    p.stdin.end();
    return new Promise((r) => p.on('exit', r));
  };
  return info;
}

export function sh(cmd, args, opts = {}) {
  return execFileSync(cmd, args, { stdio: 'pipe', ...opts }).toString();
}

/** Decode an 8-bit RGBA/RGB PNG (as written by the tray backend) to { width, height, px(x, y) }. */
export function readPng(path) {
  const buf = readFileSync(path);
  let pos = 8;
  let width = 0, height = 0, colorType = 0;
  const idat = [];
  while (pos < buf.length) {
    const len = buf.readUInt32BE(pos);
    const kind = buf.toString('ascii', pos + 4, pos + 8);
    const data = buf.subarray(pos + 8, pos + 8 + len);
    if (kind === 'IHDR') {
      width = data.readUInt32BE(0);
      height = data.readUInt32BE(4);
      if (data[8] !== 8) throw new Error('only 8-bit PNGs');
      colorType = data[9];
    } else if (kind === 'IDAT') idat.push(data);
    pos += 12 + len;
  }
  const bpp = colorType === 6 ? 4 : colorType === 2 ? 3 : (() => { throw new Error(`color type ${colorType}`); })();
  const raw = inflateSync(Buffer.concat(idat));
  const stride = width * bpp;
  const out = Buffer.alloc(height * stride);
  for (let y = 0; y < height; y++) {
    const f = raw[y * (stride + 1)];
    for (let x = 0; x < stride; x++) {
      const v = raw[y * (stride + 1) + 1 + x];
      const a = x >= bpp ? out[y * stride + x - bpp] : 0;
      const b = y > 0 ? out[(y - 1) * stride + x] : 0;
      const c = x >= bpp && y > 0 ? out[(y - 1) * stride + x - bpp] : 0;
      const p = a + b - c;
      const pr = Math.abs(p - a) <= Math.abs(p - b) && Math.abs(p - a) <= Math.abs(p - c) ? a : Math.abs(p - b) <= Math.abs(p - c) ? b : c;
      out[y * stride + x] = (v + [0, a, b, (a + b) >> 1, pr][f]) & 0xff;
    }
  }
  return { width, height, px: (x, y) => [...out.subarray(y * stride + x * bpp, y * stride + x * bpp + bpp)] };
}
