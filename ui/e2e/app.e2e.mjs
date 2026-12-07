// End-to-end test of the real app (WebDriver via tauri-driver + WebKitWebDriver) against
// real WeeChats on a real IRC server (scripts/dev-relay.sh). No dependencies.
//
//   scripts/dev-relay.sh start
//   cargo tauri build --no-bundle
//   node ui/e2e/app.e2e.mjs [screenshot-dir]
import { execFileSync } from 'node:child_process';
import { mkdtempSync, readFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import {
  KEY,
  ROOT,
  bufferTitle,
  click,
  clickText,
  clearComposer,
  composerValue,
  js,
  passedCount,
  setShotsDir,
  shot,
  sidebarItem,
  sleep,
  startApp,
  step,
  stopApp,
  text,
  type,
  until,
} from './lib.mjs';

const DEV = join(ROOT, 'scripts/dev-relay.sh');
const RUN = join(process.env.XDG_RUNTIME_DIR ?? '/tmp', 'blether-dev');
const SHOTS = resolve(process.argv[2] ?? join(tmpdir(), 'blether-e2e'));
setShotsDir(SHOTS);
const config = mkdtempSync(join(tmpdir(), 'blether-e2e-config-'));

const dev = (...args) => execFileSync(DEV, args, { stdio: 'pipe' }).toString();
const ircLog = (who, buffer) => {
  try {
    return readFileSync(join(RUN, who, 'logs', `irc.ergo.${buffer}.weechatlog`), 'utf8');
  } catch {
    return '';
  }
};

// ---- run ----
try {
  await startApp({ XDG_CONFIG_HOME: config, BLETHER_SECRETS: 'file' });
  console.log(`Blether e2e — screenshots in ${SHOTS}`);

  await step('first run shows the connection form', async () => {
    await until('connect form', () => js(`return !!document.querySelector('.kinds .kind.on')`));
    await type('input[placeholder="https://chat.example.org:9001"]', 'http://127.0.0.1:9900');
    await type('input[type="password"]', 'dev-password');
    await type('.form input[placeholder="127.0.0.1:9900"]', 'Dev relay');
    await shot('01-connect');
    await click('.form button.primary');
  });

  await step('connects, syncs and lists IRC buffers by server', async () => {
    await until('sidebar', () => js(`return !!(${sidebarItem('irc.ergo.#blether')})`), 20000);
    const groups = await text('.sidebar .group-title');
    if (!groups.includes('ergo') || !groups.includes('WeeChat')) throw new Error(`groups: ${groups}`);
    const status = await text('.sidebar .meta small');
    if (!status[0].startsWith('Connected')) throw new Error(`status: ${status}`);
  });

  await step('shows the channel with topic and nicklist after live IRC traffic', async () => {
    await js(`${sidebarItem('irc.ergo.#blether')}.click()`);
    await until('#blether selected', async () => (await bufferTitle())?.includes('blether'));
    dev('chatter');
    await until('chatter lines', async () => (await text('.timeline .message')).some((t) => t.includes('can you check')));
    await until('topic', async () => (await text('.main header .topic'))[0]?.includes('Welcome to #blether'));
    const nicks = await text('.nicklist li button');
    for (const n of ['@alice', '@blether', '+bob'])
      if (!nicks.some((t) => t.replace(/\s+/g, '') === n)) throw new Error(`nicklist: ${nicks}`);
    await shot('02-channel');
  });

  await step('renders mIRC colors, links, actions and highlights', async () => {
    const red = await js(
      `return [...document.querySelectorAll('.timeline .message span')].find(s => s.textContent === 'red')?.getAttribute('style')`,
    );
    if (!red?.includes('--c-')) throw new Error(`red span style: ${red}`);
    const links = await text('.timeline .message a');
    if (!links.some((l) => l.startsWith('https://weechat.org/files/doc'))) throw new Error(`links: ${links}`);
    const action = await text('.timeline .row.action');
    if (!action.some((t) => t.includes('bob') && t.includes('looks at the nicklist'))) throw new Error(`action: ${action}`);
    const hl = await text('.timeline .row.hl');
    if (!hl.some((t) => t.includes('can you check'))) throw new Error(`highlights: ${hl}`);
  });

  await step('collapses part/join and shows a private query with a badge', async () => {
    await until('query buffer', () => js(`return !!(${sidebarItem('irc.ergo.bob')})`));
    const badge = await js(`return ${sidebarItem('irc.ergo.bob')}.querySelector('.badge')?.className`);
    if (!badge?.includes('priv')) throw new Error(`bob badge: ${badge}`);
    await until('#weechat unread badge', () => js(`return ${sidebarItem('irc.ergo.#weechat')}.querySelector('.badge')?.textContent`));
  });

  await step('sends a message that reaches another IRC client', async () => {
    const msg = `hello from Blether e2e ${Date.now()}`;
    await clearComposer();
    await type('.composer textarea', msg + KEY.enter);
    await until('own line', async () => (await text('.timeline .message')).some((t) => t === msg));
    if ((await composerValue()) !== '') throw new Error('composer not cleared');
    await until('alice received it', () => ircLog('alice', '#blether').includes(msg));
  });

  await step('Tab-completes nicks and commands through WeeChat', async () => {
    await clearComposer();
    await type('.composer textarea', 'ali' + KEY.tab);
    await until('nick completion', async () => (await composerValue()).startsWith('alice'));
    await clearComposer();
    await type('.composer textarea', '/hel' + KEY.tab);
    await until('command completion', async () => (await composerValue()) === '/help ');
    await clearComposer();
  });

  await step('Ctrl+K switcher jumps to a buffer and clears its unread state', async () => {
    await type('.composer textarea', KEY.ctrl + 'k' + KEY.none);
    await until('switcher', () => js(`return !!document.querySelector('.switcher input')`));
    await type('.switcher input', 'weech');
    await shot('03-switcher');
    await type('.switcher input', KEY.enter);
    await until('#weechat selected', async () => (await bufferTitle())?.includes('#weechat'));
    if ((await composerValue()) !== '') throw new Error(`Enter leaked into the composer: ${JSON.stringify(await composerValue())}`);
    await until('line from alice', async () => (await text('.timeline .message')).some((t) => t.includes('weechat 4.10 is out')));
    await until('badge cleared', () => js(`return !${sidebarItem('irc.ergo.#weechat')}.querySelector('.badge')`));
  });

  await step('a long buffer opens at the bottom (or at the unread marker)', async () => {
    await js(`[...document.querySelectorAll('.sidebar .item')].find(b => b.title === 'core.weechat').click()`);
    await until('core buffer', async () => (await bufferTitle()) === 'weechat');
    await sleep(400);
    const m = await js(`const t = document.querySelector('.timeline'), u = t.querySelector('.unread-marker');
      return { top: t.scrollTop, height: t.scrollHeight, client: t.clientHeight, marker: u ? u.offsetTop : null };`);
    const atBottom = m.height - m.top - m.client < 60;
    const atMarker = m.marker !== null && m.marker >= m.top && m.marker <= m.top + m.client;
    if (!atBottom && !atMarker) throw new Error(`scroll: ${JSON.stringify(m)}`);
    await shot('04-core-buffer');
  });

  await step('highlight elsewhere raises a highlight badge', async () => {
    dev('say', 'alice', '#blether', 'blether: are you there?');
    await until('hl badge', () => js(`return ${sidebarItem('irc.ergo.#blether')}.querySelector('.badge.hl')?.textContent`));
  });

  await step('settings switch theme and layout', async () => {
    await js(`${sidebarItem('irc.ergo.#blether')}.click()`);
    await until('#blether', async () => (await bufferTitle())?.includes('blether'));
    await click('.sidebar header [title^="Settings"]');
    await until('settings', () => js(`return !!document.querySelector('.seg')`));
    await clickText('.seg button', 'Light');
    await until('light theme', () => js(`return document.documentElement.dataset.theme === 'light'`));
    await js(`document.querySelector('.dialog.settings header .icon-btn').click()`);
    await sleep(300);
    await shot('05-light');
    await click('.sidebar header [title^="Settings"]');
    await until('settings', () => js(`return !!document.querySelector('.seg')`));
    await clickText('.seg button', 'Classic IRC');
    await clickText('.seg button', 'Dark');
    await js(`document.querySelector('.dialog.settings header .icon-btn').click()`);
    await until('compact', () => js(`return !!document.querySelector('.timeline.compact')`));
    await sleep(300);
    await shot('06-compact-dark');
    await click('.sidebar header [title^="Settings"]');
    await clickText('.seg button', 'Cozy');
    await clickText('.seg button', 'System');
    await js(`document.querySelector('.dialog.settings header .icon-btn').click()`);
  });

  await step('preferences are persisted by the backend', async () => {
    const saved = JSON.parse(readFileSync(join(config, 'blether/settings.json'), 'utf8'));
    if (saved.prefs.layout !== 'cozy' || saved.profiles[0]?.name !== 'Dev relay') throw new Error(JSON.stringify(saved));
    const secrets = JSON.parse(readFileSync(join(config, 'blether/secrets.json'), 'utf8'));
    if (!Object.values(secrets).includes('dev-password')) throw new Error('password not stored');
  });

  console.log(`\n${passedCount()} passed`);
  await stopApp();
} catch (e) {
  console.log(`\n${passedCount()} passed, 1 failed`);
  await stopApp();
  process.exit(1);
}
