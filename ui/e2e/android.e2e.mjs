// End-to-end test of the Android app on an emulator (or a phone with USB debugging), against
// real WeeChats on a real IRC server (scripts/dev-relay.sh, reached as 10.0.2.2 from the
// emulator). The page is driven over the WebView's DevTools, so it needs a debug build.
//
//   scripts/dev-relay.sh start
//   cargo build -p weechat-testkit --example serve
//   scripts/android.sh build --debug --apk --target x86_64      # or aarch64 for a phone
//   node ui/e2e/android.e2e.mjs [screenshot-dir]
//
// BLETHER_APK names another APK. The app's data on the device is cleared first.
// BLETHER_E2E_SLOW=1 also checks the disconnect after a minute off screen (75 s more).
import { execFileSync, spawn } from 'node:child_process';
import { existsSync } from 'node:fs';
import { join } from 'node:path';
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

/** Blether's notifications: [{ id, title, text }]. */
function notifications() {
  // Filtered on the device: the whole dump is large, and adb sometimes drops it.
  const dump = a.adb('shell', `dumpsys notification --noredact | grep -E 'NotificationRecord|android\\.(title|text)='`);
  const out = [];
  for (const rec of dump.split(/\n?\s*NotificationRecord\(/).slice(1)) {
    if (!rec.startsWith(`0x`) || !rec.includes(`pkg=${a.PACKAGE} `)) continue;
    const id = rec.match(/ id=(-?\d+) tag=buffer/)?.[1];
    if (!id) continue;
    out.push({ id, title: rec.match(/android\.title=String \((.*)\)/)?.[1], text: rec.match(/android\.text=String \((.*)\)/)?.[1] });
  }
  return out;
}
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

  await step('installs and starts on the connect screen', async () => {
    try {
      a.install(APK);
    } catch (e) {
      // A build signed with another key (a release over a debug build, or the reverse).
      if (!String(e.stderr ?? e).includes('INSTALL_FAILED_UPDATE_INCOMPATIBLE')) throw e;
      a.adb('uninstall', a.PACKAGE);
      a.install(APK);
    }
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
    a.shot('connected');
  });

  await step('the composer completes nicks with its button and sends', async () => {
    await click('.sidebar .item[data-buffer="irc.ergo.#blether"]');
    check((await p.js(`document.querySelector('.composer textarea').enterKeyHint`)) === 'send', 'enterkeyhint');
    await p.js(`(() => { const t = document.querySelector('.composer textarea'); t.focus(); t.value = 'ali';
      t.dispatchEvent(new Event('input', { bubbles: true })); t.setSelectionRange(3, 3); })()`);
    await click('[data-complete]');
    await p.until(`document.querySelector('.composer textarea').value === 'alice: '`, { what: 'completion to "alice: "' });
    await p.js(`(() => { const t = document.querySelector('.composer textarea'); t.value = 'alice: sent from android';
      t.dispatchEvent(new Event('input', { bubbles: true })); })()`);
    await click('.composer button.send');
    await p.until(`[...document.querySelectorAll('.timeline .row.c .message')].some(e => e.innerText.includes('sent from android'))`, {
      what: 'the sent line',
    });
  });

  await step('tapping a member opens a private chat; a long press opens its menu', async () => {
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

  await step('the spaces after the time and before the message change, and nicks can sit beside the time', async () => {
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
    const before = await gap();
    check(before > 20, `the theme's gap: ${before}`);
    const msgBefore = await msgGaps();
    const starts = () => p.js(`[...new Set([...document.querySelectorAll('.timeline .row.c .prefix + .message')].map(m => Math.round(m.getBoundingClientRect().left)))]`);
    // 2 px after the time and before the message: the nick column stays, so messages line up.
    await openSettings('Theme');
    await p.until(`document.querySelector('[data-setting="time_gap"] input')`, { what: 'the time gap slider' });
    await p.js(`(() => { const i = document.querySelector('[data-setting="time_gap"] input'); i.value = '2'; i.dispatchEvent(new Event('input', { bubbles: true })); })()`);
    await p.js(`(() => { const i = document.querySelector('[data-setting="nick_gap"] input'); i.value = '2'; i.dispatchEvent(new Event('input', { bubbles: true })); })()`);
    await a.sleep(500);
    a.key(4);
    await a.sleep(500);
    const msgColumn = await msgGaps();
    check(msgColumn.length && msgColumn.every((g) => Math.abs(g - 2) <= 1), `2 px before the message: ${msgColumn} (was ${msgBefore})`);
    check((await starts()).length === 1, `messages start at ${await starts()}`);
    // Nicks beside the time: each nick right after the time, each message right after its nick.
    await openSettings('Theme');
    await p.js(`document.querySelector('[data-setting="nick_left"] input').click()`);
    await a.sleep(500);
    a.key(4);
    await a.sleep(500);
    const after = await gap();
    check(after >= 0 && after <= 6, `with 2 px and nicks beside the time: ${after} (was ${before})`);
    const msgAfter = await msgGaps();
    check(msgAfter.length && msgAfter.every((g) => Math.abs(g - 2) <= 1), `2 px after each nick: ${msgAfter}`);
    const nicks = await p.js(`[...new Set([...document.querySelectorAll('.timeline .row.c:not(.hl) .prefix')].map(e => e.innerText.trim()).filter(Boolean))]`);
    if (nicks.length > 1) check((await starts()).length > 1, `messages still line up with nicks ${nicks}: ${await starts()}`);
    a.shot('time-gap');
    await openSettings('Theme');
    await p.js(`document.querySelector('[data-setting="time_gap"] button.reset').click()`);
    await p.js(`document.querySelector('[data-setting="nick_gap"] button.reset').click()`);
    await p.js(`document.querySelector('[data-setting="nick_left"] input').click()`);
    await a.sleep(500);
    a.key(4);
    await a.sleep(500);
    check(Math.abs((await gap()) - before) < 2, 'the reset did not bring the theme\'s gap back');
    check(JSON.stringify((await msgGaps()).map(Math.round)) === JSON.stringify(msgBefore.map(Math.round)), 'the reset did not bring the space before the message back');
  });

  await step('Settings hide what Android does not have', async () => {
    await openSettings('Appearance');
    const sections = await p.js(`[...document.querySelectorAll('[data-section-link]')].map(b => b.dataset.sectionLink)`);
    check(!sections.includes('Keyboard'), `sections: ${sections}`);
    check(!(await p.js(`!!document.querySelector('[data-setting="theme"]')`)), 'the theme picker is shown');
    a.shot('settings');
    a.key(4);
    await a.sleep(300);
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
    a.adb('shell', 'cmd', 'statusbar', 'expand-notifications');
    let node;
    for (let i = 0; i < 10 && !node; i++) {
      await a.sleep(700);
      a.adb('shell', 'uiautomator', 'dump', '/sdcard/ui.xml');
      node = [...a.adb('shell', 'cat', '/sdcard/ui.xml').matchAll(/<node [^>]*>/g)].map((m) => m[0]).find((n) => n.includes('text="a query from bob"'));
    }
    check(node, 'the notification is not in the shade');
    const [x1, y1, x2, y2] = node.match(/bounds="\[(\d+),(\d+)\]\[(\d+),(\d+)\]"/).slice(1).map(Number);
    a.tap((x1 + x2) / 2, (y1 + y2) / 2);
    await a.sleep(1500);
    await attach();
    await p.until(`document.querySelector('.sidebar .item.active')?.dataset.buffer === 'irc.ergo.bob'`, { what: "bob's query shown" });
  });

  await step('the saved password survives a restart', async () => {
    a.launch();
    await attach();
    check(!(await p.js(`!!document.querySelector('.password-ask')`)), 'asked for the password');
  });

  await step('an irc:// link from another app joins the channel', async () => {
    // The link's host is the relay's IRC server, so it is joined without asking.
    a.adb('shell', 'am', 'start', '-a', 'android.intent.action.VIEW', '-d', 'irc://127.0.0.1:16667/rustacean');
    await p.until(`document.querySelector('.sidebar .item.active')?.dataset.buffer === 'irc.ergo.#rustacean'`, { what: '#rustacean joined and shown' });
    relay('cmd', 'main', '/command -buffer irc.ergo.#rustacean * /part');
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
      await p.until(`[...document.querySelectorAll('.sidebar .item')].some(e => e.dataset.buffer === 'core.weechat')`, {
        timeout: 30000,
        what: 'buffers through the tunnel',
      });
      a.shot('ssh');
    } finally {
      serve.stdin.end();
    }
  });

  if (process.env.BLETHER_E2E_SLOW) {
    await step('disconnects after a minute off screen and reconnects on return', async () => {
      a.key(3);
      p.close();
      p = null;
      await a.sleep(75000);
      check(a.adb('logcat', '-d', '-s', 'blether:V').includes('off screen for a minute'), 'no disconnect logged');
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
