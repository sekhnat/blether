// End-to-end test of the Android app on an emulator (or a phone with USB debugging), against
// real WeeChats on a real IRC server (scripts/dev-relay.sh, reached as 10.0.2.2 from the
// emulator). The page is driven over the WebView's DevTools, so it needs a debug build.
//
//   cargo build -p weechat-testkit --example serve
//   scripts/android.sh build --debug --apk --target x86_64      # or aarch64 for a phone
//   node ui/e2e/android.e2e.mjs [screenshot-dir]
//
// It starts the relay afresh (scripts/dev-relay.sh start, which stops one already running): the
// steps expect its first state, which an earlier run (of this suite or another) changes. It is
// left running at the end.
// BLETHER_APK names another APK. The app's data on the device is cleared first.
// BLETHER_E2E_SLOW=1 also checks the disconnect after five minutes off screen (5 min more).
import { execFileSync, spawn } from 'node:child_process';
import { existsSync, mkdtempSync, readFileSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { DatabaseSync } from 'node:sqlite';
import { createInterface } from 'node:readline';
import * as a from './android.mjs';
import { ROOT } from './lib.mjs';

const APK = process.env.BLETHER_APK ?? join(ROOT, 'src-tauri/gen/android/app/build/outputs/apk/universal/debug/app-universal-debug.apk');
const RELAY = `ws://${a.HOST}:9900`;
const PASSWORD = 'dev-password';
a.setShotsDir(process.argv[2] ?? '/tmp/blether-android-e2e');

const relay = (...args) => execFileSync(join(ROOT, 'scripts/dev-relay.sh'), args, { encoding: 'utf8' });
const say = (from, to, text) => relay('say', from, to, text);

let passed = 0;
async function step(name, fn) {
  const t = Date.now();
  try {
    await fn();
    passed++;
    console.log(`  ✓ ${name} (${Date.now() - t} ms)`);
  } catch (e) {
    console.log(`  ✗ ${name}\n    ${e.stack ?? e}`);
    e.reported = true;
    try {
      a.shot(`failure-${name.replace(/\W+/g, '-').slice(0, 40)}`);
    } catch {}
    throw e;
  }
}
const check = (ok, what) => {
  if (!ok) throw new Error(what);
};

/** Blether's notifications: [{ id, title, text }], those of buffers (`id`: their tag,
 *  `buffer:<id>`), or with `tag` null the others (connection, problems). */
function notifications({ tag = /buffer:\S+/ } = {}) {
  // Filtered on the device: the whole dump is large, and adb sometimes drops it.
  const dump = a.adb('shell', `dumpsys notification --noredact | grep -E 'NotificationRecord|android\\.(title|text)='`);
  const out = [];
  for (const rec of dump.split(/\n?\s*NotificationRecord\(/).slice(1)) {
    if (!rec.startsWith(`0x`) || !rec.includes(`pkg=${a.PACKAGE} `)) continue;
    const found = rec.match(/ id=(-?\d+) tag=(\S+)/);
    const id = tag ? found?.[2].match(tag)?.[0] : found?.[2] === 'null' && found[1];
    if (!id) continue;
    out.push({ id, title: rec.match(/android\.title=String \((.*)\)/)?.[1], text: rec.match(/android\.text=String \((.*)\)/)?.[1] });
  }
  // A notification being replaced can be listed twice for a moment: the latest counts.
  return [...new Map(out.map((n) => [n.id, n])).values()];
}
/** Wait until `f()` is true. */
async function until(what, f, timeout = 10000) {
  const end = Date.now() + timeout;
  while (Date.now() < end) {
    try {
      if (f()) return;
    } catch {}
    await a.sleep(300);
  }
  throw new Error(`timed out waiting for ${what}`);
}
/** The first node of the expanded notification shade that `match` accepts (its XML). */
async function inShade(match, timeout = 8000) {
  a.adb('shell', 'cmd', 'statusbar', 'expand-notifications');
  const end = Date.now() + timeout;
  const bounds = (n) => n?.match(/bounds="[^"]*"/)?.[0];
  let last;
  let expanded = false;
  const opened = new Set();
  while (Date.now() < end) {
    await a.sleep(700);
    a.adb('shell', 'uiautomator', 'dump', '/sdcard/ui.xml');
    const nodes = [...a.adb('shell', 'cat', '/sdcard/ui.xml').matchAll(/<node [^>]*>/g)].map((m) => m[0]);
    // Android bundles an app's notifications: collapsed, the bundle shows each one's text on a
    // line of its own, and a tap there opens the app without the buffer. Open the bundle first.
    const count = nodes.findIndex((n) => n.includes('resource-id="android:id/expand_button_number"'));
    if (!expanded && count >= 0) {
      const button = nodes.slice(0, count).findLast((n) => n.includes('resource-id="android:id/expand_button"'));
      // Only a collapsed one ("Collapse" when open).
      const expand = button?.includes('content-desc="Expand"') ? button : null;
      if (expand) {
        tapNode(expand);
        expanded = true;
        last = undefined;
        continue;
      }
    }
    const node = nodes.filter((n) => !n.includes('resource-id="com.android.systemui:id/notification_text"')).find(match);
    // Only where it stays: found in a heads-up banner, or in the shade while it still opens, a
    // tap lands on what is there a moment later (Blether's icon on the home screen).
    if (node && bounds(node) === bounds(last)) return node;
    // Not there: it may be in a notification shown collapsed (Android expands only the first,
    // and the connection notification can be above). Expand the next collapsed one.
    if (!node) {
      const collapsed = nodes.find((n) => n.includes('resource-id="android:id/expand_button"') && n.includes('content-desc="Expand"') && !opened.has(bounds(n)));
      if (collapsed) {
        opened.add(bounds(collapsed));
        tapNode(collapsed);
        last = undefined;
        continue;
      }
    }
    last = node;
  }
  throw new Error('not in the notification shade');
}
function tapNode(node) {
  const [x1, y1, x2, y2] = node.match(/bounds="\[(\d+),(\d+)\]\[(\d+),(\d+)\]"/).slice(1).map(Number);
  a.tap((x1 + x2) / 2, (y1 + y2) / 2);
}
/** A notification button, by its label (shown in capitals on some versions). */
const button = (label) => (n) => new RegExp(`(text|content-desc)="${label}"`, 'i').test(n) && n.includes('clickable="true"');
const collapseShade = () => a.adb('shell', 'cmd', 'statusbar', 'collapse');
/** The main WeeChat's relay API (scripts/dev-relay.sh), as Blether sees it. */
async function relayApi(path) {
  const r = await fetch(`http://127.0.0.1:9900/api/${path}`, { headers: { Authorization: `Basic ${btoa(`plain:${PASSWORD}`)}` } });
  return r.json();
}
const lastMessages = async (buffer) => (await relayApi(`buffers/${encodeURIComponent(buffer)}/lines?lines=-10`)).map((l) => l.message);
/** A Tauri command, from the page. */
const command = (name, args = {}) => p.js(`window.__TAURI_INTERNALS__.invoke(${JSON.stringify(name)}, ${JSON.stringify(args)})`);
const settingsFile = () => JSON.parse(a.adb('shell', 'run-as', a.PACKAGE, 'cat', 'blether/settings.json'));
async function notified(text, timeout = 10000) {
  const end = Date.now() + timeout;
  while (Date.now() < end) {
    const n = notifications().find((n) => n.text === text);
    if (n) return n;
    await a.sleep(300);
  }
  throw new Error(`no notification "${text}"; have ${JSON.stringify(notifications())}`);
}
const foreground = () => (a.adb('shell', 'dumpsys', 'activity', 'activities').match(/topResumedActivity=[^\n]*/)?.[0] ?? '').includes(a.PACKAGE);
const pidOrNone = () => {
  try {
    return a.pid();
  } catch {
    return '';
  }
};
const serviceRunning = () => /ServiceRecord[^\n]*ConnectionService/.test(a.adb('shell', 'dumpsys', 'activity', 'services', a.PACKAGE));

// The line the composer step sends, and the find step finds: its own each run, as a relay kept
// running between runs still has the last run's.
const SENT = `sent from android ${Date.now()}`;

let p;
async function attach() {
  p?.close();
  p = await a.Page.connect();
  await p.until('document.querySelector(".timeline .row.c")', { timeout: 30000, what: 'a connected timeline' });
  return p;
}
const click = (css) => p.js(`document.querySelector(${JSON.stringify(css)}).click()`);
const current = () => p.js(`document.querySelector('.sidebar .item.active')?.dataset.buffer`);
async function fill(label, value) {
  const ok = await p.js(`(() => {
    const f = [...document.querySelectorAll('.field')].find(f => f.querySelector('span')?.innerText.toLowerCase().startsWith(${JSON.stringify(label.toLowerCase())}));
    const i = f?.querySelector('input'); if (!i) return false;
    i.value = ${JSON.stringify(value)}; i.dispatchEvent(new Event('input', { bubbles: true })); return true; })()`);
  check(ok, `no field "${label}"`);
}
async function openSettings(section) {
  await click('button[aria-label="Buffers"]');
  await click('.sidebar button[title^="Settings"]');
  await p.until(`document.querySelector('[data-section-link="${section}"]')`);
  await click(`[data-section-link="${section}"]`);
  await a.sleep(300);
}
async function setBackground(on) {
  await openSettings('Connection');
  const box = `document.querySelector('[data-setting="background_connection"] input')`;
  await p.until(box);
  if ((await p.js(`${box}.checked`)) !== on) await p.js(`${box}.click()`);
  await a.sleep(1000);
  a.key(4); // closes Settings
  await a.sleep(300);
}

try {
  console.log(`Android e2e: ${APK}`);
  check(existsSync(APK), `no APK at ${APK}`);
  // A shade left open (by an earlier run) would take the touches.
  collapseShade();

  // A fresh relay, once alice and bob are in both channels (as the main WeeChat sees them).
  relay('start');
  const joined = () =>
    ['#blether', '#weechat'].every((c) => {
      let log = '';
      try {
        log = readFileSync(join(process.env.XDG_RUNTIME_DIR ?? '/tmp', 'blether-dev/main/logs', `irc.ergo.${c}.weechatlog`), 'utf8');
      } catch {}
      return ['alice', 'bob'].every((n) => new RegExp(`\\t${n} \\(.*\\) has joined ${c}$`, 'm').test(log));
    });
  for (let i = 0; !joined(); i++) {
    check(i < 100, 'the relay started, but alice and bob did not join #blether and #weechat');
    await a.sleep(200);
  }

  await step('installs and starts on the connect screen', async () => {
    // A fresh install: an update would keep the notifications of an earlier run, which Android
    // then groups with the new ones (folding their buttons away).
    try {
      a.adb('uninstall', a.PACKAGE);
    } catch {}
    a.install(APK);
    a.launch({ clear: true });
    a.adb('shell', 'pm', 'grant', a.PACKAGE, 'android.permission.POST_NOTIFICATIONS');
    p = await a.Page.connect();
    await p.until(`document.querySelector('.kinds')`, { what: 'the connect screen' });
    const kinds = await p.js(`[...document.querySelectorAll('.kind strong')].map(e => e.innerText.toLowerCase())`);
    check(JSON.stringify(kinds) === JSON.stringify(['remote relay', 'over ssh']), `kinds offered: ${kinds}`);
    const overflow = await p.js('document.documentElement.scrollWidth - innerWidth');
    check(overflow <= 0, `the form is ${overflow} px wider than the screen`);
    a.shot('connect');
  });

  await step('connects to a remote relay in the Cyber theme', async () => {
    await fill('Relay address', RELAY);
    await fill('Relay password', PASSWORD);
    await p.js(`document.querySelector('form.form').requestSubmit()`);
    await attach();
    const theme = await p.js(`document.documentElement.dataset.theme`);
    check(theme === 'cyber', `theme: ${theme}`);
    check(await p.js(`document.fonts.check('16px "Chakra Petch"')`), 'Chakra Petch not loaded');
    // Every JNI call both ways was found when Blether started (mobile.rs, `bridge`).
    const bridge = a.adb('logcat', '-d', '-s', 'blether:E').split('\n').filter((l) => / bridge: /.test(l));
    check(bridge.length === 0, `JNI bridge errors:\n${bridge.join('\n')}`);
    a.shot('connected');
  });

  await step('the app cannot be pinch-zoomed like a page', async () => {
    // Injected pinches do not reach the WebView as one on the emulator: check what stops them
    // (the viewport here; MainActivity turns the WebView's zoom support off too).
    const viewport = await p.js(`document.querySelector('meta[name=viewport]')?.content ?? ''`);
    check(/user-scalable=no/.test(viewport) && /maximum-scale=1/.test(viewport), `viewport: ${viewport}`);
    check((await p.js(`visualViewport.scale`)) === 1, 'zoomed');
  });

  await step('no serious accessibility problems in the phone layout: the main screen, the drawer, Settings (axe) (Q1)', async () => {
    if (!(await p.js('!!window.axe'))) await p.js(`${readFileSync(join(ROOT, 'ui/node_modules/axe-core/axe.min.js'), 'utf8')}; true`);
    const problems = [];
    const audit = async (where) => {
      await a.sleep(500); // what opened has finished opening
      const found = await p.js(`axe.run(document, { resultTypes: ['violations'] }).then((r) => r.violations
        .filter((v) => v.impact === 'serious' || v.impact === 'critical')
        .map((v) => ({ id: v.id, help: v.help, nodes: v.nodes.slice(0, 4).map((n) => n.target.join(' ') + ': ' + n.failureSummary) })))`);
      for (const f of found) problems.push({ where, ...f });
    };
    await audit('main screen');
    await click('button[aria-label="Buffers"]');
    await p.until(`document.querySelector('.shell.drawer.open')`, { what: 'the drawer' });
    await audit('the drawer');
    await click('.sidebar button[title^="Settings"]');
    await p.until(`document.querySelector('.dialog.settings')`, { what: 'Settings' });
    await audit('Settings');
    a.key(4);
    await p.until(`!document.querySelector('.dialog.settings')`, { what: 'Settings closed' });
    // The drawer closes on a tap beside it (its scrim: lib/dialog.ts `backdrop`).
    if (await p.js(`!!document.querySelector('[data-sidebar-scrim]')`)) {
      await p.js(`document.querySelector('[data-sidebar-scrim]').click()`);
      await p.until(`!document.querySelector('.shell.drawer.open')`, { what: 'the drawer closed' });
    }
    check(problems.length === 0, `accessibility problems:\n${JSON.stringify(problems, null, 1)}`);
  });

  await step('the composer completes nicks with its button and sends', async () => {
    await click('.sidebar .item[data-buffer="irc.ergo.#blether"]');
    check((await p.js(`document.querySelector('.composer textarea').enterKeyHint`)) === 'send', 'enterkeyhint');
    // Two rows: the nick, and @ (with uploads on, Attach beside it: a later step) over Send;
    // the text beside Send, on its line, with no scrollbar while it fits.
    const layout = await p.js(`(() => {
      const t = document.querySelector('.composer textarea');
      const r = (s) => document.querySelector('.composer ' + s).getBoundingClientRect();
      const [at, fmt, send, ta, me] = [r('[data-complete]'), r('[data-format]'), r('button.send'), r('textarea'), r('.me')];
      return {
        above: at.bottom <= send.top + 1 && Math.abs(at.right - send.right) < 2,
        // Formatting (IRC buffers) beside @, on its left.
        format: Math.abs(fmt.top - at.top) < 2 && fmt.right <= at.left,
        beside: ta.right <= send.left && Math.abs(ta.bottom - send.bottom) < 6,
        nick: me.bottom <= ta.top + 2 && me.right < fmt.left,
        scrollbar: t.scrollHeight > t.clientHeight + 1 || getComputedStyle(t).overflowY !== 'hidden',
      };
    })()`);
    check(layout.above && layout.format && layout.beside && layout.nick && !layout.scrollbar, `composer layout: ${JSON.stringify(layout)}`);
    await p.js(`(() => { const t = document.querySelector('.composer textarea'); t.focus(); t.value = 'ali';
      t.dispatchEvent(new Event('input', { bubbles: true })); t.setSelectionRange(3, 3); })()`);
    await click('[data-complete]');
    await p.until(`document.querySelector('.composer textarea').value === 'alice: '`, { what: 'completion to "alice: "' });
    await p.js(`(() => { const t = document.querySelector('.composer textarea'); t.value = 'alice: ' + ${JSON.stringify(SENT)};
      t.dispatchEvent(new Event('input', { bubbles: true })); })()`);
    await click('.composer button.send');
    await p.until(`[...document.querySelectorAll('.timeline .row.c .message')].some(e => e.innerText.includes(${JSON.stringify(SENT)}))`, {
      what: 'the sent line',
    });
    // A /command is suggested as it is typed; a tap takes the suggestion.
    await p.js(`(() => { const t = document.querySelector('.composer textarea'); t.focus(); t.value = '/jo';
      t.setSelectionRange(3, 3); t.dispatchEvent(new Event('input', { bubbles: true })); })()`);
    await p.until(`document.querySelector('[data-command-suggestions] [data-command="/join"]')`, { what: 'the /join suggestion' });
    a.shot('command-suggestions');
    await click('[data-command-suggestions] [data-command="/join"]');
    await p.until(`document.querySelector('.composer textarea').value === '/join '`, { what: 'the suggestion taken' });
    // A :shortcode suggests emoji; a tap takes one (the keyboard's own emoji are there too).
    await p.js(`(() => { const t = document.querySelector('.composer textarea'); t.focus(); t.value = ':crab';
      t.setSelectionRange(5, 5); t.dispatchEvent(new Event('input', { bubbles: true })); })()`);
    await p.until(`document.querySelector('[data-emoji-suggestions] [data-emoji="🦀"]')`, { what: 'the 🦀 suggestion' });
    await click('[data-emoji-suggestions] [data-emoji="🦀"]');
    await p.until(`document.querySelector('.composer textarea').value === '🦀'`, { what: 'the emoji taken' });
    await p.js(`(() => { const t = document.querySelector('.composer textarea'); t.value = '/join ';
      t.setSelectionRange(6, 6); t.dispatchEvent(new Event('input', { bubbles: true })); })()`);
    // WeeChat's help for it while its arguments are typed.
    await p.until(`document.querySelector('[data-command-help]')?.dataset.commandHelp === 'join'`, { what: "/join's help" });
    a.shot('command-help');
    await p.js(`(() => { const t = document.querySelector('.composer textarea'); t.value = '';
      t.dispatchEvent(new Event('input', { bubbles: true })); })()`);
  });

  await step('the formatting panel fits the screen, keeps the keyboard and formats the selection', async () => {
    await p.js(`(() => { const t = document.querySelector('.composer textarea'); t.focus(); t.value = 'red from android';
      t.dispatchEvent(new Event('input', { bubbles: true })); t.setSelectionRange(0, 3); })()`);
    await p.measure();
    await p.tap('.composer [data-format]');
    await p.until(`document.querySelector('[data-format-panel]')`, { what: 'the formatting panel' });
    const fits = await p.js(`(() => { const r = document.querySelector('[data-format-panel]').getBoundingClientRect();
      return r.left >= 0 && r.right <= innerWidth && r.top >= 0; })()`);
    check(fits, 'the panel is outside the screen');
    a.shot('format-panel');
    await p.tap('[data-format-colour="4"]');
    await p.until(`document.querySelector('.composer textarea').value === '\x0304red\x03 from android'`, { what: 'the colour codes' });
    check(await p.js(`document.activeElement === document.querySelector('.composer textarea')`), 'the panel took the focus');
    await p.until(`document.querySelector('[data-format-preview] span[style*="color"]')`, { what: 'the preview' });
    // Back closes the panel and keeps the text (after hiding the keyboard, if it is up).
    const closed = `!document.querySelector('[data-format-panel]')`;
    a.key(4);
    if (!(await p.until(closed, { timeout: 2000 }).catch(() => false))) {
      check(a.adb('shell', 'dumpsys', 'input_method').includes('mInputShown=false'), 'Back neither hid the keyboard nor closed the panel');
      a.key(4);
    }
    await p.until(closed, { what: 'the panel closed' });
    await click('.composer button.send');
    await p.until(`[...document.querySelectorAll('.timeline .row.c .message')].some(e => e.innerText.includes('red from android') && e.querySelector('span[style*="color"]'))`, {
      what: 'the coloured line',
    });
  });

  await step('tapping a member opens a private chat; a long press opens its menu, and selects no text', async () => {
    await click('.sidebar .item[data-buffer="irc.ergo.#blether"]');
    await p.until(`document.querySelector('.sidebar .item.active')?.dataset.buffer === 'irc.ergo.#blether'`);
    await click('[data-members]');
    const alice = '[data-nicklist-overlay] [data-nick="alice"]';
    await p.until(`document.querySelector('${alice}')`, { what: 'the members overlay' });
    await p.measure();
    await p.longPress(alice, 900);
    await p.until(`document.querySelector('[role=menu] [data-menu-item="nick-mention"]')`, { what: 'the member menu' });
    check((await current()) === 'irc.ergo.#blether', 'the long press also opened the chat');
    a.key(4);
    await p.until(`!document.querySelector('[role=menu]')`, { what: 'the menu closed' });
    await p.until(`document.querySelector('${alice}')`, { what: 'the overlay still open' });
    await p.tap(alice);
    await p.until(`document.querySelector('.sidebar .item.active')?.dataset.buffer === 'irc.ergo.alice'`, { what: "alice's chat shown" });
    check(!(await p.js(`!!document.querySelector('[data-nicklist-overlay]')`)), 'the overlay stayed open');
    await click('.sidebar .item[data-buffer="irc.ergo.#blether"]');
    await p.until(`document.querySelector('.sidebar .item.active')?.dataset.buffer === 'irc.ergo.#blether'`);
    // A long press on a message opens its menu and selects no text (the WebView's own
    // selection would spread over the menu and the message box).
    await p.js(`document.querySelectorAll('.timeline .row.c .message')[document.querySelectorAll('.timeline .row.c .message').length - 1].setAttribute('data-e2e-press', '')`);
    await p.measure();
    await p.longPress('[data-e2e-press]', 900);
    await p.until(`document.querySelector('[role=menu] [data-menu-item="copy-message"]')`, { what: 'the message menu' });
    await a.sleep(500);
    const selected = await p.js(`window.getSelection()?.toString() ?? ''`);
    check(selected === '', `a long press selected text: ${JSON.stringify(selected)}`);
    check(!(await p.js(`!!document.querySelector('[data-menu-item="copy-selection"]')`)), 'Copy selection offered');
    a.key(4);
    await p.until(`!document.querySelector('[role=menu]')`, { what: 'the message menu closed' });
  });

  await step('a swipe right across the chat opens the buffer list, a swipe left closes it', async () => {
    const open = `document.querySelector('.shell').classList.contains('open')`;
    await p.until(`!${open}`, { what: 'the drawer closed to begin with' });
    // Away from the edges, where Android's Back gesture is.
    a.swipe(250, 1300, 850, 1320, 200);
    await p.until(open, { what: 'the drawer opened by a swipe' });
    a.shot('swipe-drawer');
    a.swipe(850, 1300, 200, 1310, 200);
    await p.until(`!${open}`, { what: 'the drawer closed by a swipe' });
    // Scrolling stays scrolling.
    a.swipe(540, 1600, 600, 900, 200);
    await a.sleep(600);
    check(!(await p.js(open)), 'a swipe up opened the drawer');
    // And the setting turns it off.
    await openSettings('Sidebar');
    const box = `document.querySelector('[data-setting="swipe_drawer"] input')`;
    await p.until(box, { what: 'the swipe setting' });
    await p.js(`${box}.click()`);
    a.key(4);
    await a.sleep(500);
    if (await p.js(open)) await click('button[aria-label="Buffers"]');
    await p.until(`!${open}`);
    a.swipe(250, 1300, 850, 1320, 200);
    await a.sleep(800);
    check(!(await p.js(open)), 'the swipe opened the drawer with the setting off');
    await openSettings('Sidebar');
    await p.js(`${box}.click()`);
    a.key(4);
    await a.sleep(500);
    if (await p.js(open)) await click('button[aria-label="Buffers"]');
  });

  await step('Mentions in the drawer opens the Mentions view and closes the drawer; its Buffers button and Back work there', async () => {
    const open = `document.querySelector('.shell').classList.contains('open')`;
    if (!(await p.js(open))) await click('button[aria-label="Buffers"]');
    await p.until(open, { what: 'the drawer' });
    await click('[data-mentions-entry]');
    await p.until(`document.querySelector('[data-mentions-view]') && !${open}`, { what: 'the Mentions view, with the drawer closed' });
    a.shot('mentions-view');
    await click('[data-mentions-view] [data-open-sidebar]');
    await p.until(open, { what: 'the drawer opened from the Mentions view' });
    a.key(4);
    await p.until(`!${open}`, { what: 'the drawer closed by Back' });
    check(!!(await p.js(`!!document.querySelector('[data-mentions-view]')`)), 'Back closing the drawer also left the Mentions view');
    a.key(4);
    await p.until(`!document.querySelector('[data-mentions-view]') && document.querySelector('.timeline')`, { what: 'Back to the buffer' });
  });

  await step('in every theme, the spaces after the time and before the message change, and nicks can sit beside the time', async () => {
    await click('.sidebar .item[data-buffer="irc.ergo.#blether"]');
    // From the time's text to the nick's, in the newest row with a nick.
    const gap = () =>
      p.js(`(() => { const r = [...document.querySelectorAll('.timeline .row.c')].reverse().find(r => r.querySelector('.prefix')?.innerText.trim());
        if (!r) return null; const box = (e) => { const g = document.createRange(); g.selectNodeContents(e); return g.getBoundingClientRect(); };
        return box(r.querySelector('.prefix')).left - box(r.querySelector('.time')).right; })()`);
    // From the nick column to the message, in every row with a nick.
    const msgGaps = () =>
      p.js(`[...document.querySelectorAll('.timeline .row.c:not(.hl)')].filter(r => r.querySelector('.prefix + .message'))
        .map(r => r.querySelector('.message').getBoundingClientRect().left - r.querySelector('.prefix').getBoundingClientRect().right)`);
    const starts = () => p.js(`[...new Set([...document.querySelectorAll('.timeline .row.c:not(.hl) .prefix + .message')].map(m => Math.round(m.getBoundingClientRect().left)))]`);
    // Nothing in a row reaches past the timeline.
    const inside = () => p.js(`(() => { const t = document.querySelector('.timeline').getBoundingClientRect();
      return [...document.querySelectorAll('.timeline .row.c > *')].every(e => { const r = e.getBoundingClientRect(); return r.left >= t.left - 1 && r.right <= t.right + 1; }); })()`);
    const slide = (key, v) => p.js(`(() => { const i = document.querySelector('[data-setting="${key}"] input'); i.value = '${v}'; i.dispatchEvent(new Event('input', { bubbles: true })); })()`);
    const closeSettings = async () => {
      await a.sleep(400);
      a.key(4);
      await a.sleep(500);
    };
    const themes = await (async () => {
      await openSettings('Appearance');
      const t = await p.js(`[...document.querySelectorAll('[data-setting="theme"] [data-value]')].map(b => b.dataset.value)`);
      a.key(4);
      await a.sleep(300);
      return t;
    })();
    const bad = [];
    // Cyber last: the theme the later steps start in.
    for (const theme of [...themes.filter((t) => t !== 'cyber'), 'cyber']) {
      await openSettings('Appearance');
      await click(`[data-setting="theme"] [data-value="${theme}"]`);
      await a.sleep(300);
      // Classic IRC, where the theme has a choice (the settings are for the IRC grid).
      await p.js(`[...document.querySelectorAll('[data-setting="layout"] button')].find(b => b.innerText.trim() === 'Classic IRC')?.click()`);
      await closeSettings();
      const fail = (what) => bad.push(`${theme}: ${what}`);
      const before = await gap();
      const msgBefore = await msgGaps();
      // 2 px after the time and before the message: the nick column stays, so messages line up.
      await openSettings('Theme');
      await p.until(`document.querySelector('[data-setting="time_gap"] input')`, { what: `${theme}: the time gap slider` });
      await slide('time_gap', 2);
      await slide('nick_gap', 2);
      await closeSettings();
      const timeGap = await gap();
      if (!(timeGap < before)) fail(`the space after the time did not shrink: ${timeGap} (was ${before})`);
      const msgColumn = await msgGaps();
      if (!(msgColumn.length && msgColumn.every((g) => Math.abs(g - 2) <= 1))) fail(`2 px before the message: ${msgColumn} (was ${msgBefore})`);
      if ((await starts()).length !== 1) fail(`messages start at ${await starts()}`);
      // Nicks beside the time: each nick right after the time, each message right after its nick.
      await openSettings('Theme');
      await p.js(`document.querySelector('[data-setting="nick_left"] input').click()`);
      await closeSettings();
      const after = await gap();
      if (!(after >= 0 && after <= 6)) fail(`with 2 px and nicks beside the time: ${after} (was ${before})`);
      const msgAfter = await msgGaps();
      if (!(msgAfter.length && msgAfter.every((g) => Math.abs(g - 2) <= 1))) fail(`2 px after each nick: ${msgAfter}`);
      const nicks = await p.js(`[...new Set([...document.querySelectorAll('.timeline .row.c:not(.hl) .prefix')].map(e => e.innerText.trim()).filter(Boolean))]`);
      if (nicks.length > 1 && (await starts()).length < 2) fail(`messages still line up with nicks ${nicks}: ${await starts()}`);
      if (!(await inside())) fail('a row reaches past the timeline');
      a.shot(`time-gap-${theme}`);
      // Reset: the theme's own spacing again, then its own layout.
      await openSettings('Theme');
      await p.js(`document.querySelector('[data-setting="time_gap"] button.reset').click()`);
      await p.js(`document.querySelector('[data-setting="nick_gap"] button.reset').click()`);
      await p.js(`document.querySelector('[data-setting="nick_left"] input').click()`);
      await closeSettings();
      if (Math.abs((await gap()) - before) >= 2) fail(`the reset did not bring the theme's gap back: ${await gap()} (was ${before})`);
      const msgReset = (await msgGaps()).map(Math.round);
      if (JSON.stringify(msgReset) !== JSON.stringify(msgBefore.map(Math.round))) fail(`the reset did not bring the space before the message back: ${msgReset} (was ${msgBefore})`);
      await openSettings('Appearance');
      await p.js(`[...document.querySelectorAll('[data-setting="layout"] button')].find(b => b.innerText.trim() === 'Cozy')?.click()`);
      await closeSettings();
    }
    check(!bad.length, bad.join('\n'));
  });

  await step('Settings hide what Android does not have', async () => {
    await openSettings('Appearance');
    const sections = await p.js(`[...document.querySelectorAll('[data-section-link]')].map(b => b.dataset.sectionLink)`);
    check(!sections.includes('Keyboard'), `sections: ${sections}`);
    check(!(await p.js(`!!document.querySelector('[data-setting="font_family"]')`)), 'the font setting is shown');
    a.shot('settings');
    a.key(4);
    await a.sleep(300);
  });

  await step('every Settings section fits the phone: nothing cut off on the right, no theme name clipped', async () => {
    await openSettings('Appearance');
    const sections = await p.js(`[...document.querySelectorAll('[data-section-link]')].map(b => b.dataset.sectionLink)`);
    const bad = [];
    for (const s of sections) {
      await click(`[data-section-link="${s}"]`);
      await a.sleep(300);
      const out = await p.js(`(() => {
        const body = document.querySelector('.dialog.settings .body'), b = body.getBoundingClientRect();
        const name = (el) => (el.closest('[data-setting]')?.dataset.setting ?? '') + ' ' + (el.innerText || el.getAttribute('aria-label') || el.tagName).trim().slice(0, 40);
        const wide = [...body.querySelectorAll('*')].filter((el) => {
          const r = el.getBoundingClientRect();
          return r.width > 0 && (r.right > b.right + 1 || r.left < b.left - 1);
        }).map(name);
        const clipped = [...body.querySelectorAll('.look-name')].filter((el) => el.scrollWidth > el.clientWidth + 1).map(name);
        return [...wide, ...clipped.map((n) => 'clipped: ' + n), ...(body.scrollWidth > body.clientWidth + 1 ? ['the section scrolls sideways'] : [])];
      })()`);
      if (out.length) {
        a.shot(`settings-overflow-${s}`);
        bad.push(`${s}: ${out.slice(0, 6).join(' | ')}`);
      }
    }
    a.key(4);
    await a.sleep(300);
    check(!bad.length, bad.join('\n'));
  });

  await step("a tablet's width docks the buffer list, with the one-row message box and no swipe drawer (A5)", async () => {
    // Landscape, then portrait, both wide enough at this density to dock the list (720 px).
    const bad = [];
    try {
      for (const [w, h] of [[2560, 1600], [2000, 3200]]) {
        a.adb('shell', 'wm', 'size', `${w}x${h}`);
        await p.until(`innerWidth >= 720 && !document.querySelector('.shell').classList.contains('drawer')`, { what: `${w}x${h}: the buffer list docked` });
        await a.sleep(800);
        const s = await p.js(`(() => {
          const r = (sel) => document.querySelector(sel).getBoundingClientRect();
          const [ta, send, side] = [r('.composer textarea'), r('.composer button.send'), r('.sidebar')];
          return {
            width: innerWidth,
            side: side.width > 100 && side.left >= 0 && side.right <= ta.left,
            oneRow: !document.querySelector('.composer.android') && Math.abs((ta.top + ta.bottom) / 2 - (send.top + send.bottom) / 2) < 14,
            complete: !!document.querySelector('.composer [data-complete]'),
            fits: document.documentElement.scrollWidth <= innerWidth + 1,
          };
        })()`);
        a.shot(`tablet-${w}x${h}`);
        // A swipe across the chat opens nothing while the list is docked.
        a.swipe(Math.round(w * 0.5), Math.round(h * 0.5), Math.round(w * 0.85), Math.round(h * 0.5));
        await a.sleep(600);
        const opened = await p.js(`document.querySelector('.shell').classList.contains('open')`);
        if (!s.side || !s.oneRow || !s.complete || !s.fits || opened) bad.push(`${w}x${h}: ${JSON.stringify({ ...s, opened })}`);
      }
    } finally {
      a.adb('shell', 'wm', 'size', 'reset');
      await p.until(`innerWidth < 720`, { what: 'the phone again' });
      await a.sleep(800);
    }
    check(!bad.length, bad.join('\n'));
  });

  await step("a buffer's menu finds in it, and Back closes the find bar (W2)", async () => {
    await click('button[aria-label="Buffers"]');
    await p.js(`(() => { const el = document.querySelector('.sidebar .item[data-buffer="irc.ergo.#blether"]'), r = el.getBoundingClientRect();
      el.dispatchEvent(new MouseEvent('contextmenu', { bubbles: true, cancelable: true, clientX: r.x + 20, clientY: r.y + 10 })); })()`);
    await p.until(`document.querySelector('[role=menu] [data-menu-item="find"]')`, { what: 'Find in the menu' });
    await click('[role=menu] [data-menu-item="find"]');
    await p.until(`document.querySelector('[data-find] input')`, { what: 'the find bar' });
    const open = `document.querySelector('.shell').classList.contains('open')`;
    if (await p.js(open)) await click('button[aria-label="Buffers"]');
    await p.until(`!${open}`, { what: 'the drawer closed' });
    await a.sleep(500); // its slide out
    await p.js(`(() => { const i = document.querySelector('[data-find] input'); i.value = ${JSON.stringify(SENT)}; i.dispatchEvent(new Event('input', { bubbles: true })); })()`);
    await p.until(`/^1 of 1$/.test(document.querySelector('[data-find-count]')?.textContent.trim()) && CSS.highlights.get('find-current')?.size === 1`, { what: 'the match found and highlighted' });
    a.shot('find');
    // The first Back may only hide the keyboard (the bar's field has the focus), as anywhere.
    a.key(4);
    await p.until(`!document.querySelector('[data-find]')`, { what: 'Back closed the find bar', timeout: 2000 }).catch(() => a.key(4));
    await p.until(`!document.querySelector('[data-find]')`, { what: 'Back closed the find bar' });
    await a.sleep(500);
    check(!(await p.js(`document.hidden`)), 'Back left Blether instead of closing the find bar');
  });

  await step("a phone's header keeps search and members; pin, channel settings and previews are in its More menu", async () => {
    check(await p.js(`!!document.querySelector('.main > header [data-search]') && !!document.querySelector('.main > header [data-members]')
      && !document.querySelector('.main > header :is([data-pin], [data-channel-settings-open], [data-previews-menu])')`), 'the header still has every button');
    const menu = async () => {
      await click('.main > header [data-header-more]');
      await p.until(`document.querySelector('[role=menu] [data-menu-item="channel-settings"]')`, { what: 'the More menu' });
      return p.js(`[...document.querySelectorAll('[role=menu] [data-menu-item]')].map(b => b.dataset.menuItem)`);
    };
    const items = await menu();
    check(['pin', 'channel-settings', 'previews-default', 'previews-on', 'previews-off'].every((i) => items.includes(i)), `More menu: ${items}`);
    await click('[role=menu] [data-menu-item="pin"]');
    check((await menu()).includes('unpin'), 'Pin from the More menu did not pin');
    await click('[role=menu] [data-menu-item="unpin"]');
    await p.until(`!document.querySelector('[role=menu]')`, { what: 'the menu closed' });
  });

  await step('every theme, with the two-row message box, the buffer name in full and the system bars in its colours (A3)', async () => {
    // A pixel of a screenshot, as [r, g, b].
    const pixel = (file, x, y) => execFileSync('magick', [file, '-format', `%[fx:int(255*r)],%[fx:int(255*g)],%[fx:int(255*b)]`, '-crop', `1x1+${x}+${y}`, 'info:'], { encoding: 'utf8' }).split(',').map(Number);
    const near = (c1, c2) => c1.every((v, i) => Math.abs(v - c2[i]) <= 24);
    await openSettings('Appearance');
    const themes = await p.js(`[...document.querySelectorAll('[data-setting="theme"] [data-value]')].map(b => b.dataset.value)`);
    check(themes.length >= 12 && themes.includes('cyber') && themes.includes('river'), `themes: ${themes}`);
    a.key(4);
    await a.sleep(300);
    const bad = [];
    for (const theme of [...themes.filter((t) => t !== 'cyber'), 'cyber']) {
      await openSettings('Appearance');
      await click(`[data-setting="theme"] [data-value="${theme}"]`);
      a.key(4);
      await a.sleep(300);
      const open = `document.querySelector('.shell').classList.contains('open')`;
      if (await p.js(open)) await click('button[aria-label="Buffers"]');
      await p.until(`!${open} && document.documentElement.dataset.theme === ${JSON.stringify(theme === 'system' ? undefined : theme)}`, { what: `${theme} shown` });
      await a.sleep(700); // the drawer's slide out, and the bars' new colour
      const layout = await p.js(`(() => {
        const r = (s) => document.querySelector('.composer ' + s).getBoundingClientRect();
        const [at, send, ta, me] = [r('[data-complete]'), r('button.send'), r('textarea'), r('.me')];
        const fmt = document.querySelector('.composer [data-format]')?.getBoundingClientRect();
        return {
          above: at.bottom <= send.top + 1 && Math.abs(at.right - send.right) < 2,
          format: !fmt || (Math.abs(fmt.top - at.top) < 2 && fmt.right <= at.left && me.right < fmt.left),
          beside: ta.right <= send.left && Math.abs(ta.bottom - send.bottom) < 6,
          nick: me.bottom <= ta.top + 2 && me.right < at.left,
          inside: send.right <= innerWidth && send.bottom <= innerHeight,
          // Nothing about keys: no hints under the box, no Ctrl+K chip.
          keys: !document.querySelector('[data-composer-hints], [data-pulse-jump]'),
          // A short buffer name (#blether) is not cut short in the header.
          title: (() => { const h = document.querySelector('.main > header h1'); return !!h && ![h, ...h.querySelectorAll('*')].some(e => e.scrollWidth > e.clientWidth + 1); })(),
          // Constellation's pulse bar: the open buffer's chip is shown whole, before the fade.
          chip: (() => { const c = document.querySelector('.pulse-bar nav .chip.open'); if (!c) return true;
            return c.getBoundingClientRect().right <= c.parentElement.getBoundingClientRect().right - 32; })(),
        };
      })()`);
      if (!Object.values(layout).every(Boolean)) bad.push(`${theme} composer: ${JSON.stringify(layout)}`);
      // The status bar (above the page) matches the top of the page just below it.
      // (In the middle, where the page's colour is taken and the bar has no icons; p.top is
      // the status bar's height.)
      await p.measure();
      const x = Math.round(await p.js(`innerWidth * devicePixelRatio / 2`));
      const file = a.shot(`theme-${theme}`);
      const [bar, below] = [pixel(file, x, 4), pixel(file, x, p.top + 2)];
      if (!near(bar, below)) bad.push(`${theme} bars: ${bar} over ${below}`);
    }
    check(!bad.length, bad.join('\n'));
  });

  // Without "Stay connected", Android freezes Blether a few seconds to a minute after it leaves
  // the screen (the cached-apps freezer), and nothing notifies until it is opened again. The
  // notification steps run with it on, as anyone who wants notifications has it.
  await step('notifications are checked with "Stay connected" on', async () => {
    await setBackground(true);
    check(serviceRunning(), 'no foreground service');
  });

  await step('Back closes the drawer, then leaves Blether running', async () => {
    const open = `document.querySelector('.shell').classList.contains('open')`;
    if (await p.js(open)) await click('button[aria-label="Buffers"]');
    await p.until(`!${open}`, { what: 'the drawer closed to begin with' });
    await click('button[aria-label="Buffers"]');
    await p.until(`document.querySelector('.shell').classList.contains('open')`, { what: 'the drawer' });
    a.key(4);
    await p.until(`!document.querySelector('.shell').classList.contains('open')`, { what: 'the drawer closed' });
    check(foreground(), 'Back with the drawer open left the app');
    const before = a.pid();
    a.key(4);
    await a.sleep(1000);
    check(!foreground() && a.pid() === before, 'Back with nothing open should keep the process in the background');
  });

  await step('highlights and new queries notify while off screen, once each', async () => {
    say('alice', '#weechat', 'blether: ping from the android test');
    const n = await notified('blether: ping from the android test');
    check(n.title === 'alice in #weechat', `title: ${n.title}`);
    // A query WeeChat has to open: the logger replays its last lines, which must not notify.
    relay('cmd', 'main', '/buffer close irc.ergo.bob');
    await a.sleep(1000);
    say('bob', 'blether', 'a query from bob');
    const q = await notified('a query from bob');
    check(q.title === 'bob', `title: ${q.title}`);
    await a.sleep(1500);
    const again = notifications().find((n) => n.id === q.id);
    check(again?.text === 'a query from bob', `the backlog replaced it: ${JSON.stringify(again)}`);
  });

  await step('a notification opens its buffer', async () => {
    tapNode(await inShade((n) => n.includes('text="a query from bob"')));
    await a.sleep(1500);
    await attach();
    await p.until(`document.querySelector('.sidebar .item.active')?.dataset.buffer === 'irc.ergo.bob'`, { what: "bob's query shown" });
  });

  await step("a buffer's notification lists its last lines, and goes once the buffer is read anywhere", async () => {
    // Read in Blether: bob's query is open, and its notification went.
    await until("bob's notification to go", () => !notifications().some((n) => n.text === 'a query from bob'));
    a.key(3);
    await a.sleep(800);
    say('alice', '#weechat', 'blether: first of two');
    await notified('blether: first of two');
    say('alice', '#weechat', 'blether: second of two');
    await notified('blether: second of two');
    check(notifications().filter((n) => n.title === 'alice in #weechat').length === 1, `one notification per buffer: ${JSON.stringify(notifications())}`);
    // Expanded: both lines (the panel's text, with a line break between them).
    await inShade((n) => n.includes('first of two') && n.includes('second of two'));
    a.shot('notification-lines');
    collapseShade();
    // Read in WeeChat itself (as in another client): the hotlist empties, the notification goes.
    // WeeChat says nothing when its hotlist changes: Blether checks it every minute, and soon
    // after new lines (here one that notifies nobody).
    relay('cmd', 'main', '/hotlist clear');
    say('alice', '#blether', 'just chatting');
    await until('the notifications to go after /hotlist clear', () => notifications().length === 0);
  });

  await step('Reply in a notification sends it, and the buffer is read', async () => {
    say('bob', 'blether', 'reply to me');
    await notified('reply to me');
    tapNode(await inShade(button('Reply')));
    await a.sleep(1000);
    a.adb('shell', 'input', 'text', 'pong%sfrom%sthe%sshade');
    a.key(66);
    // Android keeps a notification replied to from the shade until the shade closes.
    await until('the reply to be sent', () => a.adb('logcat', '-d', '-s', 'blether:V').includes('replied from a notification'), 15000);
    collapseShade();
    await until('the notification to go after the reply', () => !notifications().some((n) => n.text === 'reply to me'), 15000);
    const sent = await lastMessages('irc.ergo.bob');
    // The keyboard may capitalise the first word.
    check(sent.at(-1)?.toLowerCase() === 'pong from the shade', `bob's query in WeeChat: ${JSON.stringify(sent)}`);
  });

  await step('Mark read in a notification clears it, in WeeChat too', async () => {
    say('bob', 'blether', 'mark me read');
    await notified('mark me read');
    tapNode(await inShade(button('Mark read')));
    await until('the notification to go after Mark read', () => !notifications().some((n) => n.text === 'mark me read'));
    collapseShade();
    const bob = await relayApi('buffers/irc.ergo.bob');
    const hot = (await relayApi('hotlist')).filter((h) => h.buffer_id === bob.id);
    check(hot.length === 0, `bob's query is still in WeeChat's hotlist: ${JSON.stringify(hot)}`);
  });

  await step('a reply that cannot be sent goes into the message box when the notification is tapped', async () => {
    say('bob', 'blether', 'answer me later');
    await notified('answer me later');
    // Disconnected (as after five minutes off screen): the notification stays.
    const profileId = settingsFile().open_profiles[0];
    await command('disconnect', { profileId, keepOpen: true });
    await a.sleep(1000);
    check(notifications().some((n) => n.text === 'answer me later'), 'the notification went with the connection');
    tapNode(await inShade(button('Reply')));
    await a.sleep(1000);
    a.adb('shell', 'input', 'text', 'too%slate');
    a.key(66);
    await notified('Not sent: Blether is not connected');
    tapNode(await inShade((n) => n.includes('Not sent: Blether is not connected')));
    await a.sleep(1500);
    p?.close();
    p = await a.Page.connect();
    await command('connect', { profileId });
    await attach();
    await p.until(`document.querySelector('.sidebar .item.active')?.dataset.buffer === 'irc.ergo.bob' && document.querySelector('.composer textarea')?.value.trim() === 'too late'`, {
      what: "bob's query with the unsent reply in the message box",
      timeout: 20000,
    });
    await p.js(`(() => { const t = document.querySelector('.composer textarea'); t.value = ''; t.dispatchEvent(new Event('input', { bubbles: true })); })()`);
    await setBackground(false);
    await until('the foreground service to stop', () => !serviceRunning());
  });

  // A1: a push (here the debug build's TEST_WAKE broadcast, which starts the same work as a
  // UnifiedPush message) wakes Blether while it is disconnected off screen: it connects, the
  // sync notifies what arrived meanwhile, and it disconnects again.
  await step('a push while disconnected off screen notifies what was missed, then disconnects again (A1)', async () => {
    const log = () => a.adb('logcat', '-d', '-s', 'blether:V');
    const count = (text) => log().split(text).length - 1;
    const wake = () => a.adb('shell', 'am', 'broadcast', '-a', 'io.github.sekhnat.Blether.TEST_WAKE', '-p', a.PACKAGE);
    a.adb('logcat', '-c');
    // Off by default: a push is ignored, and Settings shows only the switch.
    await openSettings('Notifications');
    const toggle = `document.querySelector('[data-setting="push_notifications"] input')`;
    await p.until(toggle, { what: 'the push notifications switch' });
    check(!(await p.js(`${toggle}.checked`)), 'push notifications on by default');
    check(!(await p.js(`document.querySelector('[data-push]')`)), 'push setup shown while off');
    wake();
    await until('the push to be ignored', () => log().includes('push ignored: push notifications are off'));
    await p.js(`${toggle}.click()`);
    await p.until(`document.querySelector('[data-push]')`, { what: 'push setup once on' });
    await a.sleep(1000);
    check(settingsFile().prefs.push_notifications === true, 'push_notifications not saved');
    a.key(4);
    await a.sleep(300);
    a.key(3);
    await a.sleep(1000);
    // As after five minutes off screen.
    await command('disconnect', { profileId: settingsFile().open_profiles[0], keepOpen: true });
    await a.sleep(500);
    say('bob', 'blether', 'a push wakes me');
    say('alice', '#weechat', 'blether: missed while away');
    say('alice', '#weechat', 'nobody in particular');
    await a.sleep(3000);
    check(!notifications().some((n) => n.text === 'a push wakes me'), 'notified while disconnected?');

    wake();
    const q = await notified('a push wakes me', 30000);
    check(q.title === 'bob', `title: ${q.title}`);
    const h = await notified('blether: missed while away');
    check(h.title === 'alice in #weechat', `title: ${h.title}`);
    check(!notifications().some((n) => n.text === 'nobody in particular'), 'an ordinary line notified');
    await until('the wake to disconnect again', () => log().includes('wake: disconnecting'), 40000);
    check(count('missed alerts in a buffer') === 2, `missed alerts: ${count('missed alerts in a buffer')}`);

    // A second push with nothing new: connects, tells nothing again.
    wake();
    await until('the second wake to end', () => count('wake: disconnecting') === 2, 50000);
    check(count('missed alerts in a buffer') === 2, 'what was told was told again');

    // With no process (Android ended it): the push starts Blether with no window.
    a.adb('shell', 'am', 'kill', a.PACKAGE);
    await until('the process to end', () => !pidOrNone());
    say('bob', 'blether', 'while Blether was not running');
    await a.sleep(3000);
    wake();
    await notified('while Blether was not running', 40000);
    check(log().includes('wake: starting with no window'), 'not started with no window');
    await until('the windowless wake to disconnect', () => count('wake: disconnecting') === 3, 50000);

    // Opened afterwards (the same process): connected as on launch.
    a.adb('shell', 'am', 'start', '-W', '-n', `${a.PACKAGE}/.MainActivity`);
    await a.sleep(2000);
    await attach();

    // Settings: with no distributor on the phone, push notifications point to ntfy.
    await openSettings('Notifications');
    await p.until(`document.querySelector('[data-push-state="none"] [data-push-status]')?.innerText.includes('ntfy') && document.querySelector('[data-push-get-ntfy]')`, {
      what: 'push notifications asking for a distributor',
    });
    await p.js(`document.querySelector('[data-push-get-ntfy]').scrollIntoView({ block: 'end', behavior: 'instant' })`);
    await a.sleep(500);
    a.shot('push-settings');
    a.key(4);
    await a.sleep(300);
  });

  await step("the text follows Android's font size", async () => {
    const scale = () => p.js(`getComputedStyle(document.documentElement).getPropertyValue('--scale').trim()`);
    check((await scale()) === '1', `--scale at the default size: ${await scale()}`);
    try {
      a.adb('shell', 'settings', 'put', 'system', 'font_scale', '1.3');
      await p.until(`getComputedStyle(document.documentElement).getPropertyValue('--scale').trim() === '1.3'`, { what: 'the page to follow the font size' });
      await a.sleep(500);
      a.shot('font-scale-1.3');
      // The time column still holds the time.
      const clipped = await p.js(`[...document.querySelectorAll('.timeline .time')].filter(e => e.scrollWidth > e.clientWidth + 1).length`);
      check(clipped === 0, `${clipped} times cut short at 1.3×`);
    } finally {
      a.adb('shell', 'settings', 'put', 'system', 'font_scale', '1.0');
    }
    await p.until(`getComputedStyle(document.documentElement).getPropertyValue('--scale').trim() === '1'`, { what: 'the page back at the default size' });
  });

  await step('the saved password survives a restart', async () => {
    a.launch();
    await attach();
    check(!(await p.js(`!!document.querySelector('.password-ask')`)), 'asked for the password');
  });

  await step('with uploads on, @ and Attach sit side by side over Send', async () => {
    await click('.sidebar .item[data-buffer="irc.ergo.#blether"]');
    const uploads = async (target) => {
      await openSettings('Uploads');
      await click(`[data-setting="upload_target"] [data-value="${target}"]`);
      a.key(4);
      await a.sleep(500);
      const open = `document.querySelector('.shell').classList.contains('open')`;
      if (await p.js(open)) await click('button[aria-label="Buffers"]');
      await p.until(`!${open}`, { what: 'the drawer closed' });
    };
    await uploads('up1');
    await p.until(`document.querySelector('.composer [data-attach]')`, { what: 'the attach button' });
    const layout = await p.js(`(() => {
      const r = (s) => document.querySelector('.composer ' + s).getBoundingClientRect();
      const [at, attach, send, ta] = [r('[data-complete]'), r('[data-attach]'), r('button.send'), r('textarea')];
      return {
        row: Math.abs(at.top - attach.top) < 2 && at.right <= attach.left,
        above: Math.max(at.bottom, attach.bottom) <= send.top + 1 && Math.abs(attach.right - send.right) < 2,
        beside: ta.right <= send.left,
        height: Math.round(send.bottom - Math.min(at.top, attach.top)),
        send: Math.round(send.height),
      };
    })()`);
    check(layout.row && layout.above && layout.beside && layout.height < layout.send * 2 + 40, `composer layout: ${JSON.stringify(layout)}`);
    await a.sleep(400); // the drawer's slide out
    a.shot('composer-buttons');
    await uploads('off');
    await p.until(`!document.querySelector('.composer [data-attach]')`, { what: 'no attach button' });
  });

  await step('an irc:// link from another app joins the channel', async () => {
    // The link's host is the relay's IRC server, so it is joined without asking.
    a.adb('shell', 'am', 'start', '-a', 'android.intent.action.VIEW', '-d', 'irc://127.0.0.1:16667/rustacean');
    await p.until(`document.querySelector('.sidebar .item.active')?.dataset.buffer === 'irc.ergo.#rustacean'`, { what: '#rustacean joined and shown' });
    relay('cmd', 'main', '/command -buffer irc.ergo.#rustacean * /part');
  });

  await step('Share → Blether: text goes into the chosen buffer\'s message box; a file is offered for upload (A2)', async () => {
    // Shared from another app, which has the screen: Blether comes back and asks where to.
    const share = async (extras) => {
      a.key(3);
      await a.sleep(800);
      a.adb('shell', `am start -a android.intent.action.SEND -n ${a.PACKAGE}/.MainActivity ${extras}`);
      await p.until(`document.querySelector('.switcher[data-sharing]')`, { what: 'the Share to… switcher' });
      check(!(await p.js(`!!document.querySelector('.switcher [data-palette="action"], .switcher [data-palette="command"]')`)), 'actions offered to share to');
    };
    const choose = async (name) => {
      await p.js(`(() => { const i = document.querySelector('.switcher input'); i.value = ${JSON.stringify(name)};
        i.dispatchEvent(new Event('input', { bubbles: true })); })()`);
      await p.until(`document.querySelector('.switcher [data-palette="buffer"]')?.textContent.includes(${JSON.stringify(name)})`, { what: `${name} offered` });
      await click('.switcher [data-palette="buffer"]');
      await p.until(`document.querySelector('.sidebar .item.active')?.dataset.buffer === 'irc.ergo.#${name}'`, { what: `#${name} shown` });
    };

    await share(`-t text/plain --es android.intent.extra.TEXT "shared from another app"`);
    a.shot('share-to');
    await choose('blether');
    await p.until(`document.querySelector('.composer textarea').value.trimEnd() === 'shared from another app'`, { what: 'the shared text in the message box' });
    await p.js(`(() => { const t = document.querySelector('.composer textarea'); t.value = ''; t.dispatchEvent(new Event('input', { bubbles: true })); })()`);

    // A file, by a content:// URI (the app's own FileProvider, over its cache).
    a.adb('push', join(ROOT, 'src-tauri/icons/32x32.png'), '/data/local/tmp/e2e-share.png');
    a.adb('shell', `run-as ${a.PACKAGE} cp /data/local/tmp/e2e-share.png cache/e2e-share.png`);
    const file = `-t image/png --eu android.intent.extra.STREAM content://${a.PACKAGE}.fileprovider/my_cache_images/e2e-share.png`;
    // Uploads off: it says so, with a way to Settings.
    await share(file);
    await choose('blether');
    await p.until(`document.querySelector('[data-upload-settings]')`, { what: 'uploads are off, with Settings' });
    await click('[data-upload-settings]');
    await p.until(`document.querySelector('[data-setting="upload_target"]')`, { what: 'Settings → Uploads' });
    await click(`[data-setting="upload_target"] [data-value="up1"]`);
    a.key(4);
    await a.sleep(500);
    // Uploads on: the file waits in the upload sheet (cancelled here: nothing is sent).
    await share(file);
    await choose('blether');
    await p.until(`document.querySelector('[data-upload-sheet] strong')?.textContent === 'e2e-share.png' && document.querySelector('[data-upload-confirm]')`, { what: 'the shared file offered for upload' });
    a.shot('share-upload');
    await p.js(`[...document.querySelectorAll('[data-upload-sheet] button')].find((b) => b.textContent.trim() === 'Cancel').click()`);
    await p.until(`!document.querySelector('[data-upload-sheet]')`, { what: 'the upload sheet closed' });
    await openSettings('Uploads');
    await click(`[data-setting="upload_target"] [data-value="off"]`);
    a.key(4);
    await a.sleep(500);
    const open = `document.querySelector('.shell').classList.contains('open')`;
    if (await p.js(open)) await click('button[aria-label="Buffers"]');
  });

  await step('the app lock asks for the PIN when Blether comes back, and the PIN opens it (A4)', async () => {
    const PIN = '1234';
    const screen = () => {
      a.adb('shell', 'uiautomator', 'dump', '/sdcard/ui.xml');
      return a.adb('shell', 'cat', '/sdcard/ui.xml');
    };
    const setLock = async (value) => {
      await openSettings('Connection');
      await click(`[data-setting="app_lock"] [data-value="${value}"]`);
      await p.until(`document.querySelector('[data-setting="app_lock"] [data-value="${value}"]').classList.contains('on')`, { what: `lock: ${value}` });
      a.key(4);
      await a.sleep(500);
    };
    // Without a screen lock it cannot be turned on.
    await openSettings('Connection');
    await click('[data-setting="app_lock"] [data-value="now"]');
    await p.until(`/screen lock/.test(document.querySelector('[data-setting="app_lock"] small')?.textContent)`, { what: 'asked for a screen lock first' });
    check(await p.js(`document.querySelector('[data-setting="app_lock"] [data-value="off"]').classList.contains('on')`), 'the lock turned on with no screen lock');
    a.key(4);
    await a.sleep(500);

    a.adb('shell', 'locksettings', 'set-pin', PIN);
    try {
      await setLock('now');
      a.key(3);
      await a.sleep(1500);
      a.adb('shell', 'am', 'start', '-n', `${a.PACKAGE}/.MainActivity`);
      // Android's PIN prompt, over the cover (uiautomator sees the window in front only).
      await until('the lock', () => /Unlock Blether|Blether is locked/.test(screen()), 15000);
      await a.sleep(1500);
      a.shot('app-lock');
      a.adb('shell', 'input', 'text', PIN);
      a.key(66);
      await until('the lock to open', () => !/Unlock Blether|Blether is locked/.test(screen()), 15000);
      check(!(await p.js('document.hidden')), 'Blether is not shown after unlocking');
    } finally {
      await setLock('off').catch(() => {});
      a.adb('shell', 'locksettings', 'clear', '--old', PIN);
    }
  });

  await step('with the automatic check on, a newer build on the channel is offered once, until dismissed (A6)', async () => {
    const checkbox = `document.querySelector('[data-setting="check_updates"] input')`;
    await openSettings('About');
    await click('[data-setting="update_channel"] [data-value="main"]');
    await p.js(`(() => { if (!${checkbox}.checked) ${checkbox}.click(); })()`);
    a.key(4);
    await a.sleep(500);
    await p.js(`localStorage.removeItem('blether.update-checked'); localStorage.removeItem('blether.update-dismissed')`);
    try {
      // Opened again: the check runs (latest-main is always newer than this build's release).
      a.key(3);
      await a.sleep(1000);
      a.adb('shell', 'am', 'start', '-n', `${a.PACKAGE}/.MainActivity`);
      await p.until(`/Blether .*-main\\.\\d+ is out/.test(document.querySelector('[data-update-offer]')?.textContent ?? '')`, { what: 'the newer build offered', timeout: 30000 });
      a.shot('update-offer');
      await click('[data-update-offer-dismiss]');
      await p.until(`!document.querySelector('[data-update-offer]')`, { what: 'the offer dismissed' });
      // Not checked again today, and that version not offered again.
      check(await p.js(`!!localStorage.getItem('blether.update-checked') && /-main\\./.test(localStorage.getItem('blether.update-dismissed') ?? '')`), 'the check or the dismissal not remembered');
    } finally {
      await openSettings('About');
      await p.js(`(() => { if (${checkbox}.checked) ${checkbox}.click(); })()`);
      await click('[data-setting="update_channel"] [data-value="releases"]');
      a.key(4);
      await a.sleep(500);
    }
  });

  await step('stays connected in the background when asked, even swiped away', async () => {
    await setBackground(true);
    check(serviceRunning(), 'no foreground service');
    const before = a.pid();
    a.key(3);
    await a.sleep(800);
    p.close();
    p = null;
    a.key(187); // Recents
    await a.sleep(1500);
    a.swipe(540, 1200, 540, 150, 200); // swipe Blether away
    await a.sleep(2000);
    check(a.pid() === before && serviceRunning(), 'the process or the service ended with the task');
    a.key(3);
    say('alice', '#blether', 'blether: still there after the swipe?');
    await notified('blether: still there after the swipe?');
    a.adb('shell', 'am', 'start', '-W', '-n', `${a.PACKAGE}/.MainActivity`);
    await attach();
    check(a.pid() === before, 'reopening started a new process');
    await setBackground(false);
    check(!serviceRunning(), 'the service kept running');
    // Back in the reopened activity (Tauri handles Back only in the first one): it closes
    // what is open, then leaves Blether running in the background.
    a.adb('logcat', '-b', 'crash', '-c');
    for (let i = 0; i < 4 && foreground(); i++) {
      a.key(4);
      await a.sleep(800);
    }
    check(!foreground() && a.pid() === before, 'Back closed Blether in the reopened activity');
    check(!a.adb('logcat', '-d', '-b', 'crash').includes(a.PACKAGE), 'Blether crashed');
    a.adb('shell', 'am', 'start', '-W', '-n', `${a.PACKAGE}/.MainActivity`);
    await attach();
  });

  await step('the dark connection notification lists highlights when asked, until Blether is opened', async () => {
    const box = `document.querySelector('[data-setting="highlights_in_service"] input')`;
    await openSettings('Connection');
    await p.until(box, { what: 'the highlights setting' });
    check(await p.js(`${box}.disabled`), 'highlights in the notification offered without staying connected');
    a.key(4);
    await a.sleep(300);
    await setBackground(true);
    await openSettings('Connection');
    await p.js(`${box}.click()`);
    await a.sleep(1000);
    a.key(4);
    const prefs = () => a.adb('shell', 'run-as', a.PACKAGE, 'cat', 'shared_prefs/notifications.xml');
    check(/name="in_service" value="true"/.test(prefs()), `notification prefs: ${prefs()}`);
    const serviceText = () => a.adb('shell', `dumpsys notification --noredact | grep -E 'android\\.text=String \\(Connected'`);
    const waitText = async (text) => {
      for (let i = 0; i < 30 && !serviceText().includes(text); i++) await a.sleep(300);
      check(serviceText().includes(text), `connection notification: ${serviceText().trim()}, not "${text}"`);
    };
    a.key(3);
    await a.sleep(800);
    say('alice', '#blether', 'blether: listed in the dark card');
    await notified('blether: listed in the dark card');
    await waitText('Connected to WeeChat · 1 highlight)');
    say('bob', 'blether', 'listed too');
    await notified('listed too');
    await waitText('Connected to WeeChat · 2 highlights)');
    // Opening Blether: they are seen.
    a.adb('shell', 'am', 'start', '-W', '-n', `${a.PACKAGE}/.MainActivity`);
    await attach();
    await waitText('Connected to WeeChat)');
    await openSettings('Connection');
    await p.js(`${box}.click()`);
    await a.sleep(1000);
    a.key(4);
    await setBackground(false);
    check(/name="in_service" value="false"/.test(prefs()), `notification prefs after turning it off: ${prefs()}`);
  });

  await step('a failed background connection says so, and Reconnect connects again', async () => {
    await setBackground(true);
    a.key(3);
    await a.sleep(800);
    // Earlier highlights read, so the notification is not folded into a group with them (a
    // line off screen has Blether check WeeChat's hotlist).
    relay('cmd', 'main', '/hotlist clear');
    say('alice', '#weechat', 'just chatting');
    await until('the earlier notifications to go', () => notifications().length === 0);
    const problems = () => notifications({ tag: null }).filter((n) => n.title === 'Disconnected');
    const serviceText = () => a.adb('shell', `dumpsys notification --noredact | grep -E 'android\\.text=String \\((Connected|Connecting|Reconnecting)'`);
    try {
      // A new password, and a network change: the reconnection is refused.
      relay('cmd', 'main', '/set relay.network.password not-the-password');
      a.adb('shell', 'cmd', 'connectivity', 'airplane-mode', 'enable');
      await a.sleep(2000);
      a.adb('shell', 'cmd', 'connectivity', 'airplane-mode', 'disable');
      await until('the Disconnected notification', () => problems().length === 1, 30000);
      check(!serviceRunning(), 'the service kept running without a connection');
    } finally {
      a.adb('shell', 'cmd', 'connectivity', 'airplane-mode', 'disable');
      relay('cmd', 'main', `/set relay.network.password ${PASSWORD}`);
    }
    a.shot('disconnected-notification');
    tapNode(await inShade(button('Reconnect')));
    collapseShade();
    await until('"Connected to WeeChat" after Reconnect', () => serviceText().includes('Connected to WeeChat'), 30000);
    check(problems().length === 0, 'the Disconnected notification stayed');
    a.adb('shell', 'am', 'start', '-W', '-n', `${a.PACKAGE}/.MainActivity`);
    await attach();
    await setBackground(false);
  });

  await step('a push connects again a connection that failed off screen, rather than only checking it (C3.5)', async () => {
    const log = () => a.adb('logcat', '-d', '-s', 'blether:V');
    const wake = () => a.adb('shell', 'am', 'broadcast', '-a', 'io.github.sekhnat.Blether.TEST_WAKE', '-p', a.PACKAGE);
    const problems = () => notifications({ tag: null }).filter((n) => n.title === 'Disconnected');
    await setBackground(true);
    a.key(3);
    await a.sleep(800);
    relay('cmd', 'main', '/hotlist clear');
    await until('the earlier notifications to go', () => notifications().length === 0);
    try {
      relay('cmd', 'main', '/set relay.network.password not-the-password');
      a.adb('shell', 'cmd', 'connectivity', 'airplane-mode', 'enable');
      await a.sleep(2000);
      a.adb('shell', 'cmd', 'connectivity', 'airplane-mode', 'disable');
      await until('the connection to fail', () => problems().length === 1, 30000);
    } finally {
      a.adb('shell', 'cmd', 'connectivity', 'airplane-mode', 'disable');
      relay('cmd', 'main', `/set relay.network.password ${PASSWORD}`);
    }
    a.adb('logcat', '-c');
    say('bob', 'blether', 'a push after a failure');
    await a.sleep(1000);
    // The push: the failed connection is made again (not pinged, with no session to ping).
    wake();
    await notified('a push after a failure', 40000);
    check(log().includes('wake: connecting'), 'the push did not connect the failed connection');
    await until('the Disconnected notification to go', () => problems().length === 0, 20000);
    a.adb('shell', 'am', 'start', '-W', '-n', `${a.PACKAGE}/.MainActivity`);
    await attach();
    await setBackground(false);
  });

  await step('Quit from the connection notification writes the local history first', async () => {
    const profileId = settingsFile().open_profiles[0];
    await command('set_history', { profileId, on: true });
    await setBackground(true);
    a.key(3);
    await a.sleep(800);
    say('alice', '#blether', 'blether: kept before quitting');
    await notified('blether: kept before quitting');
    tapNode(await inShade(button('Quit')));
    await until('Blether to end', () => !pidOrNone(), 10000);
    collapseShade();
    check(a.adb('logcat', '-d', '-s', 'blether:V').includes('quitting'), 'Quit did not go through Rust');
    const dir = mkdtempSync(join(tmpdir(), 'blether-history-'));
    for (const f of ['history.db', 'history.db-wal']) {
      const bytes = execFileSync('adb', ['exec-out', 'run-as', a.PACKAGE, 'cat', `blether/${f}`], { maxBuffer: 256 * 1024 * 1024 });
      if (bytes.length) writeFileSync(join(dir, f), bytes);
    }
    const db = new DatabaseSync(join(dir, 'history.db'));
    const kept = db.prepare(`SELECT count(*) AS n FROM lines WHERE message LIKE '%kept before quitting%'`).get().n;
    db.close();
    check(kept === 1, `the line in the local history: ${kept}`);
    a.launch();
    await attach();
    await command('set_history', { profileId, on: false });
    await setBackground(false);
  });

  await step('connects when the phone starts, with no window; opening Blether shows that connection', async () => {
    const box = `document.querySelector('[data-setting="connect_on_boot"] input')`;
    await openSettings('Connection');
    await p.until(box, { what: 'the boot setting' });
    check(await p.js(`${box}.disabled`), 'connect on boot is offered without staying connected');
    a.key(4);
    await a.sleep(300);
    await setBackground(true);
    await openSettings('Connection');
    await p.js(`${box}.click()`);
    await a.sleep(1000);
    a.key(4);
    const bootPrefs = () => a.adb('shell', 'run-as', a.PACKAGE, 'cat', 'shared_prefs/boot.xml');
    check(/name="on" value="true"/.test(bootPrefs()), `boot prefs: ${bootPrefs()}`);
    p.close();
    p = null;

    a.adb('reboot');
    a.adb('wait-for-device');
    const until = async (what, f, timeout = 120000) => {
      const end = Date.now() + timeout;
      while (Date.now() < end) {
        try {
          if (f()) return;
        } catch {}
        await a.sleep(1000);
      }
      throw new Error(`timed out waiting for ${what}`);
    };
    await until('the phone to start', () => a.adb('shell', 'getprop', 'sys.boot_completed').trim() === '1');
    await until('Blether to start by itself', () => pidOrNone() && serviceRunning(), 60000);
    check(!foreground(), 'an activity opened when the phone started');
    const serviceText = () => a.adb('shell', `dumpsys notification --noredact | grep -E 'android\\.text=String \\((Connected|Connecting|Reconnecting)'`);
    await until('"Connected to WeeChat"', () => serviceText().includes('Connected to WeeChat'), 60000);
    say('alice', '#blether', 'blether: hello after the restart');
    await notified('blether: hello after the restart', 20000);
    check(!foreground(), 'an activity opened for the notification');

    const before = a.pid();
    a.adb('shell', 'am', 'start', '-W', '-n', `${a.PACKAGE}/.MainActivity`);
    await attach();
    check(a.pid() === before, 'opening Blether started a new process');
    check(!(await p.js(`!!document.querySelector('.kinds')`)), 'the connect screen instead of the connection');
    await p.until(`[...document.querySelectorAll('.timeline .row.c .message')].some(e => e.innerText.includes('hello after the restart')) ||
      [...document.querySelectorAll('.sidebar .item')].some(e => e.dataset.buffer === 'irc.ergo.#blether')`, { what: 'the connection in the window' });
    a.shot('after-boot');

    await openSettings('Connection');
    await p.js(`${box}.click()`);
    await a.sleep(1000);
    a.key(4);
    await setBackground(false);
    check(/name="on" value="false"/.test(bootPrefs()), `boot prefs after turning it off: ${bootPrefs()}`);
  });

  await step('connects over SSH, confirming the host key once', async () => {
    const serve = spawn(join(ROOT, 'target/debug/examples/serve'), ['--sshd'], { stdio: ['pipe', 'pipe', 'inherit'] });
    try {
      const lines = createInterface({ input: serve.stdout });
      const next = () => new Promise((ok) => lines.once('line', ok));
      const info = JSON.parse(await next());
      await p.js(`document.querySelector('.topbar .conn')?.click()`);
      await p.until(`[...document.querySelectorAll('button')].find(b => b.innerText.trim().toLowerCase() === 'new')`);
      await p.js(`[...document.querySelectorAll('button')].find(b => b.innerText.trim().toLowerCase() === 'new').click()`);
      await p.until(`document.querySelector('.kinds')`);
      await p.js(`[...document.querySelectorAll('.kind')].find(b => b.innerText.toUpperCase().includes('SSH')).click()`);
      await fill('SSH host', `${process.env.USER}@${a.HOST}`);
      await fill('SSH port', String(info.sshd.port));
      await fill('Remote relay socket', info.socket);
      await fill('Relay password', info.password);
      await click('[data-ssh-key-new]');
      const pub = await p.until(`document.querySelector('[data-public-key]')?.value`, { what: 'the new public key' });
      serve.stdin.write(`authorize ${pub}\n`);
      await next();
      await p.js(`document.querySelector('form.form').requestSubmit()`);
      const fp = await p.until(`document.querySelector('[data-host-key]')?.innerText`, { timeout: 30000, what: 'the host key question' });
      check(fp.replace(/=+$/, '') === info.sshd.host_key.replace(/=+$/, ''), `host key ${fp}, sshd has ${info.sshd.host_key}`);
      await click('[data-trust-host-key]');
      // Beside the relay's connection: both in the buffer list, both connected.
      await p.until(`document.querySelectorAll('.sidebar .conn-head .dot.connected').length === 2`, {
        timeout: 30000,
        what: 'the SSH connection beside the relay',
      });
      await p.until(`document.querySelectorAll('.sidebar .item[data-buffer="core.weechat"]').length === 2`, { what: 'buffers through the tunnel' });
      a.shot('ssh');
    } finally {
      serve.stdin.end();
    }
  });

  await step('notifications from before Blether restarted open and mark read their own buffers', async () => {
    a.key(3);
    await a.sleep(800);
    say('bob', 'blether', 'before the restart');
    const q = await notified('before the restart');
    say('alice', '#weechat', 'blether: also before the restart');
    const h = await notified('blether: also before the restart');
    // Known by connection and WeeChat's id, which outlast the process (not an app-wide id).
    check(q.id.includes('@') && h.id.includes('@'), `keys without a connection: ${q.id}, ${h.id}`);
    // Android ends the process, as it may in the background (the service may run: am kill
    // would not end it): the notifications stay.
    a.adb('shell', 'run-as', a.PACKAGE, 'kill', '-9', String(a.pid()));
    await until('the process to end', () => !pidOrNone());
    check(notifications().some((n) => n.id === q.id), 'the notification went with the process');
    tapNode(await inShade((n) => n.includes('text="before the restart"')));
    await a.sleep(1500);
    await attach();
    await p.until(`document.querySelector('.sidebar .item.active')?.dataset.buffer === 'irc.ergo.bob'`, { what: "bob's query shown after the restart" });
    await until("bob's notification to go", () => !notifications().some((n) => n.id === q.id));
    // The new run's sync keeps what is still unread, from before it too.
    a.key(3);
    await a.sleep(1500);
    check(notifications().some((n) => n.id === h.id), `the sync cleared one still unread: ${JSON.stringify(notifications())}`);
    tapNode(await inShade(button('Mark read')));
    await until('the notification to go after Mark read', () => !notifications().some((n) => n.id === h.id));
    collapseShade();
    const weechat = await relayApi('buffers/irc.ergo.%23weechat');
    const hot = (await relayApi('hotlist')).filter((x) => x.buffer_id === weechat.id);
    check(hot.length === 0, `#weechat is still in WeeChat's hotlist: ${JSON.stringify(hot)}`);
    a.adb('shell', 'am', 'start', '-W', '-n', `${a.PACKAGE}/.MainActivity`);
    await a.sleep(1500);
    await attach();
  });

  if (process.env.BLETHER_E2E_SLOW) {
    await step('disconnects after five minutes off screen and reconnects on return', async () => {
      a.key(3);
      p.close();
      p = null;
      await a.sleep(5 * 60000 + 15000);
      check(a.adb('logcat', '-d', '-s', 'blether:V').includes('off screen for 5 minutes'), 'no disconnect logged');
      a.adb('shell', 'am', 'start', '-n', `${a.PACKAGE}/.MainActivity`);
      await attach();
    });
  }

  console.log(`\n${passed} passed`);
  p?.close();
} catch (e) {
  if (!e?.reported) console.log(`  ✗ ${e?.stack ?? e}`);
  console.log(`\n${passed} passed, 1 failed`);
  p?.close();
  process.exit(1);
}
