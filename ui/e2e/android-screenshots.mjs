// Screenshots of the Android app for the README and the F-Droid listing: the real app on an
// emulator against the dev relay, with the conversation of the desktop screenshots staged over
// real IRC (stage.mjs). The page is driven over the WebView's DevTools, so it needs a debug build.
//
//   scripts/dev-relay.sh start          # a fresh relay: no history from earlier runs
//   scripts/android.sh build --debug --apk --target x86_64
//   node ui/e2e/android-screenshots.mjs [dir]
//
// Writes chat-cyber, buffers-cyber, themes and chat-river (a private chat), as PNG at the
// device's resolution, into dir (default: a temporary folder). The status bar is in SystemUI's
// demo mode (12:00, full signal and battery) while they are taken, and heads-up notifications
// are off. BLETHER_APK names another APK; the app's data on the device is cleared first.
import { existsSync, mkdtempSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import * as a from './android.mjs';
import { ROOT } from './lib.mjs';
import { quitCrowd, stageActivity, stageConversation, stageCrowd, weechat } from './stage.mjs';

const APK = process.env.BLETHER_APK ?? join(ROOT, 'src-tauri/gen/android/app/build/outputs/apk/universal/debug/app-universal-debug.apk');
const DIR = resolve(process.argv[2] ?? mkdtempSync(join(tmpdir(), 'blether-android-shots-')));
a.setShotsDir(DIR);

/** SystemUI's demo mode: a clean status bar. */
function demo(command, extras = {}) {
  a.adb('shell', 'am', 'broadcast', '-a', 'com.android.systemui.demo', '-e', 'command', command, ...Object.entries(extras).flatMap(([k, v]) => ['-e', k, v]));
}
function demoMode(on) {
  if (!on) return demo('exit');
  a.adb('shell', 'settings', 'put', 'global', 'sysui_demo_allowed', '1');
  demo('enter');
  demo('clock', { hhmm: '1200' });
  demo('network', { wifi: 'show', level: '4', fully: 'true' });
  demo('network', { mobile: 'show', datatype: 'none', level: '4', fully: 'true' });
  demo('battery', { level: '100', plugged: 'false' });
  demo('notifications', { visible: 'false' });
}

let p;
const click = (css) => p.js(`document.querySelector(${JSON.stringify(css)}).click()`);
async function fill(label, value) {
  const ok = await p.js(`(() => {
    const f = [...document.querySelectorAll('.field')].find(f => f.querySelector('span')?.innerText.toLowerCase().startsWith(${JSON.stringify(label.toLowerCase())}));
    const i = f?.querySelector('input'); if (!i) return false;
    i.value = ${JSON.stringify(value)}; i.dispatchEvent(new Event('input', { bubbles: true })); return true; })()`);
  if (!ok) throw new Error(`no field "${label}"`);
}
/** The messages scrolled to the end, with no focus (so no keyboard). */
async function settle() {
  await p.js(`(() => { document.activeElement?.blur(); const t = document.querySelector('.timeline'); if (t) t.scrollTop = t.scrollHeight; })()`);
  await a.sleep(900);
}
async function openSettings(section) {
  await click('button[aria-label="Buffers"]');
  await a.sleep(300);
  await click('.sidebar button[title^="Settings"]');
  await p.until(`document.querySelector('[data-section-link="${section}"]')`);
  await click(`[data-section-link="${section}"]`);
  await a.sleep(400);
}
async function theme(name) {
  await openSettings('Appearance');
  const ok = await p.js(`(() => { const l = [...document.querySelectorAll('[data-setting="theme"] .look')]
    .find(l => l.querySelector('.look-name')?.innerText.trim() === ${JSON.stringify(name)}); l?.click(); return !!l; })()`);
  if (!ok) throw new Error(`no theme card ${name}`);
  await a.sleep(500);
}

if (!existsSync(APK)) throw new Error(`no APK at ${APK}`);
a.adb('shell', 'cmd', 'statusbar', 'collapse');
try {
  a.adb('uninstall', a.PACKAGE);
} catch {}
a.install(APK);
a.launch({ clear: true });
a.adb('shell', 'pm', 'grant', a.PACKAGE, 'android.permission.POST_NOTIFICATIONS');

// Heads-up banners (the highlight in #blether) would cover the shots.
const headsUp = a.adb('shell', 'settings', 'get', 'global', 'heads_up_notifications_enabled').trim();
const setHeadsUp = (v) => a.adb('shell', 'settings', 'put', 'global', 'heads_up_notifications_enabled', v);
setHeadsUp('0');

const crowd = await stageCrowd();
try {
  p = await a.Page.connect();
  await p.until(`document.querySelector('.kinds')`, { what: 'the connect screen' });
  await fill('Relay address', `ws://${a.HOST}:9900`);
  await fill('Relay password', 'dev-password');
  await fill('Name', 'Home relay').catch(() => {});
  await p.js(`document.querySelector('form.form').requestSubmit()`);
  await p.until(`document.querySelector('.sidebar .item[data-buffer="irc.ergo.#blether"]')`, { timeout: 30000, what: 'the buffer list' });
  await click('.sidebar .item[data-buffer="irc.ergo.#blether"]');
  // #blether was cleared (stage.mjs): it has no lines yet.
  await p.until(`document.querySelector('.sidebar .item.active')?.dataset.buffer === 'irc.ergo.#blether'`, { what: '#blether open' });

  await stageConversation(crowd);
  stageActivity(crowd);
  await p.until(`document.querySelector('.timeline').textContent.includes('great touch')`, { what: 'the last line' });
  await p.until(`document.querySelector('.sidebar .item[data-buffer="irc.ergo.#weechat"] .badge.hl')`, { what: 'activity elsewhere' });
  // Under Xvfb the WebView never has focus: a touch (on what does nothing) tells Blether it is
  // looked at, so the buffer shown is read.
  await p.measure();
  await p.tap('.topbar .brand');
  await a.sleep(500);

  demoMode(true);
  await settle();
  a.shot('chat-cyber');
  console.log('  ✓ chat-cyber');

  await click('button[aria-label="Buffers"]');
  await a.sleep(900);
  a.shot('buffers-cyber');
  a.key(4);
  await a.sleep(500);
  console.log('  ✓ buffers-cyber');

  await openSettings('Appearance');
  a.shot('themes');
  a.key(4);
  await a.sleep(400);
  console.log('  ✓ themes');

  // River, in the private chat with theo (short enough for the screen in a roomier theme).
  await theme('River');
  a.key(4);
  await a.sleep(300);
  await click('.sidebar .item[data-buffer="irc.ergo.theo"]');
  await p.until(`document.querySelector('.sidebar .item.active')?.dataset.buffer === 'irc.ergo.theo'`, { what: 'the private chat' });
  const me = (text) => weechat('irc.ergo.theo', text);
  for (const l of [
    () => me('sure, what is it?'),
    () => crowd.theo.say('blether', 'River on my phone, with the buffer list a swipe away'),
    () => crowd.theo.say('blether', 'and notifications have a Reply button now'),
    () => me('replying without opening the app is the best part'),
    () => crowd.theo.say('blether', 'agreed \x02:)\x02'),
  ]) {
    l();
    await a.sleep(400);
  }
  await p.until(`document.querySelector('.timeline').textContent.includes('agreed')`, { what: 'the private chat lines' });
  await p.tap('.topbar .brand');
  await settle();
  a.shot('chat-river');
  console.log('  ✓ chat-river');

  console.log(`\nScreenshots in ${DIR}`);
} catch (e) {
  console.log(`  ✗ ${e.stack ?? e}`);
  try {
    a.shot('failure');
  } catch {}
  process.exitCode = 1;
} finally {
  setHeadsUp(headsUp === 'null' ? '1' : headsUp);
  demoMode(false);
  p?.close();
  quitCrowd(crowd);
}
