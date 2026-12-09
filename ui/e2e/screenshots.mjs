// Screenshots of every theme for the README: the real app against the dev relay, with a
// conversation staged over real IRC (scripts/dev-relay.sh) by a few plain IRC clients.
//
//   scripts/dev-relay.sh start          # a fresh relay: no history from earlier runs
//   cargo tauri build --no-bundle
//   BLETHER_E2E_SCALE=2 BLETHER_E2E_SCREEN=1280x900 node ui/e2e/screenshots.mjs [dir]
//
// Writes theme-<id>.png and settings-themes-{abyss,light}.png into dir (default: a temporary
// folder). BLETHER_SHOTS_EXTRA=1 adds switcher-<id>, settings-theme-<id> (the theme's own
// section) and texture-<id>; BLETHER_SHOTS_TEXT=1.5 takes everything at that text size.
import { mkdtempSync, writeFileSync } from 'node:fs';
import { connect } from 'node:net';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import {
  bufferTitle,
  click,
  clickText,
  closeSettings,
  js,
  openSettings,
  reportFailure,
  setShotsDir,
  shot,
  sidebarItem,
  sleep,
  startApp,
  stopApp,
  type,
  until,
  windowSize,
} from './lib.mjs';

const RUN = join(process.env.XDG_RUNTIME_DIR ?? '/tmp', 'blether-dev');
const DIR = resolve(process.argv[2] ?? mkdtempSync(join(tmpdir(), 'blether-shots-')));
setShotsDir(DIR);
const config = mkdtempSync(join(tmpdir(), 'blether-shots-config-'));
const ENV = { XDG_CONFIG_HOME: config, BLETHER_SECRETS: 'file' };

/** A WeeChat command or message in a buffer of the main WeeChat (the app's), through its FIFO. */
const weechat = (buffer, line) => writeFileSync(join(RUN, 'main', 'fifo'), `${buffer} *${line}\n`);

/** A plain IRC client on the dev server (ergo, 127.0.0.1:16667). */
function ircClient(nick) {
  const sock = connect(16667, '127.0.0.1');
  let buf = '';
  const ready = new Promise((resolveReady, reject) => {
    sock.on('error', reject);
    sock.on('data', (d) => {
      buf += d;
      let i;
      while ((i = buf.indexOf('\r\n')) >= 0) {
        const line = buf.slice(0, i);
        buf = buf.slice(i + 2);
        if (line.startsWith('PING')) sock.write(`PONG${line.slice(4)}\r\n`);
        if (/^\S+ 001 /.test(line)) resolveReady();
        if (/^\S+ 433 /.test(line)) reject(new Error(`nick ${nick} is taken`));
      }
    });
  });
  sock.write(`NICK ${nick}\r\nUSER ${nick} 0 * :${nick}\r\n`);
  return {
    ready,
    raw: (l) => sock.write(`${l}\r\n`),
    say: (target, text) => sock.write(`PRIVMSG ${target} :${text}\r\n`),
    act: (target, text) => sock.write(`PRIVMSG ${target} :\x01ACTION ${text}\x01\r\n`),
    quit: () => sock.end('QUIT :bye\r\n'),
  };
}

const PEOPLE = ['mara', 'theo', 'ines', 'kofi', 'lena', 'ravi'];
const LOOKS = ['River', 'Constellation', 'Console', 'Threads', 'Riso', 'Abyss', 'Concrete', 'Ember', 'Cyber', 'Light', 'Dark'];

