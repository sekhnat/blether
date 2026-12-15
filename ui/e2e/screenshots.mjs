// Screenshots of every theme for the README: the real app against the dev relay, with a
// conversation staged over real IRC (scripts/dev-relay.sh) by a few plain IRC clients.
//
//   scripts/dev-relay.sh start          # a fresh relay: no history from earlier runs
//   cargo tauri build --no-bundle --features test-hooks
//   BLETHER_E2E_SCALE=2 BLETHER_E2E_SCREEN=1280x900 node ui/e2e/screenshots.mjs [dir]
//
// Writes theme-<id>.png and settings-themes-{abyss,light}.png into dir (default: a temporary
// folder). BLETHER_SHOTS_EXTRA=1 adds switcher-<id>, settings-theme-<id> (the theme's own
// section) and texture-<id>; BLETHER_SHOTS_TEXT=1.5 takes everything at that text size.
import { mkdtempSync } from 'node:fs';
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
import { quitCrowd, stageActivity, stageConversation, stageCrowd } from './stage.mjs';

const DIR = resolve(process.argv[2] ?? mkdtempSync(join(tmpdir(), 'blether-shots-')));
setShotsDir(DIR);
const config = mkdtempSync(join(tmpdir(), 'blether-shots-config-'));
const ENV = { XDG_CONFIG_HOME: config, BLETHER_SECRETS: 'file' };

const LOOKS = ['River', 'Constellation', 'Console', 'Threads', 'Riso', 'Abyss', 'Concrete', 'Ember', 'Cyber', 'Light', 'Dark'];

const crowd = await stageCrowd();
try {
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
  await stageConversation(crowd);
  stageActivity(crowd);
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
  quitCrowd(crowd);
}
