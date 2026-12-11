// Helpers for driving Blether on an Android emulator or phone, no dependencies: adb for the
// device, and the WebView's DevTools protocol (debug builds) for the page, the way
// WebDriver drives the desktop app in lib.mjs (tauri-driver does not support mobile).
import { execFileSync } from 'node:child_process';
import { mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';

export const PACKAGE = 'io.github.sekhnat.Blether';
const ACTIVITY = `${PACKAGE}/.MainActivity`;
/** The host's loopback as the emulator sees it. */
export const HOST = '10.0.2.2';

export const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

/** Run adb (on ANDROID_SERIAL's device if set); returns stdout. */
export function adb(...args) {
  for (let attempt = 1; ; attempt++) {
    try {
      return execFileSync('adb', args, { encoding: 'utf8', stdio: ['ignore', 'pipe', 'pipe'] });
    } catch (e) {
      // An emulator under load drops off adb for a moment now and then.
      if (attempt >= 5 || !/device offline|no devices\/emulators found/.test(String(e.stderr))) throw e;
      Atomics.wait(new Int32Array(new SharedArrayBuffer(4)), 0, 0, 1000);
    }
  }
}

export function install(apk) {
  adb('install', '-r', '-t', apk);
}

/** Start the app from scratch (data kept unless `clear`), as the home screen does (its task
 *  is then a launcher task, which Android's own Back moves to the background). */
export function launch({ clear = false } = {}) {
  adb('shell', 'am', 'force-stop', PACKAGE);
  if (clear) adb('shell', 'pm', 'clear', PACKAGE);
  adb('shell', 'am', 'start', '-W', '-a', 'android.intent.action.MAIN', '-c', 'android.intent.category.LAUNCHER', '-n', ACTIVITY);
}

export function pid() {
  return adb('shell', 'pidof', PACKAGE).trim();
}

/** Press a key (KEYCODE_BACK = 4, KEYCODE_HOME = 3, …). */
export function key(code) {
  adb('shell', 'input', 'keyevent', String(code));
}

/** Touch input, in screen pixels. */
export function tap(x, y) {
  adb('shell', 'input', 'tap', String(Math.round(x)), String(Math.round(y)));
}
export function swipe(x1, y1, x2, y2, ms = 250) {
  adb('shell', 'input', 'swipe', ...[x1, y1, x2, y2].map((v) => String(Math.round(v))), String(ms));
}
/** A long press: a swipe that does not move. */
export function longPress(x, y, ms = 800) {
  swipe(x, y, x, y, ms);
}

let shotsDir = '/tmp';
export function setShotsDir(dir) {
  shotsDir = dir;
  mkdirSync(dir, { recursive: true });
}
/** A screenshot of the device (PNG), for the report. */
export function shot(name) {
  const png = execFileSync('adb', ['exec-out', 'screencap', '-p'], { maxBuffer: 64 * 1024 * 1024 });
  const file = join(shotsDir, `${name}.png`);
  writeFileSync(file, png);
  return file;
}

/** A DevTools session with the app's WebView. */
export class Page {
  #ws;
  #id = 0;
  #pending = new Map();
  /** Device pixels per CSS pixel, to turn element rectangles into touch coordinates. */
  dpr = 1;
  /** Where the WebView starts on the screen (status bar above it), in device pixels. */
  top = 0;

  static async connect({ port = 9229, timeout = 30000 } = {}) {
    const until = Date.now() + timeout;
    let last;
    while (Date.now() < until) {
      try {
        const p = pid();
        if (p) {
          adb('forward', `tcp:${port}`, `localabstract:webview_devtools_remote_${p}`);
          const targets = await (await fetch(`http://127.0.0.1:${port}/json`)).json();
          const page = targets.find((t) => t.type === 'page' && t.webSocketDebuggerUrl);
          if (page) {
            const p = new Page();
            await p.#open(page.webSocketDebuggerUrl);
            return p;
          }
        }
      } catch (e) {
        last = e;
      }
      await sleep(500);
    }
    throw new Error(`no DevTools page for ${PACKAGE}: ${last ?? 'app not running'}`);
  }

  async #open(url) {
    this.#ws = new WebSocket(url);
    await new Promise((ok, fail) => {
      this.#ws.onopen = ok;
      this.#ws.onerror = () => fail(new Error(`cannot open ${url}`));
    });
    // The app gone (crashed, killed): fail what waits on it instead of hanging.
    this.#ws.onclose = () => {
      for (const p of this.#pending.values()) p.fail(new Error('the WebView went away (app closed or crashed)'));
      this.#pending.clear();
    };
    this.#ws.onmessage = (m) => {
      const msg = JSON.parse(m.data);
      const p = this.#pending.get(msg.id);
      if (!p) return;
      this.#pending.delete(msg.id);
      if (msg.error) p.fail(new Error(msg.error.message));
      else p.ok(msg.result);
    };
  }

  send(method, params = {}, timeout = 20000) {
    const id = ++this.#id;
    if (this.#ws.readyState !== WebSocket.OPEN) return Promise.reject(new Error('the WebView went away (app closed or crashed)'));
    this.#ws.send(JSON.stringify({ id, method, params }));
    return new Promise((ok, fail) => {
      const timer = setTimeout(() => {
        this.#pending.delete(id);
        fail(new Error(`no answer to ${method} in ${timeout} ms`));
      }, timeout);
      this.#pending.set(id, { ok: (v) => (clearTimeout(timer), ok(v)), fail: (e) => (clearTimeout(timer), fail(e)) });
    });
  }

  /** Evaluate an expression (awaited if it is a promise) and return its value. */
  async js(expression) {
    const r = await this.send('Runtime.evaluate', { expression, awaitPromise: true, returnByValue: true });
    if (r.exceptionDetails) throw new Error(`${r.exceptionDetails.exception?.description ?? r.exceptionDetails.text}\n  in: ${expression}`);
    return r.result.value;
  }

  /** Wait until the expression is truthy; returns its value. */
  async until(expression, { timeout = 15000, what = expression } = {}) {
    const end = Date.now() + timeout;
    let v;
    while (Date.now() < end) {
      v = await this.js(expression).catch(() => undefined);
      if (v) return v;
      await sleep(200);
    }
    throw new Error(`timed out waiting for ${what}`);
  }

  /** Measure the WebView's place on the screen (call after the page has loaded). */
  async measure() {
    const { dpr, inner } = await this.js('({ dpr: devicePixelRatio, inner: innerHeight })');
    this.dpr = dpr;
    const size = adb('shell', 'wm', 'size').match(/(\d+)x(\d+)\s*$/m);
    const screenH = size ? +size[2] : 0;
    // The WebView ends above the navigation bar or keyboard; assume it starts below the
    // status bar, whose height is what is left (good enough for touch targets).
    this.top = Math.max(0, screenH - inner * dpr - this.navBar());
    return this;
  }

  navBar() {
    const m = adb('shell', 'dumpsys', 'window', 'displays').match(/navigationBar[^\n]*?frame=\[\d+,(\d+)\]\[\d+,(\d+)\]/);
    return m ? +m[2] - +m[1] : 0;
  }

  /** The screen point at the centre of the first element matching `selector`. */
  async point(selector) {
    const r = await this.js(`(() => { const e = document.querySelector(${JSON.stringify(selector)}); if (!e) return null;
      e.scrollIntoView({ block: 'nearest' }); const r = e.getBoundingClientRect(); return { x: r.x + r.width / 2, y: r.y + r.height / 2 }; })()`);
    if (!r) throw new Error(`no element ${selector}`);
    return { x: r.x * this.dpr, y: this.top + r.y * this.dpr };
  }

  async tap(selector) {
    const p = await this.point(selector);
    tap(p.x, p.y);
  }

  async longPress(selector, ms) {
    const p = await this.point(selector);
    longPress(p.x, p.y, ms);
  }

  close() {
    this.#ws?.close();
  }
}