const crowd = Object.fromEntries(PEOPLE.map((n) => [n, ircClient(n)]));
try {
  await Promise.all(Object.values(crowd).map((c) => c.ready));
  // WeeChat's anti-flood would send the app user's lines one per 2 s, after everyone else's.
  weechat('irc.server.ergo', '/set irc.server.ergo.anti_flood 0');
  weechat('irc.server.ergo', '/join #design');
  for (const c of Object.values(crowd)) c.raw('JOIN #blether,#weechat,#design');
  await sleep(800);
  weechat('irc.server.ergo', '/mode #blether +oo mara ravi');
  weechat('irc.server.ergo', '/mode #blether +vv theo ines');
  weechat('irc.server.ergo', '/topic #blether A desktop client for WeeChat · release notes in the wiki · https://weechat.org');
  await sleep(1500);
  // Only the conversation in #blether: the joins, modes and topic change go (the topic stays).
  weechat('irc.ergo.#blether', '/buffer clear');
  await sleep(300);

  await startApp(ENV);
  await windowSize(1280, 880);
  console.log(`  device pixel ratio ${await js('return devicePixelRatio')}`);
  await until('connect form', () => js(`return !!document.querySelector('.kinds .kind.on')`));
  await type('input[placeholder="https://chat.example.org:9001"]', 'http://127.0.0.1:9900');
  await type('input[type="password"]', 'dev-password');
  // Typed keys lose Shift in the headless KWin: set the capitalised name from JS.
  await js(`const i = document.querySelector('.form input[placeholder="127.0.0.1:9900"]');
    i.value = 'Home relay'; i.dispatchEvent(new Event('input', { bubbles: true }));`);
  await click('.form button.primary');
  await until('sidebar', () => js(`return !!(${sidebarItem('irc.ergo.#blether')})`), 20000);
  await js(`${sidebarItem('irc.ergo.#blether')}.click()`);
  await until('#blether', async () => (await bufferTitle())?.includes('blether'));

  // The conversation, in the open buffer; activity elsewhere comes after it.
  const { mara, theo, ines, kofi, lena, ravi } = crowd;
  const me = (text) => weechat('irc.ergo.#blether', text);
  // Short enough to fit the view in every theme, so nothing floats over a cut-off first line.
  const lines = [
    () => theo.say('#blether', 'morning! did 0.3 land for everyone?'),
    () => mara.say('#blether', 'yep, the AppImage updated itself overnight'),
    () => ines.say('#blether', 'Ember is lovely for reading late, the warm palette really helps'),
    () => lena.say('#blether', 'is there a way to keep a half-written message when I switch buffers?'),
    () => me('drafts stay in their own buffer until you send them'),
    () => ines.act('#blether', 'switches to Riso to see the halftone sidebar'),
    () => kofi.say('#blether', 'CI is \x0303green\x03 on every target, \x02nice\x02'),
    () => mara.say('#blether', 'blether: could you post the release notes when you have a minute?'),
    () => me('sure, after lunch'),
    () => theo.say('#blether', 'thanks! the theme picker is a great touch'),
  ];
  for (const l of lines) {
    l();
    await sleep(350);
  }
  kofi.say('#weechat', 'weechat 4.10.5 is out, mostly relay fixes');
  ravi.say('#weechat', 'blether: the api relay handles reconnects much better now');
  lena.say('#design', 'new icon sketches are up for review');
  lena.say('#design', 'feedback welcome before Friday');
  theo.say('blether', 'got a minute later? want to show you something');
  await until('activity elsewhere', () => js(`return !!${sidebarItem('irc.ergo.#weechat')}.querySelector('.badge.hl')`));
  await until('the last line', () => js(`return document.querySelector('.timeline').textContent.includes('great touch')`));

  // BLETHER_SHOTS_TEXT=1.5: every theme at that text size (Settings → the theme → Everything).
  if (process.env.BLETHER_SHOTS_TEXT) {
    await openSettings();
    await click('.dialog.settings nav [data-section-link="Theme"]');
    await js(`const i = document.querySelector('.dialog.settings [data-setting="font_scale"] input'); i.value = arguments[0];
      i.dispatchEvent(new Event('input', { bubbles: true }));`, process.env.BLETHER_SHOTS_TEXT);
    await closeSettings();
  }
  for (const name of LOOKS) {
    await openSettings();
    await clickText('.dialog.settings nav button', 'Appearance');
    if (!(await clickText('.dialog.settings [data-setting="theme"] .look', name))) throw new Error(`no theme card ${name}`);
    await sleep(300);
    if (name === 'Abyss' || name === 'Light') await shot(`settings-themes-${name.toLowerCase()}`);
    await closeSettings();
    await js(`document.activeElement?.blur(); const t = document.querySelector('.timeline'); if (t) t.scrollTop = t.scrollHeight;`);
    await sleep(900);
    await shot(`theme-${name.toLowerCase()}`);
    // BLETHER_SHOTS_EXTRA=1: also the quick switch, and the theme's texture where it has one.
    if (process.env.BLETHER_SHOTS_EXTRA) {
      await click('.sidebar > .jump');
      await until('quick switch', () => js(`return !!document.querySelector('.dialog.switcher')`));
      await sleep(300);
      await shot(`switcher-${name.toLowerCase()}`);
      await js(`document.querySelector('.backdrop').click()`);
      await openSettings();
      await click('.dialog.settings nav [data-section-link="Theme"]');
      await sleep(200);
      const texture = '.dialog.settings [data-setting="texture"] input';
      if (await js(`return !!document.querySelector(arguments[0])`, texture)) {
        await shot(`settings-theme-${name.toLowerCase()}`);
        await click(texture);
        await closeSettings();
        await sleep(400);
        await shot(`texture-${name.toLowerCase()}`);
        await openSettings();
        await click('.dialog.settings nav [data-section-link="Theme"]');
        await sleep(200);
        await click(texture);
      }
      await closeSettings();
    }
    console.log(`  ✓ ${name}`);
  }
  console.log(`\nScreenshots in ${DIR}`);
  await stopApp();
} catch (e) {
  reportFailure(e);
  await stopApp();
  process.exitCode = 1;
} finally {
  for (const c of Object.values(crowd)) c.quit();
}
