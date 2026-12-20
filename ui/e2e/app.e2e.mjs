// End-to-end test of the real app (WebDriver via tauri-driver + WebKitWebDriver) against
// real WeeChats on a real IRC server (scripts/dev-relay.sh). No dependencies.
//
//   scripts/dev-relay.sh start
//   cargo tauri build --no-bundle --features test-hooks
//   node ui/e2e/app.e2e.mjs [screenshot-dir]
import { execFileSync } from 'node:child_process';
import { createServer } from 'node:http';
import { existsSync, mkdtempSync, readFileSync, statSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import {
  APP,
  KEY,
  ROOT,
  displayEnv,
  closeSettings,
  openSettings,
  bufferTitle,
  click,
  clickText,
  clearComposer,
  composerValue,
  js,
  passedCount,
  press,
  reportFailure,
  restartApp,
  rightClick,
  serveUp1,
  setPref,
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
  windowSize,
  watchNotifications,
  runAsked,
} from './lib.mjs';

const DEV = join(ROOT, 'scripts/dev-relay.sh');
const RUN = join(process.env.XDG_RUNTIME_DIR ?? '/tmp', 'blether-dev');
const SHOTS = resolve(process.argv[2] ?? join(tmpdir(), 'blether-e2e'));
setShotsDir(SHOTS);
const config = mkdtempSync(join(tmpdir(), 'blether-e2e-config-'));

const SETTINGS = join(config, 'blether/settings.json');
const settings = () => JSON.parse(readFileSync(SETTINGS, 'utf8'));
/** Run a WeeChat command in a buffer of the main WeeChat (its FIFO). */
const weechat = (buffer, command) => writeFileSync(join(RUN, 'main', 'fifo'), `${buffer} *${command}\n`);
/** A relay API request to the main WeeChat, as another client would make it. */
const relayGet = (path) =>
  fetch(`http://127.0.0.1:9900${path}`, { headers: { Authorization: `Basic ${Buffer.from('plain:dev-password').toString('base64')}` } }).then((r) => r.json());
const inGroup = (group, name) => js(`return !!document.querySelector('.sidebar section[data-group=${JSON.stringify(group)}] .item[title=${JSON.stringify(name)}]')`);
const shownItems = () => js(`return [...document.querySelectorAll('.sidebar .item[data-buffer]')].map(b => b.title)`);
const isShown = (name) => js(`return !!(${sidebarItem(name)})`);

/** Media files for previews (F11), from a local server the app may reach (BLETHER_MEDIA_ALLOW). */
const MEDIA = await (async () => {
  const dir = join(ROOT, 'src-tauri/tests/fixtures/media');
  const types = { png: 'image/png', jpg: 'image/jpeg', gif: 'image/gif', mp4: 'video/mp4', opus: 'audio/ogg' };
  const log = [];
  const server = createServer((req, res) => {
    const name = req.url.split('?')[0].slice(1);
    log.push({ path: `/${name}`, range: !!req.headers.range });
    let body;
    try {
      body = readFileSync(join(dir, name.replace(/[/\\]/g, '')));
    } catch {
      res.writeHead(404).end();
      return;
    }
    const type = types[name.split('.').pop()] ?? 'application/octet-stream';
    const m = /^bytes=(\d+)-(\d*)$/.exec(req.headers.range ?? '');
    if (m) {
      const a = Number(m[1]);
      const b = Math.min(m[2] ? Number(m[2]) : body.length - 1, body.length - 1);
      res.writeHead(206, { 'Content-Type': type, 'Content-Range': `bytes ${a}-${b}/${body.length}`, 'Accept-Ranges': 'bytes' });
      res.end(body.subarray(a, b + 1));
    } else {
      res.writeHead(200, { 'Content-Type': type, 'Accept-Ranges': 'bytes' });
      res.end(body);
    }
  });
  await new Promise((r) => server.listen(0, '127.0.0.1', r));
  const port = server.address().port;
  server.unref();
  return {
    url: `http://127.0.0.1:${port}`,
    allow: `127.0.0.1:${port}`,
    hits: (path, rangeOnly = false) => log.filter((l) => l.path === path && (!rangeOnly || l.range)).length,
  };
})();
const ENV = { XDG_CONFIG_HOME: config, BLETHER_SECRETS: 'file', BLETHER_MEDIA_ALLOW: MEDIA.allow };
/** JS expression: the last timeline row whose message contains `t`. */
const lastRowWith = (t) =>
  `[...document.querySelectorAll('.timeline [data-anchor]')].reverse().find(r => r.querySelector('.message')?.textContent.includes(${JSON.stringify(t)}))`;
/** Choose the media preview mode in the settings dialog. */
async function setMediaMode(mode) {
  await openSettings();
  await clickText('.dialog.settings nav button', 'Media');
  await click(`.dialog.settings [data-setting="media_previews"] button[data-value="${mode}"]`);
  await until(`previews ${mode} saved`, () => settings().prefs.media_previews === mode);
  await closeSettings();
}
const CSS = join(config, 'blether/custom.css');
const sidebarOutline = () => js(`return getComputedStyle(document.querySelector('.sidebar')).outline`);

/** Set a text preference (font fields) in the Appearance section, as typed and committed. */
async function setText(key, value) {
  await openSettings();
  await clickText('.dialog.settings nav button', 'Appearance');
  await until(`${key} field`, () => js(`return !!document.querySelector('.dialog.settings [data-setting="${key}"] input')`));
  await js(`const i = document.querySelector('.dialog.settings [data-setting="${key}"] input');
    i.value = arguments[0]; i.dispatchEvent(new Event('change', { bubbles: true }));`, value);
  await until(`${key} saved`, () => settings().prefs[key] === value);
  await closeSettings();
}

/** A real 64×48 PNG (ImageMagick), base64. */
const PNG = execFileSync('magick', ['-size', '64x48', 'gradient:#2060ff-#ff8040', 'png:-']).toString('base64');
/** Paste the PNG into the composer the way the clipboard does (a File in a DataTransfer). */
const pastePng = () =>
  js(`const bytes = Uint8Array.from(atob(arguments[0]), (c) => c.charCodeAt(0));
    const dt = new DataTransfer();
    dt.items.add(new File([bytes], 'holiday.png', { type: 'image/png' }));
    const ta = document.querySelector('.composer textarea');
    ta.focus();
    ta.dispatchEvent(new ClipboardEvent('paste', { clipboardData: dt, bubbles: true, cancelable: true }));
    return dt.files.length;`, PNG);
/** Paste text into the composer the way the clipboard does; true when Blether held it back. */
const pasteText = (t) =>
  js(`const dt = new DataTransfer();
    dt.setData('text/plain', arguments[0]);
    const ta = document.querySelector('.composer textarea');
    ta.focus();
    const ev = new ClipboardEvent('paste', { clipboardData: dt, bubbles: true, cancelable: true });
    ta.dispatchEvent(ev);
    return ev.defaultPrevented;`, t);
let UP1 = null;
/** Links uploaded by the F12 steps (for the F11 preview step). */
const UPLOADED = {};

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
  UP1 = await serveUp1();
  let connectedAt = 0;
  await startApp(ENV);
  console.log(`Blether e2e — screenshots in ${SHOTS}`);

  await step('first run shows the connection form', async () => {
    await until('connect form', () => js(`return !!document.querySelector('.kinds .kind.on')`));
    // The page may be zoomed on the desktop (WCAG 1.4.4; Android keeps pinches out).
    const viewport = await js(`return document.querySelector('meta[name=viewport]').content`);
    if (/user-scalable=no|maximum-scale/.test(viewport)) throw new Error(`zoom forbidden: ${viewport}`);
    await type('input[placeholder="https://chat.example.org:9001"]', 'http://127.0.0.1:9900');
    await type('input[type="password"]', 'dev-password');
    await type('.form input[placeholder="127.0.0.1:9900"]', 'Dev relay');
    await shot('01-connect');
    await click('.form button.primary');
    connectedAt = Date.now();
  });

  await step('connects, syncs and lists IRC buffers by server', async () => {
    await until('sidebar', () => js(`return !!(${sidebarItem('irc.ergo.#blether')})`), 20000);
    const groups = await text('.sidebar .group-title');
    if (!groups.includes('ergo') || !groups.includes('WeeChat')) throw new Error(`groups: ${groups}`);
    const status = await text('.sidebar .meta small');
    if (!status[0].startsWith('Connected')) throw new Error(`status: ${status}`);
    await until('first message', () => js(`return !!document.querySelector('.timeline [data-line-id]')`), 20000);
    console.log(`    time to first message: ${Date.now() - connectedAt} ms`);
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

  await step('no serious accessibility problems on the main screen, in Settings, a menu, the quick switcher, dialogs or Mentions (axe) (B6, Q1)', async () => {
    // axe-core, run in the page: what it reports as serious or critical fails the step.
    const axeSource = readFileSync(join(ROOT, 'ui/node_modules/axe-core/axe.min.js'), 'utf8');
    if (!(await js('return !!window.axe'))) await js(`${axeSource}; return true;`);
    const problems = [];
    // The scheme the system asks for (CI's is light, a desktop's often dark); the other is
    // checked too, chosen in Settings.
    const systemLight = await js(`return matchMedia('(prefers-color-scheme: light)').matches`);
    let scheme = systemLight ? 'light' : 'dark';
    const audit = async (where) => {
      // Once what is opening has opened: a dialog popping in is see-through for a moment, and
      // axe reads its text as faint (Settings is loaded when first opened, on a slow runner
      // after the click). Endless animations (a spinner) are not waited for.
      await until(`${where}: still`, () =>
        js(`return document.getAnimations().every((a) => a.playState !== 'running' || a.effect?.getComputedTiming().endTime === Infinity)`),
      );
      // And any pop-in still under way ended, as axe would read it half see-through: on a slow
      // runner one can start after the check, or stay near its first frame well past its 160 ms.
      await sleep(250);
      const found = await js(`for (const a of document.getAnimations()) if (a.effect?.getComputedTiming().endTime !== Infinity) a.finish();
        return axe.run(document, { resultTypes: ['violations'] }).then((r) => r.violations
        .filter((v) => v.impact === 'serious' || v.impact === 'critical')
        .map((v) => ({ id: v.id, impact: v.impact, help: v.help, nodes: v.nodes.slice(0, 4).map((n) => n.target.join(' ') + ': ' + n.failureSummary) })))`);
      for (const f of found) problems.push({ where: `${where} (${scheme})`, ...f });
    };
    // Dialogs, each closed by a click on its backdrop (lib/dialog.ts `backdrop`).
    const closeByBackdrop = async (dialog) => {
      await js(`document.querySelector(arguments[0]).closest('.backdrop').click()`, dialog);
      await until(`${dialog} closed`, () => js(`return !document.querySelector(arguments[0])`, dialog));
    };
    // What is checked in each scheme, from #blether.
    const views = async () => {
      await audit('main screen');
      await openSettings();
      for (const section of ['Appearance', 'Notifications', 'Connection']) {
        await click(`[data-section-link="${section}"]`);
        await sleep(200);
        await audit(`Settings, ${section}`);
      }
      await closeSettings();
      // Opened from the page: a WebDriver right-click here makes later typing lose Shift.
      await js(`const el = document.querySelector('.sidebar .item[title="irc.ergo.#blether"]'), r = el.getBoundingClientRect();
        el.dispatchEvent(new MouseEvent('contextmenu', { bubbles: true, cancelable: true, clientX: r.x + 10, clientY: r.y + 5 }))`);
      await until('the buffer menu', () => js(`return !!document.querySelector('[role=menu]')`));
      await audit('a buffer menu');
      await click('[role=menu] [data-menu-item=copy-name]');
      await until('the menu closed', () => js(`return !document.querySelector('[role=menu]')`));
      // The quick switcher with its matches.
      await type('.composer textarea', KEY.ctrl + 'k' + KEY.none);
      await until('the switcher', () => js(`return !!document.querySelector('.switcher [role=option]')`));
      await audit('the quick switcher');
      await type('.switcher input', KEY.escape);
      await until('the switcher closed', () => js(`return !document.querySelector('.switcher')`));
      await js(`document.querySelector('[data-join-open]').click()`);
      await until('the join dialog', () => js(`return !!document.querySelector('[data-join]')`));
      await audit('the join dialog');
      await closeByBackdrop('[data-join]');
      await js(`document.querySelector('[data-channel-settings-open]').click()`);
      await until("the channel's settings", () => js(`return !!document.querySelector('[data-channel-settings]')`));
      await audit("a channel's settings");
      await closeByBackdrop('[data-channel-settings]');
    };
    const openMentionsView = async () => {
      await click('[data-mentions-entry]');
      await until('the Mentions view', () => js(`return !!document.querySelector('[data-mentions-view] [role=tabpanel]')`));
      await audit('Mentions');
      await js(`${sidebarItem('irc.ergo.#blether')}.click()`);
      await until('#blether again', async () => (await bufferTitle())?.includes('blether'));
    };
    await views();
    // The mentions count and the Latest button show only at times (a mention came; the view is
    // scrolled up): each run shows both, so that their colours are always checked. Once the
    // scripted chatter (dev-relay.sh) has ended with bob's private message, and its mention of
    // blether is counted; Latest in the core buffer, which is long enough to scroll.
    await until("the chatter's last line (bob's query)", () => js(`return !!document.querySelector('.sidebar .item[data-buffer="irc.ergo.bob"]')`));
    await until('the mentions count', () => js(`return !!document.querySelector('[data-mentions-count]')`));
    await js(`${sidebarItem('core.weechat')}.click()`);
    await until('the core buffer', async () => (await bufferTitle()) === 'weechat');
    await sleep(400);
    await js(`document.querySelector('.timeline').scrollTop = 0`);
    await until('the Latest button', () => js(`return !!document.querySelector('.jump-latest')`));
    await sleep(300); // its pop in
    await audit('the core buffer scrolled up, with the mentions count');
    // Opening Mentions marks them seen: after the count was checked.
    await openMentionsView();
    // The other scheme, then back to the system's.
    const other = systemLight ? 'Dark' : 'Light';
    const pickTheme = async (name, id) => {
      await openSettings();
      await click('[data-section-link="Appearance"]');
      await clickText('[data-setting="theme"] .look', name);
      // System sets none.
      await until(`the ${name} theme`, () => js(`return (document.documentElement.dataset.theme ?? null) === arguments[0]`, id));
      await closeSettings();
    };
    await pickTheme(other, other.toLowerCase());
    scheme = other.toLowerCase();
    await views();
    await openMentionsView();
    await pickTheme('System', null);
    if (problems.length) throw new Error(`accessibility problems:\n${JSON.stringify(problems, null, 1)}`);

    // A mention elsewhere is told to screen readers (joins and parts never are: format.test.ts).
    // After bob's private message (above), which would be told after this one on a slow machine.
    await sleep(500);
    const said = `blether: for the screen reader ${Date.now()}`;
    dev('say', 'alice', '#weechat', said);
    await until('the mention in the live region', () =>
      js(`return document.querySelector('[data-live-region]')?.textContent.startsWith(arguments[0])`, `Mention in #weechat from alice: ${said}`),
    );

    // Animations off: none plays, whatever the system says.
    await openSettings();
    await click('[data-section-link="Appearance"]');
    await click('[data-setting="motion"] [data-value="reduce"]');
    await until('animations off', () =>
      js(`const d = document.createElement('div'); d.style.transition = 'opacity 1s'; document.body.append(d);
        const t = parseFloat(getComputedStyle(d).transitionDuration); d.remove();
        return document.documentElement.dataset.motion === 'reduce' && t < 0.001`),
    );
    await click('[data-setting="motion"] [data-value="system"]');
    await until('as the system says', () => js(`return document.documentElement.dataset.motion === undefined`));
    await closeSettings();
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

  await step('formats a message: Ctrl+B on a selection, a colour from the panel, a preview', async () => {
    const id = Date.now();
    await clearComposer();
    await type('.composer textarea', `bold red ${id}`);
    await js(`const t = document.querySelector('.composer textarea'); t.focus(); t.setSelectionRange(0, 4);`);
    await type('.composer textarea', KEY.ctrl + 'b' + KEY.none);
    await until('bold codes', async () => (await composerValue()) === `\x02bold\x02 red ${id}`);
    await until('preview', () => js(`return !!document.querySelector('[data-format-preview] .b')`));
    await js(`document.querySelector('.composer textarea').setSelectionRange(7, 10);`);
    await click('[data-format]');
    await until('format panel', () => js(`return !!document.querySelector('[data-format-panel]')`));
    await click('[data-format-colour="4"]');
    await until('colour codes', async () => (await composerValue()) === `\x02bold\x02 \x0304red\x03 ${id}`);
    if (!(await js(`return document.activeElement === document.querySelector('.composer textarea')`))) throw new Error('the panel took the focus');
    await shot('03-format');
    await type('.composer textarea', KEY.escape);
    await until('panel closed', () => js(`return !document.querySelector('[data-format-panel]')`));
    await type('.composer textarea', KEY.enter);
    // WeeChat shows the own line formatted; the other client gets the text.
    await until('own line formatted', () =>
      js(`const r = ${lastRowWith(String(id))}; return !!r?.querySelector('.message .b') && [...r.querySelectorAll('.message span')].some(s => s.textContent === 'red' && s.style.color)`),
    );
    await until('alice received it', () => ircLog('alice', '#blether').includes(`bold red ${id}`));
  });

  await step('Tab-completes nicks and commands through WeeChat', async () => {
    await clearComposer();
    await type('.composer textarea', 'ali' + KEY.tab);
    await until('nick completion', async () => (await composerValue()).startsWith('alice'));
    await clearComposer();
    await type('.composer textarea', '/hel' + KEY.tab);
    await until('command completion', async () => (await composerValue()) === '/help ');
    await clearComposer();
    // Shift+Tab leaves the message box backwards (keyboard navigation), completing nothing.
    await type('.composer textarea', 'ali' + KEY.shift + KEY.tab + KEY.none);
    await until('focus out of the message box', () => js(`return document.activeElement !== document.querySelector('.composer textarea')`));
    await sleep(500);
    if ((await composerValue()) !== 'ali') throw new Error(`Shift+Tab completed: ${JSON.stringify(await composerValue())}`);
    await clearComposer();
  });

  await step('a dialog keeps Tab inside it, and gives the focus back when it closes (Q1)', async () => {
    const opener = '.sidebar header [title^="Settings"]';
    await js(`document.querySelector(arguments[0]).focus()`, opener);
    await press(KEY.enter);
    await until('settings dialog', () => js(`return !!document.querySelector('.dialog.settings')`));
    if ((await js(`return document.querySelector('.dialog.settings').getAttribute('aria-modal')`)) !== 'true') throw new Error('not marked modal');
    // Its first and last controls, as lib/dialog.ts finds them.
    const ends = `const all = [...document.querySelectorAll('.dialog.settings :is(a[href], button:not([disabled]), input:not([disabled]):not([type="hidden"]), select:not([disabled]), textarea:not([disabled]), summary, [tabindex]:not([tabindex="-1"]))')].filter((e) => e.getClientRects().length > 0);`;
    const isEnd = (which) => js(`${ends} return document.activeElement === all[${which === 'first' ? 0 : 'all.length - 1'}]`);
    await js(`${ends} all[0].focus()`);
    await press(KEY.shift, KEY.tab);
    await until('Shift+Tab from the first control goes round to the last', () => isEnd('last'));
    await press(KEY.tab);
    await until('Tab from the last goes round to the first', () => isEnd('first'));
    await press(KEY.escape);
    await until('settings closed', () => js(`return !document.querySelector('.dialog.settings')`));
    await until('the focus back on the Settings button', () => js(`return document.activeElement === document.querySelector(arguments[0])`, opener));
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

  await step('names and roles: the switcher a combobox with its options, the current buffer marked, the topic opened from the keyboard, the Mentions tabs and their panel (Q1)', async () => {
    // The switcher: a field that names the option chosen with the arrows.
    await type('.composer textarea', KEY.ctrl + 'k' + KEY.none);
    await until('switcher', () => js(`return !!document.querySelector('.switcher input')`));
    await type('.switcher input', 'b');
    const chosen = () =>
      js(`const i = document.querySelector('.switcher input'), l = document.getElementById(i.getAttribute('aria-controls'));
          const o = document.getElementById(i.getAttribute('aria-activedescendant'));
          return { role: i.getAttribute('role'), list: l?.getAttribute('role'), option: o?.getAttribute('role'), selected: o?.getAttribute('aria-selected'),
                   inList: !!o && !!l?.contains(o), index: [...document.querySelectorAll('.switcher [role=option]')].indexOf(o),
                   others: document.querySelectorAll('.switcher [role=option][aria-selected=true]').length }`);
    let c = await chosen();
    if (c.role !== 'combobox' || c.list !== 'listbox' || c.option !== 'option' || c.selected !== 'true' || !c.inList || c.index !== 0 || c.others !== 1)
      throw new Error(`switcher: ${JSON.stringify(c)}`);
    await type('.switcher input', KEY.down);
    await until('the second option chosen', async () => (c = await chosen()).index === 1 && c.others === 1);
    await type('.switcher input', KEY.escape);
    await until('switcher closed', () => js(`return !document.querySelector('.switcher')`));
    // The buffer shown is the sidebar's current page, and only it.
    const current = () => js(`return [...document.querySelectorAll('.sidebar [aria-current=page]')].map((e) => e.getAttribute('title'))`);
    await until('#weechat current', async () => JSON.stringify(await current()) === JSON.stringify(['irc.ergo.#weechat']));
    // The topic (#blether's): shown in full from the keyboard as well as by a click.
    await js(`${sidebarItem('irc.ergo.#blether')}.click()`);
    await until('#blether', async () => (await bufferTitle())?.includes('blether'));
    await js(`document.querySelector('[data-topic-toggle]').focus()`);
    await press(KEY.enter);
    await until('topic open', () => js(`return !!document.querySelector('.main header .topic.open') && document.querySelector('[data-topic-toggle]').getAttribute('aria-expanded') === 'true'`));
    await press(KEY.enter);
    await until('topic shortened', () => js(`return !document.querySelector('.main header .topic.open')`));
    // Mentions: the list is the panel of the tab selected, with no heading inside a tab.
    await click('[data-mentions-entry]');
    await until('Mentions view', () => js(`return !!document.querySelector('[data-mentions-view]')`));
    await until('Mentions current', () =>
      js(`const c = document.querySelectorAll('.sidebar [aria-current=page]'); return c.length === 1 && c[0].hasAttribute('data-mentions-entry')`),
    );
    const panel = () =>
      js(`const p = document.querySelector('[data-mentions-view] [role=tabpanel]'), t = p && document.getElementById(p.getAttribute('aria-labelledby'));
          return { tab: t?.dataset.mentionsTab, selected: t?.getAttribute('aria-selected'), controls: t?.getAttribute('aria-controls') === p?.id,
                   headingInTab: !!document.querySelector('[role=tab] h1, [role=tab] h2') }`);
    const m = await panel();
    if (m.tab !== 'mentions' || m.selected !== 'true' || !m.controls || m.headingInTab) throw new Error(`mentions: ${JSON.stringify(m)}`);
    await js(`${sidebarItem('irc.ergo.#weechat')}.click()`);
    await until('#weechat again', async () => (await bufferTitle())?.includes('#weechat'));
  });

  /** Open a buffer from the sidebar and wait until it is shown. */
  const openBuffer = async (name, title) => {
    await js(`${sidebarItem(name)}.click()`);
    await until(`${name} selected`, async () => (await bufferTitle())?.includes(title));
    await sleep(150);
  };
  const expectComposer = async (where, want) => {
    const got = await composerValue();
    if (got !== want) throw new Error(`composer in ${where}: ${JSON.stringify(got)}, expected ${JSON.stringify(want)}`);
  };

  await step('a draft stays in its own buffer, and is gone once sent', async () => {
    const sent = `draft for weechat ${Date.now()}`;
    await openBuffer('irc.ergo.#blether', 'blether');
    await clearComposer();
    await type('.composer textarea', 'draft for blether');
    await openBuffer('irc.ergo.#weechat', '#weechat');
    await expectComposer('#weechat', '');
    await type('.composer textarea', sent);
    await openBuffer('irc.ergo.#blether', 'blether');
    await expectComposer('#blether', 'draft for blether');
    await openBuffer('irc.ergo.#weechat', '#weechat');
    await expectComposer('#weechat', sent);
    await type('.composer textarea', KEY.enter);
    await until('sent', async () => (await text('.timeline .message')).some((t) => t === sent));
    await until('alice received it', () => ircLog('alice', '#weechat').includes(sent));
    await openBuffer('core.weechat', 'weechat');
    await openBuffer('irc.ergo.#weechat', '#weechat');
    await expectComposer('#weechat after sending', '');
    await openBuffer('irc.ergo.#blether', 'blether');
    await clearComposer();
  });

  await step('a message sent at once is not kept as the draft when the window is hidden next', async () => {
    const sent = `sent then hidden ${Date.now()}`;
    await openBuffer('irc.ergo.#weechat', '#weechat');
    await clearComposer();
    // Typed and sent within the half second before a draft is kept, then the window hidden
    // (to the tray): what was waiting to be kept is the message sent, never kept.
    await type('.composer textarea', sent + KEY.enter);
    const hide = (hidden) =>
      js(`Object.defineProperty(document, 'hidden', { configurable: true, get: () => ${hidden} });
        document.dispatchEvent(new Event('visibilitychange'));`);
    await hide(true);
    await hide(false);
    await js(`delete document.hidden`);
    await until('sent', async () => (await text('.timeline .message')).some((t) => t === sent));
    await sleep(700);
    await openBuffer('core.weechat', 'weechat');
    await openBuffer('irc.ergo.#weechat', '#weechat');
    await expectComposer('#weechat after hiding', '');
    await openBuffer('irc.ergo.#blether', 'blether');
  });

  await step('the empty message box fits one line again after being fitted while narrow (as after a time in the tray)', async () => {
    const height = () => js(`return document.querySelector('.composer textarea').offsetHeight`);
    const one = await height();
    // Fitted while narrow (a font loading fits it), the placeholder wraps into many lines.
    await js(`document.querySelector('.composer textarea').style.maxWidth = '30px'`);
    await sleep(200);
    await js(`document.fonts.dispatchEvent(new Event('loadingdone'))`);
    await until('the narrow box taller', async () => (await height()) > one * 2);
    await js(`document.querySelector('.composer textarea').style.maxWidth = ''`);
    await until('one line again with its width back', async () => (await height()) === one);
  });

  await step('the switcher finds commands and people: a /command goes to the message box unsent, a nick to its buffer with a mention (G13)', async () => {
    const openSwitcher = async () => {
      await type('.composer textarea', KEY.ctrl + 'k' + KEY.none);
      await until('switcher', () => js(`return !!document.querySelector('.switcher input')`));
    };
    await openBuffer('irc.ergo.#blether', 'blether');
    await clearComposer();
    await openSwitcher();
    await type('.switcher input', '/joi');
    await until('/join offered by WeeChat', () =>
      js(`const rows = [...document.querySelectorAll('.switcher [data-palette]')];
        return rows.length > 0 && rows.every(r => r.dataset.palette === 'command') && rows[0].querySelector('.label').textContent === '/join'`),
    );
    await shot('03b-palette-command');
    await type('.switcher input', KEY.enter);
    await until('/join in the message box', async () => (await composerValue()) === '/join ');
    if (!(await bufferTitle())?.includes('blether')) throw new Error('a command changed the buffer');
    await clearComposer();

    // alice speaks in #blether; from #weechat, her name leads there with a mention ready.
    // (A query with her, from an earlier run, would be where it leads: close it first.)
    weechat('irc.ergo.alice', '/buffer close');
    await until('no query with alice', async () => !(await isShown('irc.ergo.alice')));
    const id = Date.now();
    dev('say', 'alice', '#blether', `palette ${id}`);
    await until('the line reached WeeChat', () => ircLog('main', '#blether').includes(`palette ${id}`));
    await openBuffer('irc.ergo.#weechat', '#weechat');
    await clearComposer();
    await openSwitcher();
    await type('.switcher input', 'alice');
    await until('alice offered', () => js(`const r = document.querySelector('.switcher [data-palette]'); return r?.dataset.palette === 'person' && r.querySelector('.label').textContent === 'alice'`));
    await shot('03c-palette-person');
    await type('.switcher input', KEY.enter);
    await until('#blether selected', async () => (await bufferTitle())?.includes('blether'));
    await until('mention ready', async () => (await composerValue()) === 'alice: ');
    await clearComposer();
  });

  // After the switcher steps: the commands sent here give WeeChat's core buffer activity.
  await step('emoji: a :shortcode is suggested as it is typed, and the picker puts one at the caret (B5)', async () => {
    await openBuffer('irc.ergo.#blether', 'blether');
    await clearComposer();
    await type('.composer textarea', 'nice :thumbsu');
    await until('👍 suggested', () => js(`return !!document.querySelector('[data-emoji-suggestions] [data-emoji="👍"]')`));
    await type('.composer textarea', KEY.tab);
    await until('the shortcode replaced', async () => (await composerValue()) === 'nice 👍');
    await click('[data-emoji-picker]');
    await until('the picker', () => js(`return !!document.querySelector('[data-emoji-panel]')`));
    await type('[data-emoji-panel] .search', 'crab');
    await until('🦀 found', () => js(`return !!document.querySelector('[data-emoji-panel] [data-emoji="🦀"]')`));
    await shot('05-emoji-picker');
    await click('[data-emoji-panel] [data-emoji="🦀"]');
    await until('🦀 in the box, the picker closed', async () => (await composerValue()) === 'nice 👍🦀' && !(await js(`return !!document.querySelector('[data-emoji-panel]')`)));
    // Used last: first among the recent ones.
    await click('[data-emoji-picker]');
    await until('recent emoji', () => js(`return document.querySelector('[data-emoji-recent] [data-emoji]')?.dataset.emoji === '🦀'`));
    await type('[data-emoji-panel] .search', KEY.escape);
    await until('the picker closed', () => js(`return !document.querySelector('[data-emoji-panel]')`));
    await clearComposer();
  });

  await step('a /command is suggested as it is typed; dangerous ones ask first, Cancel keeps them', async () => {
    const suggested = () => text('[data-command-suggestions] [data-command] .name');
    const dialog = () => js(`return document.querySelector('.dialog.confirm h2')?.textContent ?? null`);
    await openBuffer('irc.ergo.#blether', 'blether');
    await clearComposer();
    await type('.composer textarea', '/jo');
    await until('suggestions for /jo', async () => (await suggested()).includes('/join'));
    // WeeChat's help for the suggestion selected (the first), then for the command typed.
    const help = () => js(`const h = document.querySelector('[data-command-help]'); return h ? h.dataset.commandHelp + ' ' + h.textContent : null`);
    await until("/join's help under the list", async () => /^join .*<channel1>.*join a channel/s.test((await help()) ?? ''));
    await type('.composer textarea', KEY.tab);
    await until('the suggestion taken', async () => (await composerValue()) === '/join ');
    await until('no suggestions after the command word', async () => (await suggested()).length === 0);
    await until("/join's syntax while its arguments are typed", async () => ((await help()) ?? '').startsWith('join '));
    await shot('05-command-help');
    await type('.composer textarea', KEY.escape);
    await until('the help hidden', async () => (await help()) === null);
    // A bare / lists the commands; those that can ask are marked; Escape hides the list.
    await clearComposer();
    await type('.composer textarea', '/');
    await until('every command', async () => (await suggested()).length >= 20);
    await type('.composer textarea', 'qu');
    await until('/quit marked', () =>
      js(`return document.querySelector('[data-command-suggestions] [data-command="/quit"] .asks')?.textContent === 'asks first'`),
    );
    await shot('05a-command-suggestions');
    await type('.composer textarea', KEY.escape);
    await until('the list hidden', async () => (await suggested()).length === 0);
    await type('.composer textarea', 'it');
    await sleep(400);
    // "/quit" typed out: Enter sends (asks), it does not take a suggestion.
    await type('.composer textarea', KEY.enter);
    await until('the question', async () => (await dialog()) === 'Run /quit?');
    await shot('05b-command-asks');
    await click('.dialog.confirm .actions button:not([data-confirm-ok])');
    await until('the dialog closed', async () => (await dialog()) === null);
    if ((await composerValue()) !== '/quit') throw new Error(`text not kept: ${await composerValue()}`);
    // Run sends it.
    await clearComposer();
    await type('.composer textarea', '/alias del blether_e2e_none' + KEY.enter);
    await until('the question', async () => (await dialog()) === 'Run /alias?');
    await click('.dialog.confirm [data-confirm-ok]');
    await until('sent', async () => (await dialog()) === null && (await composerValue()) === '');
    // Harmless forms do not ask.
    await type('.composer textarea', '/upgrade -save' + KEY.enter);
    await until('sent at once', async () => (await composerValue()) === '');
    if (await dialog()) throw new Error('/upgrade -save asked');
    // WeeChat announced an upgrade but went on: the status stops saying it restarts.
    const restarting = () => js(`return document.body.innerText.toLowerCase().includes('restarting')`);
    await until('the restart announced', restarting, 5000).catch(() => {});
    await until('the status back to connected', async () => !(await restarting()), 20000);
  });

  await step('many lines ask first: Cancel keeps the text, Send as N sends each line; 0 never asks (G10)', async () => {
    await openBuffer('irc.ergo.#blether', 'blether');
    await clearComposer();
    const id = Date.now();
    const lines = (tag, n) => Array.from({ length: n }, (_, i) => `${tag} ${id} line ${i + 1}/${n}`).join('\n');
    const sheetShown = () => js(`return !!document.querySelector('[data-paste-sheet]')`);
    const noSheet = async (what) => {
      await sleep(500);
      if (await sheetShown()) throw new Error(`paste sheet for ${what}`);
    };
    // ergo offers IRCv3 multiline, so WeeChat sends a pasted text as one message there and the
    // guard stays out of the way. Turn it off for #blether, as on a server without it. The relay
    // reports no change of input_multiline: a local variable makes it send the buffer again.
    const multiline = (on) => {
      weechat('irc.ergo.#blether', `/buffer set input_multiline ${on ? 1 : 0}`);
      weechat('irc.ergo.#blether', on ? '/buffer delvar e2e_multiline' : `/buffer setvar e2e_multiline ${Date.now()}`);
    };
    if (await pasteText(lines('multi', 6))) throw new Error('pasted lines held back on a multiline buffer');
    await noSheet('a multiline buffer');
    multiline(false);
    // A synthesized paste only reaches the handler: nothing is inserted when it is not held back.
    const six = lines('paste', 6);
    await until('6 pasted lines held back', () => pasteText(six));
    await until('paste sheet', sheetShown);
    if (!(await text('[data-paste-sheet] h2'))[0].includes('6 lines')) throw new Error('sheet does not count 6 lines');
    await shot('05k-paste-sheet');
    await click('[data-paste-sheet] [data-paste-cancel]');
    await until('text kept in the composer', async () => (await composerValue()) === six);
    if (ircLog('alice', '#blether').includes(`paste ${id}`)) throw new Error('sent although cancelled');
    // Sending it asks again; Send as 6 sends every line.
    await type('.composer textarea', KEY.enter);
    await until('sheet on send', sheetShown);
    await click('[data-paste-sheet] [data-paste-send]');
    await until('alice received all 6 lines', () => {
      const log = ircLog('alice', '#blether');
      return [1, 2, 3, 4, 5, 6].every((i) => log.includes(`paste ${id} line ${i}/6`));
    });
    await until('composer cleared', async () => (await composerValue()) === '');
    // At the threshold, nothing is asked.
    if (await pasteText(lines('five', 5))) throw new Error('5 pasted lines were held');
    await noSheet('5 lines');
    // 0 = never ask.
    await openSettings();
    await clickText('.dialog.settings nav button', 'Messages');
    const setLines = async (n) => {
      await js(`const i = document.querySelector('.dialog.settings [data-setting="paste_confirm_lines"] input');
        i.value = arguments[0]; i.dispatchEvent(new Event('change', { bubbles: true }));`, String(n));
      await until(`paste_confirm_lines ${n} saved`, () => settings().prefs.paste_confirm_lines === n);
    };
    await setLines(0);
    await closeSettings();
    if (await pasteText(lines('never', 8))) throw new Error('pasted lines were held with the setting at 0');
    await noSheet('the setting at 0');
    await openSettings();
    await clickText('.dialog.settings nav button', 'Messages');
    await setLines(5);
    await closeSettings();
    multiline(true);
    await clearComposer();
  });

  await step('a clicked member opens a private chat; Mention puts the nick into that buffer’s composer only, once', async () => {
    await openBuffer('irc.ergo.#blether', 'blether');
    await clearComposer();
    const activeName = () => js(`return document.querySelector('.sidebar .item.active')?.title ?? null`);
    await js(`[...document.querySelectorAll('.nicklist li button')].find(b => b.textContent.replace(/\\s+/g, '') === '@alice').click()`);
    await until('query with alice selected', async () => (await activeName()) === 'irc.ergo.alice');
    // Clicked again from the channel: the open chat is selected, not opened twice.
    await openBuffer('irc.ergo.#blether', 'blether');
    await js(`[...document.querySelectorAll('.nicklist li button')].find(b => b.textContent.replace(/\\s+/g, '') === '@alice').click()`);
    await until('query selected again', async () => (await activeName()) === 'irc.ergo.alice');
    await openBuffer('irc.ergo.#blether', 'blether');
    await rightClick('.nicklist [data-nick="alice"]');
    await until('Mention in the menu', () => js(`return !!document.querySelector('[role=menu] [data-menu-item="nick-mention"]')`));
    await click('[role=menu] [data-menu-item="nick-mention"]');
    await until('mention', async () => (await composerValue()) === 'alice: ');
    await openBuffer('irc.ergo.#weechat', '#weechat');
    await expectComposer('#weechat', '');
    await openBuffer('core.weechat', 'weechat');
    await expectComposer('core.weechat', '');
    await openBuffer('irc.ergo.#blether', 'blether');
    await expectComposer('#blether', 'alice: ');
    // A nick clicked in the #weechat timeline goes into #weechat only.
    await openBuffer('irc.ergo.#weechat', '#weechat');
    await until('alice in the timeline', () => js(`return [...document.querySelectorAll('.timeline button.nick')].some(b => b.textContent.trim() === 'alice')`));
    await js(`[...document.querySelectorAll('.timeline button.nick')].reverse().find(b => b.textContent.trim() === 'alice').click()`);
    await until('timeline mention', async () => (await composerValue()) === 'alice: ');
    await openBuffer('core.weechat', 'weechat');
    await expectComposer('core.weechat', '');
    await openBuffer('irc.ergo.#blether', 'blether');
    await expectComposer('#blether', 'alice: ');
    await clearComposer();
    await openBuffer('irc.ergo.#weechat', '#weechat');
    await clearComposer();
    await openBuffer('irc.ergo.#blether', 'blether');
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

  await step('notifications per buffer: never silences a highlight while its badge still rises; every message notifies plain lines (G12)', async () => {
    await openBuffer('irc.ergo.#blether', 'blether');
    const target = 'irc.ergo.#weechat';
    const pid = settings().profiles[0].id;
    const saved = () => settings().notify_overrides?.[pid]?.[target];
    const choose = async (id) => {
      await rightClick(`.sidebar .item[title="${target}"]`);
      await until('buffer menu', () => js(`return !!document.querySelector('[role=menu] [data-menu-item=${id}]')`));
      await click(`[role=menu] [data-menu-item=${id}]`);
      // WebDriver's right-click also sends a left click (button 0), which selects the buffer:
      // go back, so that its new lines stay unread.
      await openBuffer('irc.ergo.#blether', 'blether');
    };
    const hlBadge = () => js(`return ${sidebarItem(target)}.querySelector('.badge.hl')?.textContent ?? ''`);
    const mon = watchNotifications();
    try {
      await choose('notify-never');
      await until('saved as muted', () => saved() === 'mute');
      await rightClick(`.sidebar .item[title="${target}"]`);
      await until('the choice is checked', () => js(`return !!document.querySelector('[role=menu] [data-menu-item=notify-never] svg')`));
      await shot('05p-notify-menu');
      await js(`document.querySelector('[role=menu]').dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }))`);
      await until('menu closed', () => js(`return !document.querySelector('[role=menu]')`));
      await openBuffer('irc.ergo.#blether', 'blether');
      const id = Date.now();
      const before = await hlBadge();
      dev('say', 'alice', '#weechat', `blether: muted ${id}`);
      await until('the highlight badge still rises', async () => (await hlBadge()) !== before);
      await sleep(1500);
      if (mon.output().includes(`muted ${id}`)) throw new Error('notified in a muted buffer');

      await choose('notify-always');
      await until('saved as always', () => saved() === 'always');
      dev('say', 'alice', '#weechat', `plain line ${id}`);
      await until('a plain message notifies', () => mon.output().includes(`plain line ${id}`));

      await choose('notify-default');
      await until('back to the settings', () => saved() === undefined);
      dev('say', 'alice', '#weechat', `plain again ${id}`);
      await sleep(1500);
      if (mon.output().includes(`plain again ${id}`)) throw new Error('a plain message notified with the default');
    } finally {
      mon.stop();
    }
  });

  await step('watch list: Watch from the nick menu stars the nick; its join notifies once; Stop watching ends it (G17)', async () => {
    await openBuffer('irc.ergo.#blether', 'blether');
    const pid = settings().profiles[0].id;
    const fifoOf = (who, buffer, command) => writeFileSync(join(RUN, who, 'fifo'), `${buffer} *${command}\n`);
    const choose = async (item) => {
      await rightClick('.nicklist [data-nick="bob"]');
      await until('nick menu', () => js(`return !!document.querySelector('[role=menu] [data-menu-item=${item}]')`));
      await click(`[role=menu] [data-menu-item=${item}]`);
      // WebDriver's right-click also clicks: that mention is not wanted.
      await clearComposer();
    };
    const rejoin = async () => {
      fifoOf('bob', 'irc.server.ergo', '/part #blether');
      await until('bob left', () => js(`return !document.querySelector('.nicklist [data-nick="bob"]')`));
      fifoOf('bob', 'irc.server.ergo', '/join #blether');
      await until('bob is back', () => js(`return !!document.querySelector('.nicklist [data-nick="bob"]')`));
    };
    await choose('nick-watch');
    await until('watched in the settings', () => settings().watch?.[pid]?.includes('bob'));
    await until('star in the member list', () => js(`return !!document.querySelector('.nicklist [data-nick="bob"] [data-watched]')`));
    const mon = watchNotifications();
    try {
      await sleep(300);
      await rejoin();
      await until('a notification for the join', () => mon.output().includes('bob joined #blether'), 10000);
      await shot('05s-watched');
      await choose('nick-unwatch');
      await until('not watched', () => !settings().watch?.[pid]?.includes('bob'));
      if (await js(`return !!document.querySelector('.nicklist [data-nick="bob"] [data-watched]')`)) throw new Error('star left');
      const before = mon.output().split('bob joined #blether').length;
      await rejoin();
      await sleep(3500);
      if (mon.output().split('bob joined #blether').length !== before) throw new Error('notified after Stop watching');
    } finally {
      mon.stop();
      // bob was voiced by the chatter; later steps expect him so.
      fifoOf('main', 'irc.ergo.#blether', '/voice bob');
    }
    await until('bob voiced again', () => js(`return document.querySelector('.nicklist [data-nick="bob"] .prefix')?.textContent.trim() === '+'`));
  });

  await step('Mentions: the entry counts new mentions, the view opens each at its line (loading older lines), the history survives a restart and can be cleared (G16)', async () => {
    const MENTIONS = `${config}-data/blether/mentions.jsonl`;
    const count = () => js(`return document.querySelector('[data-mentions-count]')?.textContent.trim() ?? ''`);
    const openView = async () => {
      await click('[data-mentions-entry]');
      await until('Mentions view', () => js(`return !!document.querySelector('[data-mentions-view]')`));
    };
    const mentionRow = (text) =>
      `[...document.querySelectorAll('[data-mentions-view] [data-mention]')].find(b => b.querySelector('.text').textContent.includes(${JSON.stringify(text)}))`;
    // Opening the view marks what came before as seen.
    await openView();
    await until('nothing new', async () => (await count()) === '');
    await openBuffer('irc.ergo.#blether', 'blether');
    const id = Date.now();
    dev('say', 'alice', '#blether', `blether: mention one ${id}`);
    dev('say', 'alice', '#weechat', `blether: mention two ${id}`);
    // Then 320 more lines in #weechat (printed there, not sent: IRC would pace them), so that
    // after a restart the mention is outside the 300 lines loaded.
    await until('mention two reached WeeChat', () => ircLog('main', '#weechat').includes(`mention two ${id}`));
    writeFileSync(join(RUN, 'main', 'fifo'), Array.from({ length: 320 }, (_, i) => `irc.ergo.#weechat */print filler ${id} ${i}\n`).join(''));
    await until('the entry counts 2', async () => (await count()) === '2');
    await until('kept on this computer', () => existsSync(MENTIONS) && readFileSync(MENTIONS, 'utf8').includes(`mention two ${id}`));
    if ((statSync(MENTIONS).mode & 0o777) !== 0o600) throw new Error(`mentions.jsonl mode ${(statSync(MENTIONS).mode & 0o777).toString(8)}`);
    await until('the last filler line arrived', () => ircLog('main', '#weechat').includes(`filler ${id} 319`));

    await openView();
    await until('both listed', () => js(`return !!(${mentionRow(`mention one ${id}`)}) && !!(${mentionRow(`mention two ${id}`)})`));
    await shot('05q-mentions');
    if ((await count()) !== '') throw new Error('count left after opening the view');
    const revealed = async (text) => {
      await js(`${mentionRow(text)}.click()`);
      await until('#weechat selected', async () => (await bufferTitle())?.includes('#weechat'));
      await until('the line in view, flashed', () =>
        js(`const r = [...document.querySelectorAll('.timeline [data-line-id]')].find(r => r.textContent.includes(arguments[0]));
          if (!r || !r.classList.contains('reveal')) return false;
          const t = document.querySelector('.timeline').getBoundingClientRect(), b = r.getBoundingClientRect();
          return b.top >= t.top && b.bottom <= t.bottom;`, text),
      );
    };
    await revealed(`mention two ${id}`);

    // After a restart: kept in mentions.jsonl, and the line is found by loading older lines.
    await restartApp();
    await until('reconnected', () => js(`return !!document.querySelector('[data-mentions-entry]') && document.querySelectorAll('.sidebar .item[data-buffer]').length > 2`), 30000);
    await openView();
    await until('still listed', () => js(`return !!(${mentionRow(`mention two ${id}`)})`));
    await revealed(`mention two ${id}`);

    // From the palette too.
    await type('.composer textarea', KEY.ctrl + 'k' + KEY.none);
    await until('switcher', () => js(`return !!document.querySelector('.switcher input')`));
    await type('.switcher input', 'mentions');
    await until('Mentions offered', () => js(`return document.querySelector('.switcher [data-palette]')?.dataset.palette === 'action'`));
    await type('.switcher input', KEY.enter);
    await until('Mentions view from the palette', () => js(`return !!document.querySelector('[data-mentions-view]')`));

    // Clear: asks first, then the file is gone.
    await click('[data-mentions-clear]');
    await until('asked', () => js(`return !!document.querySelector('[role=alertdialog]')`));
    await clickText('[role=alertdialog] button', 'Delete');
    await until('history deleted', () => !existsSync(MENTIONS));
    await openBuffer('irc.ergo.#blether', 'blether');
  });

  await step('a message saved from its menu is listed under Saved, opens there, and can be unsaved (B4)', async () => {
    await openBuffer('irc.ergo.#blether', 'blether');
    const keep = `keep this one ${Date.now()}`;
    dev('say', 'alice', '#blether', keep);
    await until('the line', () => js(`return [...document.querySelectorAll('.timeline [data-line-id]')].some(r => r.textContent.includes(arguments[0]))`, keep));
    const mark = () =>
      js(`document.querySelectorAll('[data-e2e-row]').forEach(r => r.removeAttribute('data-e2e-row'));
        [...document.querySelectorAll('.timeline [data-line-id]')].reverse().find(r => r.textContent.includes(arguments[0])).setAttribute('data-e2e-row', '')`, keep);
    await mark();
    await rightClick('[data-e2e-row] .message');
    await until('Save in the menu', () => js(`return !!document.querySelector('[role=menu] [data-menu-item=save]')`));
    await click('[role=menu] [data-menu-item=save]');
    const savedFile = `${config}-data/blether/saved.jsonl`;
    await until('saved on disk', () => existsSync(savedFile) && readFileSync(savedFile, 'utf8').includes(keep));
    // Listed under Saved (Ctrl+K), and a click opens the buffer at it.
    await openBuffer('irc.ergo.#weechat', 'weechat');
    await type('.composer textarea', KEY.ctrl + 'k' + KEY.none);
    await until('switcher', () => js(`return !!document.querySelector('.switcher input')`));
    await type('.switcher input', 'saved');
    await until('Saved messages offered', () => js(`return document.querySelector('.switcher [data-palette]')?.dataset.palette === 'action'`));
    await type('.switcher input', KEY.enter);
    await until('the Saved list', () => js(`return document.querySelector('[data-mentions-tab=saved]')?.getAttribute('aria-selected') === 'true'`));
    const item = `[...document.querySelectorAll('[data-mentions-view] [data-mention]')].find(b => b.textContent.includes(${JSON.stringify(keep)}))`;
    await until('listed', () => js(`return !!(${item})`));
    await shot('06-saved');
    await js(`${item}.click()`);
    await until('#blether opened at it', async () => (await bufferTitle())?.includes('blether'));
    // Unsave from the same menu.
    await until('the line shown', () => js(`return [...document.querySelectorAll('.timeline [data-line-id]')].some(r => r.textContent.includes(arguments[0]))`, keep));
    await mark();
    await rightClick('[data-e2e-row] .message');
    await until('Unsave in the menu', () => js(`return !!document.querySelector('[role=menu] [data-menu-item=unsave]')`));
    await click('[role=menu] [data-menu-item=unsave]');
    await until('unsaved on disk', () => !readFileSync(savedFile, 'utf8').includes(keep));
  });

  await step('search: this buffer, all buffers and from a nick; a result opens its line; Older and Newer walk them (G15)', async () => {
    await openBuffer('irc.ergo.#blether', 'blether');
    const id = Date.now();
    dev('say', 'alice', '#blether', `searchable ${id} alpha`);
    dev('say', 'bob', '#weechat', `searchable ${id} beta`);
    await until('both lines in WeeChat', () => ircLog('main', '#blether').includes(`${id} alpha`) && ircLog('main', '#weechat').includes(`${id} beta`));
    await click('.main header [data-search]');
    await until('search panel', () => js(`return !!document.querySelector('[data-search-panel] [data-search-input]')`));
    await type('[data-search-panel] [data-search-input]', `searchable ${id}`);
    const hitTexts = () => js(`return [...document.querySelectorAll('[data-search-panel] [data-search-hit] .snippet')].map(s => s.textContent)`);
    await until('one hit in this buffer', async () => JSON.stringify(await hitTexts()) === JSON.stringify([`searchable ${id} alpha`]));
    if (!(await js(`return [...document.querySelectorAll('[data-search-panel] mark')].some(m => m.textContent === arguments[0])`, `searchable ${id}`))) {
      throw new Error('the match is not marked');
    }
    await shot('05r-search');
    const revealedIn = async (title, text) => {
      await until(`${title} selected`, async () => (await bufferTitle())?.includes(title));
      await until(`"${text}" shown and flashed`, () =>
        js(`return !!([...document.querySelectorAll('.timeline [data-line-id]')].find(r => r.textContent.includes(arguments[0]))?.classList.contains('reveal'))`, text),
      );
    };
    await click('[data-search-panel] [data-search-hit]');
    await revealedIn('blether', `${id} alpha`);

    await click('[data-search-panel] [data-search-scope="all"]');
    await until('hits in both channels', async () => (await hitTexts()).length === 2);
    await type('[data-search-panel] [data-search-nick]', 'bob');
    await until('only bob', async () => JSON.stringify(await hitTexts()) === JSON.stringify([`searchable ${id} beta`]));
    await click('[data-search-panel] [data-search-hit]');
    await revealedIn('#weechat', `${id} beta`);
    // The panel stays open across buffers; Older walks this buffer's results.
    await until('panel still open', () => js(`return !!document.querySelector('[data-search-panel]')`));
    await click('[data-search-panel] [data-search-older]');
    await until('current result marked', () => js(`return !!document.querySelector('[data-search-panel] .hit.current')`));

    // Nothing asked, nothing listed; closing hides the panel.
    await js(`for (const s of ['[data-search-input]', '[data-search-nick]']) {
      const i = document.querySelector('[data-search-panel] ' + s); i.value = ''; i.dispatchEvent(new Event('input', { bubbles: true })); }`);
    await until('no results', async () => (await hitTexts()).length === 0);
    await click('[data-search-panel] [data-search-scope="buffer"]');
    await click('[data-search-panel] [data-search-close]');
    await until('panel closed', () => js(`return !document.querySelector('[data-search-panel]')`));
    // The palette opens it too.
    await type('.composer textarea', KEY.ctrl + 'k' + KEY.none);
    await until('switcher', () => js(`return !!document.querySelector('.switcher input')`));
    await type('.switcher input', 'search');
    await until('Search offered', () => js(`return document.querySelector('.switcher [data-palette]')?.dataset.palette === 'action'`));
    await type('.switcher input', KEY.enter);
    await until('panel from the palette', () => js(`return !!document.querySelector('[data-search-panel]')`));
    await click('[data-search-panel] [data-search-close]');
    await openBuffer('irc.ergo.#blether', 'blether');
  });

  await step('Ctrl+F finds a word in the loaded lines: highlighted in place, stepped through, handed to search (W2)', async () => {
    await openBuffer('irc.ergo.#blether', 'blether');
    const word = `findme${Date.now()}`;
    for (const n of ['one', 'two', 'three']) dev('say', 'alice', '#blether', `${word} ${n}`);
    await until('the lines shown', async () => (await text('.timeline .message')).filter((t) => t.includes(word)).length === 3);
    await type('.composer textarea', KEY.ctrl + 'f' + KEY.none);
    await until('the find bar, focused', () => js(`return !!document.activeElement?.matches('[data-find] input')`));
    await type('[data-find] input', word);
    const count = () => js(`return document.querySelector('[data-find-count]')?.textContent.trim()`);
    const painted = () => js(`return CSS.highlights.get('find')?.size ?? 0`);
    // The line of the match shown (its highlight's text, in its row).
    const current = () =>
      js(`const r = CSS.highlights.get('find-current')?.values().next().value;
        return r && r.toString() === arguments[0] ? r.startContainer.parentElement.closest('[data-line-id]').textContent : null`, word);
    const at = async (n, which) =>
      until(`${n} of 3, "${which}"`, async () => (await count()) === `${n} of 3` && (await painted()) === 3 && !!(await current())?.includes(`${word} ${which}`));
    await at(3, 'three');
    await shot('05f-find');
    await type('[data-find] input', KEY.enter);
    await at(2, 'two');
    await click('[data-find-newer]');
    await at(3, 'three');
    await click('[data-find-newer]');
    await at(1, 'one');

    await js(`const i = document.querySelector('[data-find] input'); i.value = 'zzz-not-here'; i.dispatchEvent(new Event('input', { bubbles: true }));`);
    await until('no matches, nothing painted', async () => (await count()) === 'No matches' && (await painted()) === 0);
    // Beyond the loaded lines: the word goes to message search.
    await js(`const i = document.querySelector('[data-find] input'); i.value = arguments[0]; i.dispatchEvent(new Event('input', { bubbles: true }));`, word);
    await click('[data-find-search]');
    await until('the search panel, with the word', () =>
      js(`return document.querySelector('[data-search-panel] [data-search-input]')?.value === arguments[0] && !document.querySelector('[data-find]')`, word),
    );
    await until('its three results', () => js(`return document.querySelectorAll('[data-search-panel] [data-search-hit]').length === 3`));
    await click('[data-search-panel] [data-search-close]');
    // Escape closes the bar, and nothing stays highlighted.
    await type('.composer textarea', KEY.ctrl + 'f' + KEY.none);
    await until('the find bar again', () => js(`return !!document.activeElement?.matches('[data-find] input')`));
    await type('[data-find] input', KEY.escape);
    await until('closed, unpainted', () => js(`return !document.querySelector('[data-find]') && !CSS.highlights.has('find')`));
  });

  await step('split view: a buffer opened beside; each pane sends to its own buffer, and both are read (W3)', async () => {
    await windowSize(1500, 900);
    await openBuffer('irc.ergo.#blether', 'blether');
    // Ctrl+click in the buffer list opens it beside.
    await js(`document.querySelector('.sidebar .item[data-buffer="irc.ergo.#weechat"]').dispatchEvent(new MouseEvent('click', { bubbles: true, cancelable: true, ctrlKey: true }))`);
    const panes = () => js(`return JSON.stringify([...document.querySelectorAll('[data-split] [data-pane]')].map(p => [p.dataset.buffer, p.dataset.pane]))`);
    await until('two panes, #blether typed in', async () => (await panes()) === JSON.stringify([['irc.ergo.#blether', 'current'], ['irc.ergo.#weechat', 'beside']]));
    await shot('06s-split');

    // Each pane sends to its own buffer; typing in the right one makes it the one typed in,
    // and the panes keep their sides.
    const left = `left pane ${Date.now()}`;
    const right = `right pane ${Date.now()}`;
    await type('[data-pane="current"] .composer textarea', left + KEY.enter);
    await until('the left line sent to #blether', () => ircLog('alice', '#blether').includes(left));
    await type('[data-buffer="irc.ergo.#weechat"] .composer textarea', right + KEY.enter);
    await until('the right line sent to #weechat', () => ircLog('alice', '#weechat').includes(right));
    await until('#weechat typed in, on the right', async () => (await panes()) === JSON.stringify([['irc.ergo.#blether', 'beside'], ['irc.ergo.#weechat', 'current']]));

    // Both panes are read: lines in either leave no unread count.
    const said = Date.now();
    dev('say', 'alice', '#blether', `both read ${said} a`);
    dev('say', 'alice', '#weechat', `both read ${said} b`);
    await until('both lines shown', async () => (await text('[data-split] .timeline .message')).filter((t) => t.includes(`both read ${said}`)).length === 2);
    await sleep(1500);
    const badges = await js(`return ['irc.ergo.#blether', 'irc.ergo.#weechat'].map(n => document.querySelector('.sidebar .item[data-buffer="' + n + '"] .badge')?.textContent ?? null)`);
    if (badges.some((b) => b !== null)) throw new Error(`unread counts in the split's buffers: ${badges}`);

    // Too narrow for two: one pane, then the split again when wide.
    await windowSize(1100, 800);
    await until('one pane', () => js(`return !document.querySelector('[data-split]')`));
    await windowSize(1500, 900);
    await until('the split again', () => js(`return !!document.querySelector('[data-split]')`));
    // Closing the left pane leaves the right one, alone.
    await click('[data-buffer="irc.ergo.#blether"][data-pane] [data-close-pane]');
    await until('#weechat alone', async () => !(await js(`return !!document.querySelector('[data-split]')`)) && (await bufferTitle())?.includes('weechat'));
    await windowSize(1240, 800);
    await openBuffer('irc.ergo.#blether', 'blether');
  });

  await step('nick, message and buffer menus: whois, op/deop, kick, quote, leave a channel (G6)', async () => {
    /** Run a command in a buffer of one of the dev WeeChats (main, alice, bob). */
    const fifo = (who, buffer, command) => writeFileSync(join(RUN, who, 'fifo'), `${buffer} *${command}\n`);
    const member = (nick) => `.nicklist [data-nick=${JSON.stringify(nick)}]`;
    const prefixOf = (nick) => js(`return document.querySelector(arguments[0])?.querySelector('.prefix')?.textContent.trim() ?? null`, member(nick));
    const choose = async (css, item) => {
      await rightClick(css);
      await until(`menu item ${item}`, () => js(`return !!document.querySelector('[role=menu] [data-menu-item=${JSON.stringify(item)}]')`));
      await click(`[role=menu] [data-menu-item=${JSON.stringify(item)}]`);
    };
    // Blether joins first, so it is the channel operator; bob follows.
    weechat('irc.server.ergo', '/join #menus');
    await until('#menus buffer', () => isShown('irc.ergo.#menus'));
    await openBuffer('irc.ergo.#menus', 'menus');
    fifo('bob', 'irc.server.ergo', '/join #menus');
    await until('bob in the member list', () => js(`return !!document.querySelector(arguments[0])`, member('bob')));

    await choose(member('bob'), 'nick-op');
    await until('bob is op', async () => (await prefixOf('bob')) === '@');
    await choose(member('bob'), 'nick-deop');
    await until('bob is no longer op', async () => (await prefixOf('bob')) !== '@');

    await choose(member('bob'), 'nick-whois');
    const whois = async () => {
      for (const buffer of ['irc.server.ergo', 'irc.ergo.#menus']) {
        const lines = await relayGet(`/api/buffers/${encodeURIComponent(buffer)}/lines?lines=-40`);
        if (lines.some((l) => l.tags?.includes('irc_318') && l.message.includes('bob'))) return buffer;
      }
      return null;
    };
    console.log(`    whois answer shown in ${await until('whois answer', whois)}`);
    await until('server buffer selected', async () => (await bufferTitle()) !== 'menus' && (await js(`return document.querySelector('.sidebar .item.active, .sidebar .group-title.active')?.title`)) === 'irc.server.ergo');
    await openBuffer('irc.ergo.#menus', 'menus');

    // Quote a message from the row's menu. A marker of its own: the relay keeps earlier runs'
    // lines, which come back as backlog without a nick.
    const quoted = `quote me on this ${Date.now()}`;
    fifo('bob', 'irc.ergo.#menus', quoted);
    await until('bob says it', () => js(`return [...document.querySelectorAll('.timeline [data-line-id]')].some(r => r.textContent.includes(arguments[0]))`, quoted));
    await clearComposer();
    await js(`document.querySelectorAll('[data-e2e-row]').forEach(r => r.removeAttribute('data-e2e-row'));
      [...document.querySelectorAll('.timeline [data-line-id]')].reverse().find(r => r.textContent.includes(arguments[0])).setAttribute('data-e2e-row', '')`, quoted);
    await rightClick('[data-e2e-row] .message');
    await until('message menu', () => js(`return !!document.querySelector('[role=menu] [data-menu-item=quote]')`));
    if (await js(`return !!document.querySelector('[role=menu] [data-menu-item^=nick-]')`)) throw new Error('nick items in the message menu');
    await click('[role=menu] [data-menu-item=quote]');
    await until('quoted', async () => (await composerValue()).trim() === `bob: ${quoted}`);
    await clearComposer();

    // Kick, with a reason typed in the confirmation.
    await choose(member('bob'), 'nick-kick');
    await until('kick dialog', () => js(`return !!document.querySelector('[data-confirm-field]')`));
    await type('[data-confirm-field]', 'menu test');
    await click('[data-confirm-ok]');
    await until('bob kicked', () => js(`return !document.querySelector(arguments[0])`, member('bob')));
    await until('kick reason', () => js(`return [...document.querySelectorAll('.timeline .message')].some(m => m.textContent.includes('menu test'))`));

    // Leave and close, from the buffer menu, after confirming.
    await choose(`.sidebar .item[title="irc.ergo.#menus"]`, 'close');
    await until('leave dialog', () => js(`return !!document.querySelector('[data-confirm-ok]')`));
    await shot('05-leave-confirm');
    await click('[data-confirm-ok]');
    await until('#menus closed', async () => !(await isShown('irc.ergo.#menus')));
    if ((await relayGet('/api/buffers')).some((b) => b.name === 'irc.ergo.#menus')) throw new Error('#menus still open in WeeChat');

    // A message in the core buffer has the message menu too.
    await openBuffer('core.weechat', 'weechat');
    await js(`document.querySelectorAll('[data-e2e-row]').forEach(r => r.removeAttribute('data-e2e-row'));
      [...document.querySelectorAll('.timeline [data-line-id]')].pop().setAttribute('data-e2e-row', '')`);
    await rightClick('[data-e2e-row] .message');
    await until('message menu in core', () => js(`return !!document.querySelector('[role=menu] [data-menu-item=copy-message]')`));
    await js(`document.querySelector('[role=menu]').dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }))`);
    await until('menu closed', () => js(`return !document.querySelector('[role=menu]')`));
    await openBuffer('irc.ergo.#blether', 'blether');
  });

  await step('hidden buffers: Hide removes it, Unhide all brings it back; shown in a Hidden section when on (G3)', async () => {
    const hiddenInWeechat = async () => (await relayGet('/api/buffers')).find((b) => b.name === 'core.hideme')?.hidden;
    weechat('core.weechat', '/buffer add hideme');
    await until('hideme listed', () => isShown('core.hideme'));
    await rightClick(`.sidebar .item[title="core.hideme"]`);
    await until('Hide item', () => js(`return !!document.querySelector('[role=menu] [data-menu-item=hide]')`));
    await click('[role=menu] [data-menu-item=hide]');
    await until('hidden in WeeChat', async () => (await hiddenInWeechat()) === true);
    await until('gone from the sidebar', async () => !(await isShown('core.hideme')));
    await click('[data-sidebar-menu]');
    await until('Unhide all', () => js(`return !!document.querySelector('[role=menu] [data-menu-item=unhide-all]')`));
    await click('[role=menu] [data-menu-item=unhide-all]');
    await until('back in the sidebar', () => isShown('core.hideme'));

    await setPref('show_hidden_buffers', true, SETTINGS);
    weechat('core.hideme', '/buffer hide');
    await until('in the Hidden section', () => inGroup('hidden', 'core.hideme'));
    await shot('05-hidden-section');
    await rightClick(`.sidebar .item[title="core.hideme"]`);
    await until('Unhide item', () => js(`return !!document.querySelector('[role=menu] [data-menu-item=unhide]')`));
    await click('[role=menu] [data-menu-item=unhide]');
    await until('unhidden', async () => (await hiddenInWeechat()) === false && !(await inGroup('hidden', 'core.hideme')));
    await setPref('show_hidden_buffers', false, SETTINGS);
    weechat('core.hideme', '/buffer close');
  });

  await step("keys of WeeChat's tool buffers are buttons; WeeChat's input line shows when asked (G4, G5)", async () => {
    weechat('core.weechat', '/fset weechat.look.buffer');
    await until('fset buffer', () => isShown('fset.fset'));
    await openBuffer('fset.fset', 'fset');
    await until('key buttons', () => js(`return !!document.querySelector('[data-buffer-keys] [data-key="down"]')`));
    const labels = await text('[data-buffer-keys] button');
    if (!labels.includes('↓')) throw new Error(`key labels: ${labels}`);
    // fset's title counts the selected line: "1/10 | Filter: …".
    const position = async () => (await text('.main header .topic'))[0]?.match(/^(\d+)\//)?.[1];
    const before = await position();
    // A script click: WebKitWebDriver counts the strip's overlay scrollbar as covering it.
    await js(`document.querySelector('[data-buffer-keys] [data-key="down"]').click()`);
    await until('selection moved', async () => before && Number(await position()) === Number(before) + 1);
    await shot('05-fset-keys');
    await setPref('show_buffer_keys', false, SETTINGS);
    await until('no key buttons', () => js(`return !document.querySelector('[data-buffer-keys]')`));
    await setPref('show_buffer_keys', true, SETTINGS);
    weechat('fset.fset', '/buffer close');
    await until('fset closed', async () => !(await isShown('fset.fset')));

    await openBuffer('irc.ergo.#blether', 'blether');
    await clearComposer();
    weechat('irc.ergo.#blether', '/input insert typed in the terminal');
    await sleep(500);
    if (await js(`return !!document.querySelector('[data-weechat-input]')`)) throw new Error("WeeChat's input shown while off");
    await setPref('show_weechat_input', true, SETTINGS);
    await until('input note', async () => (await text('[data-weechat-input]'))[0]?.includes('typed in the terminal'));
    await click('[data-weechat-input]');
    await until('copied into the composer', async () => (await composerValue()) === 'typed in the terminal');
    await until('note gone once the same', () => js(`return !document.querySelector('[data-weechat-input]')`));
    weechat('irc.ergo.#blether', '/input delete_line');
    await clearComposer();
    await setPref('show_weechat_input', false, SETTINGS);
  });

  await step('a /filter sent from Blether hides lines already shown; off, they show dimmed', async () => {
    await openBuffer('irc.ergo.#blether', 'blether');
    const word = `filterme${Date.now()}`;
    dev('say', 'alice', '#blether', `${word} please`);
    const row = () => js(`return [...document.querySelectorAll('.timeline [data-line-id]')].find(r => r.textContent.includes(arguments[0]))?.className ?? null`, word);
    await until('line shown', async () => (await row()) !== null);
    // WebDriver typing here drops Shift ('*' and '#' arrive as '8' and '3'): set the text.
    const command = async (text) => {
      await clearComposer();
      await js(`const t = document.querySelector('.composer textarea'); t.value = arguments[0]; t.dispatchEvent(new Event('input', { bubbles: true }));`, text);
      await type('.composer textarea', KEY.enter);
    };
    await command(`/filter add e2ef irc.ergo.#blether * ${word}`);
    await until('line hidden by the filter', async () => (await row()) === null);
    await setPref('hide_filtered_lines', false, SETTINGS);
    await until('shown dimmed', async () => (await row())?.includes('filtered'));
    await setPref('hide_filtered_lines', true, SETTINGS);
    await until('hidden again', async () => (await row()) === null);
    await command('/filter del e2ef');
    await runAsked('/filter');
    await until('shown again once the filter is gone', async () => {
      const c = await row();
      return c !== null && !c.includes('filtered');
    });
  });

  await step('words that mention you are set in WeeChat; away shows, and ends from the menu (B3)', async () => {
    const option = async () => {
      const command = '/set weechat.look.highlight ';
      const r = await fetch('http://127.0.0.1:9900/api/completion', {
        method: 'POST',
        headers: { Authorization: `Basic ${Buffer.from('plain:dev-password').toString('base64')}` },
        body: JSON.stringify({ buffer_name: 'core.weechat', command, position: command.length }),
      });
      return (await r.json()).list?.[0] ?? '';
    };
    await openSettings();
    await click('[data-section-link="Notifications"]');
    await until('the words read from WeeChat', () => js(`return document.querySelector('[data-highlight-add]')?.disabled === false`));
    await type('[data-highlight-add]', 'ferris' + KEY.enter);
    await until('the word in WeeChat', async () => (await option()).includes('ferris'));
    await until('the word listed', () => js(`return !!document.querySelector('[data-unhighlight="ferris"]')`));
    await shot('05-highlight-words');
    await click('[data-unhighlight="ferris"]');
    await until('the word gone from WeeChat', async () => !(await option()).includes('ferris'));
    await closeSettings();

    const awayInWeechat = async () => (await relayGet('/api/buffers')).find((b) => b.name === 'irc.server.ergo')?.local_variables?.away;
    weechat('irc.server.ergo', '/away -all gone fishing');
    await until('away shown', () => js(`return document.querySelector('[data-away-note]')?.title === 'Away: gone fishing'`));
    await click('[data-sidebar-menu]');
    await until("I'm back", () => js(`return !!document.querySelector('[role=menu] [data-menu-item=back]')`));
    await click('[role=menu] [data-menu-item=back]');
    await until('back in WeeChat', async () => !(await awayInWeechat()));
    await until('away no longer shown', () => js(`return !document.querySelector('[data-away-note]')`));
    // Set away from the menu: the command is put in the message box, to say why.
    await click('[data-sidebar-menu]');
    await until('Set away', () => js(`return !!document.querySelector('[role=menu] [data-menu-item=away]')`));
    await click('[role=menu] [data-menu-item=away]');
    await until('the away command in the box', async () => (await composerValue()) === '/away -all ');
    await clearComposer();
  });

  await step('an irc:// link given to a second launch joins and selects the channel (G9)', async () => {
    await openBuffer('core.weechat', 'weechat');
    // As the desktop runs it for a clicked link: the running Blether gets the link.
    execFileSync(APP, ['irc://127.0.0.1:16667/%23linked'], {
      env: { ...process.env, ...displayEnv(), BLETHER_INSTANCE: 'e2e', ...ENV, XDG_DATA_HOME: `${config}-data` },
      stdio: 'ignore',
      timeout: 20000,
    });
    await until('#linked joined and selected', async () => (await bufferTitle())?.includes('linked'), 20000);
    if (!(await isShown('irc.ergo.#linked'))) throw new Error('#linked not in the sidebar');
    // An open channel is only selected.
    await openBuffer('core.weechat', 'weechat');
    execFileSync(APP, ['ircs://127.0.0.1/#linked'], {
      env: { ...process.env, ...displayEnv(), BLETHER_INSTANCE: 'e2e', ...ENV, XDG_DATA_HOME: `${config}-data` },
      stdio: 'ignore',
      timeout: 20000,
    });
    await until('#linked selected again', async () => (await bufferTitle())?.includes('linked'));
    weechat('irc.ergo.#linked', '/buffer close');
    await until('#linked closed', async () => !(await isShown('irc.ergo.#linked')));
  });

  await step('pins a buffer from its context menu; the pin survives a restart; the header button unpins (F5)', async () => {
    await rightClick(`.sidebar .item[title="irc.ergo.#weechat"]`);
    await until('buffer menu', () => js(`return !!document.querySelector('[role=menu] [data-menu-item=pin]')`));
    await click('[role=menu] [data-menu-item=pin]');
    await until('in Pinned', () => inGroup('pinned', 'irc.ergo.#weechat'));
    if (await inGroup('irc:ergo', 'irc.ergo.#weechat')) throw new Error('pinned buffer still listed under its server');
    await until('pin saved', () => Object.values(settings().pins ?? {}).some((l) => l.includes('irc.ergo.#weechat')));
    await shot('05a-pinned');
    await restartApp();
    await until('reconnected with the pin', () => inGroup('pinned', 'irc.ergo.#weechat'), 30000);
    await click(`.sidebar .item[title="irc.ergo.#weechat"]`);
    await until('#weechat selected', async () => (await bufferTitle())?.includes('#weechat'));
    await click('.main header [data-pin]');
    await until('unpinned', () => inGroup('irc:ergo', 'irc.ergo.#weechat'));
    if (await js(`return !!document.querySelector('.sidebar section[data-group=pinned]')`)) throw new Error('Pinned section left over');
  });

  await step("WeeChat's pinned buffer variable pins too, unless turned off; unpinning offers to remove it (F5)", async () => {
    weechat('irc.ergo.#blether', '/buffer set localvar_set_pinned true');
    await until('pinned by WeeChat', () => inGroup('pinned', 'irc.ergo.#blether'));
    await setPref('respect_weechat_pinned', false, SETTINGS);
    await until('ignored', () => inGroup('irc:ergo', 'irc.ergo.#blether'));
    await setPref('respect_weechat_pinned', true, SETTINGS);
    await until('pinned again', () => inGroup('pinned', 'irc.ergo.#blether'));
    await rightClick(`.sidebar .item[title="irc.ergo.#blether"]`);
    await until('unpin item', () => js(`return !!document.querySelector('[role=menu] [data-menu-item=unpin]')`));
    await click('[role=menu] [data-menu-item=unpin]');
    await until('asks about the variable', () => js(`return !!document.querySelector('[role=alertdialog]')`));
    await shot('05b-unpin-weechat');
    await click('[role=alertdialog] button.primary');
    await until('variable removed in WeeChat', async () => {
      const b = (await relayGet('/api/buffers')).find((x) => x.name === 'irc.ergo.#blether');
      return b && !('pinned' in (b.local_variables ?? {}));
    });
    await until('unpinned', () => inGroup('irc:ergo', 'irc.ergo.#blether'));
  });

  await step('only unread buffers: read ones hide, the current one stays, new messages bring one back (F5)', async () => {
    await click(`.sidebar .item[title="irc.ergo.#blether"]`);
    await until('#blether selected', async () => (await bufferTitle())?.includes('blether'));
    const all = (await shownItems()).length;
    await click('.sidebar header [data-sidebar-unread]');
    await until('#weechat hidden', async () => !(await isShown('irc.ergo.#weechat')));
    if (!(await isShown('irc.ergo.#blether'))) throw new Error('the current buffer was hidden');
    if (!settings().prefs.sidebar_unread_only) await until('saved', () => settings().prefs.sidebar_unread_only === true);
    await shot('05c-unread-only');
    dev('say', 'alice', '#weechat', 'anyone still here?');
    await until('#weechat back with a badge', () => js(`return !!${sidebarItem('irc.ergo.#weechat')}?.querySelector('.badge')`));
    await click('.sidebar header [data-sidebar-unread]');
    await until('all buffers back', async () => (await shownItems()).length === all);
    await setPref('sidebar_unread_button', false, SETTINGS);
    if (await js(`return !!document.querySelector('.sidebar header [data-sidebar-unread]')`)) throw new Error('filter button still shown');
    await setPref('sidebar_unread_button', true, SETTINGS);
  });

  await step('without grouping, the sidebar is one list in WeeChat buffer order (F5)', async () => {
    await setPref('sidebar_group_by_server', false, SETTINGS);
    await until('flat list', () => js(`return !!document.querySelector('.sidebar section[data-group=all]')`));
    const expected = (await relayGet('/api/buffers')).filter((b) => !b.hidden).sort((a, b) => a.number - b.number).map((b) => b.name);
    await until('same order as WeeChat', async () => JSON.stringify(await shownItems()) === JSON.stringify(expected));
    await shot('05d-flat');
    await setPref('sidebar_group_by_server', true, SETTINGS);
    await until('grouped again', () => js(`return !!document.querySelector('.sidebar section[data-group="irc:ergo"]')`));
  });

  await step('with highlights on top, a buffer that mentions you moves under Mentions until read and left', async () => {
    const target = 'irc.ergo.#weechat';
    await openBuffer('irc.ergo.#blether', 'blether');
    dev('say', 'alice', '#weechat', 'blether: up here?');
    await until('hl badge', () => js(`return !!${sidebarItem(target)}?.querySelector('.badge.hl')`));
    // Off by default: it stays under its server.
    if (!(await inGroup('irc:ergo', target)) || (await js(`return !!document.querySelector('.sidebar section[data-group=highlights]')`)))
      throw new Error('lifted while the setting is off');
    await setPref('sidebar_highlights_on_top', true, SETTINGS);
    await until('lifted', () => inGroup('highlights', target));
    if (await inGroup('irc:ergo', target)) throw new Error('still listed under its server too');
    // Right under the Mentions entry.
    const next = await js(`return document.querySelector('.sidebar nav ul.views').nextElementSibling?.dataset.group`);
    if (next !== 'highlights') throw new Error(`under Mentions: ${next}`);
    await shot('05e-highlights-on-top');
    await click(`.sidebar section[data-group=highlights] .item[title="${target}"]`);
    await until('#weechat selected', async () => (await bufferTitle())?.includes('#weechat'));
    await until('read', () => js(`return !${sidebarItem(target)}?.querySelector('.badge')`));
    await sleep(1000);
    if (!(await inGroup('highlights', target))) throw new Error('moved while still being read');
    await openBuffer('irc.ergo.#blether', 'blether');
    await until('back under its server', () => inGroup('irc:ergo', target));
    if (await inGroup('highlights', target)) throw new Error('still under Mentions');
    await setPref('sidebar_highlights_on_top', false, SETTINGS);
  });

  await step('the filter field filters in place and Enter opens the top match (F5)', async () => {
    await setPref('sidebar_filter_field', true, SETTINGS);
    if (await js(`return !!document.querySelector('.sidebar button.jump')`)) throw new Error('"Jump to…" still shown');
    // Fuzzy: matches irc.ergo.#weechat only (no "#": the headless compositor's keymap types it as "3").
    await type('.sidebar [data-sidebar-filter]', 'ergo.weech');
    const filterValue = await js(`return document.querySelector('.sidebar [data-sidebar-filter]').value`);
    let items = [];
    await until('filtered', async () => {
      items = await shownItems();
      return JSON.stringify(items) === JSON.stringify(['irc.ergo.#weechat']);
    }).catch((e) => {
      throw new Error(`${e.message}: ${JSON.stringify(items)}, field ${JSON.stringify(filterValue)}`);
    });
    await shot('05e-filter');
    await type('.sidebar [data-sidebar-filter]', KEY.enter);
    await until('#weechat selected', async () => (await bufferTitle())?.includes('#weechat'));
    await until('field cleared', () => js(`return document.querySelector('.sidebar [data-sidebar-filter]').value === ''`));
    await setPref('sidebar_filter_field', false, SETTINGS);
    await until('"Jump to…" back', () => js(`return !!document.querySelector('.sidebar button.jump')`));
  });

  await step('interface and message fonts from the installed fonts (fontconfig) (F9)', async () => {
    const installed = execFileSync('fc-list', [':', 'family']).toString();
    const pick = (want, fallback) => (installed.split('\n').some((l) => l.split(',').includes(want)) ? want : fallback);
    const ui = pick('DejaVu Sans', installed.split('\n')[0].split(',')[0].replace(/\\/g, ''));
    const mono = pick('DejaVu Sans Mono', ui);
    await openSettings();
    await clickText('.dialog.settings nav button', 'Appearance');
    await until('installed fonts offered', () => js(`return document.querySelectorAll('#installed-fonts option').length > 10`));
    if (!(await js(`return [...document.querySelectorAll('#installed-fonts option')].some(o => o.value === arguments[0])`, ui)))
      throw new Error(`${ui} not offered`);
    await closeSettings();
    const before = await js(`return getComputedStyle(document.body).fontFamily`);
    await setText('font_family', ui);
    // WebKit serializes family names with or without quotes.
    const first = (v) => v.split(',')[0].trim().replace(/^["']|["']$/g, '');
    let got = '';
    await until('interface font applied', async () => first((got = await js(`return getComputedStyle(document.body).fontFamily`))) === ui).catch((e) => {
      throw new Error(`${e.message}: ${got}; --font-ui ${JSON.stringify(settings().prefs.font_family)}`);
    });
    await setText('mono_font_family', mono);
    await until('message font applied', async () =>
      first(await js(`return getComputedStyle(document.documentElement).getPropertyValue('--font-mono')`)) === mono,
    );
    await shot('05f-fonts');
    await setText('font_family', '');
    await setText('mono_font_family', '');
    await until('theme fonts back', async () => (await js(`return getComputedStyle(document.body).fontFamily`)) === before);
  });

  await step('custom CSS applies on every save, can be turned off, and BLETHER_NO_CUSTOM_CSS ignores it (F9)', async () => {
    writeFileSync(CSS, '.sidebar { outline: 3px solid rgb(1, 2, 3) }\n');
    if ((await sidebarOutline()).includes('rgb(1, 2, 3)')) throw new Error('applied while off');
    await setPref('custom_css', true, SETTINGS);
    await until('applied', async () => (await sidebarOutline()).includes('rgb(1, 2, 3)'));
    writeFileSync(CSS, '.sidebar { outline: 3px solid rgb(4, 5, 6) }\n');
    await until('reloaded without a restart', async () => (await sidebarOutline()).includes('rgb(4, 5, 6)'));
    await shot('05g-custom-css');
    await setPref('custom_css', false, SETTINGS);
    await until('removed', async () => !(await sidebarOutline()).includes('rgb(4, 5, 6)'));
    if (await js(`return !!document.getElementById('custom-css')`)) throw new Error('style element left over');

    await setPref('custom_css', true, SETTINGS);
    await until('applied again', async () => (await sidebarOutline()).includes('rgb(4, 5, 6)'));
    await restartApp({ ...ENV, BLETHER_NO_CUSTOM_CSS: '1' });
    await until('reconnected', () => js(`return !!(${sidebarItem('irc.ergo.#blether')})`), 30000);
    await sleep(1000);
    if ((await sidebarOutline()).includes('rgb(4, 5, 6)')) throw new Error('custom CSS applied despite BLETHER_NO_CUSTOM_CSS');
    await openSettings();
    await until('note shown', () => js(`return !!document.querySelector('.dialog.settings [data-css-disabled]')`));
    await closeSettings();
    await restartApp(ENV);
    await until('reconnected', () => js(`return !!(${sidebarItem('irc.ergo.#blether')})`), 30000);
    await until('applied after a normal start', async () => (await sidebarOutline()).includes('rgb(4, 5, 6)'));
    await setPref('custom_css', false, SETTINGS);
  });

  await step('channel names in IRC buffers are links: open ones are selected, others joined; off, plain text (F10)', async () => {
    await click(`.sidebar .item[title="irc.ergo.#blether"]`);
    await until('#blether selected', async () => (await bufferTitle())?.includes('blether'));
    dev('say', 'alice', '#blether', 'news in #weechat, chat in (#newchan).');
    const link = (ch) => `.timeline .message a.channel[data-channel="${ch}"]`;
    await until('channel links', () => js(`return !!document.querySelector(arguments[0]) && !!document.querySelector(arguments[1])`, link('#weechat'), link('#newchan')));
    await shot('05h-channel-links');
    await click(link('#weechat'));
    await until('#weechat selected', async () => (await bufferTitle())?.includes('#weechat'));
    await click(`.sidebar .item[title="irc.ergo.#blether"]`);
    await until('#blether again', async () => (await bufferTitle())?.includes('blether'));
    await click(link('#newchan'));
    await until('joined and selected #newchan', async () => (await bufferTitle())?.includes('newchan'), 20000);
    // Seen by another IRC client: alice joins and finds the channel's creator (blether, op) there.
    writeFileSync(join(RUN, 'alice', 'fifo'), 'irc.server.ergo */join #newchan\n');
    await until('alice finds blether in #newchan', () => /Channel #newchan: 2 nicks \(0 owners, 0 admins, 1 op/.test(ircLog('alice', '#newchan')), 20000);

    await click(`.sidebar .item[title="irc.ergo.#blether"]`);
    await setPref('link_channels', false, SETTINGS);
    await until('no channel links', () => js(`return !document.querySelector('.timeline .message a.channel')`));
    if (!(await text('.timeline .message')).some((t) => t.includes('news in #weechat'))) throw new Error('text lost');
    await setPref('link_channels', true, SETTINGS);
    // Not in non-IRC buffers.
    weechat('core.weechat', '/print not a link: #weechat');
    await click(`.sidebar .item[title="core.weechat"]`);
    await until('core line', async () => (await text('.timeline .message')).some((t) => t.includes('not a link: #weechat')));
    if (await js(`return !!document.querySelector('.timeline .message a.channel')`)) throw new Error('channel link in a non-IRC buffer');
  });

  await step('colour values get swatches; off, none (F10)', async () => {
    await click(`.sidebar .item[title="irc.ergo.#blether"]`);
    await until('#blether selected', async () => (await bufferTitle())?.includes('blether'));
    // The dev relay keeps history across runs: look only at this run's line.
    const marker = `swatch-${Date.now()}`;
    dev('say', 'alice', '#blether', `brand colours: #ff0000 and rgb(0, 128, 255), not #abc ${marker}`);
    const swatches = () =>
      js(
        `const m = [...document.querySelectorAll('.timeline .message')].find(m => m.textContent.includes(arguments[0]));
         return m ? [...m.querySelectorAll('.swatch')].map(s => getComputedStyle(s).backgroundColor) : []`,
        marker,
      );
    await until('two swatches', async () => {
      const s = await swatches();
      return s.includes('rgb(255, 0, 0)') && s.includes('rgb(0, 128, 255)') && s.length === 2;
    });
    await shot('05i-swatches');
    await setPref('colour_swatches', false, SETTINGS);
    await until('no swatches', () => js(`return !document.querySelector('.timeline .message .swatch')`));
    await setPref('colour_swatches', true, SETTINGS);
  });

  await step('maths renders with KaTeX only when on; while off, no KaTeX file is loaded (F10)', async () => {
    const MATH_LINE = 'area: \\(x^2\\) and sum $$\\sum_{i=1}^n i$$ costs $5';
    dev('say', 'alice', '#blether', MATH_LINE);
    await until('maths line', async () => (await text('.timeline .message')).some((t) => t.includes('costs $5')));
    const katexLoaded = () =>
      js(`return performance.getEntriesByType('resource').some(e => /katex/i.test(e.name))
        || [...document.styleSheets].some(s => /katex/i.test(s.href ?? '') || [...(s.cssRules ?? [])].some(r => /\\.katex\\b/.test(r.selectorText ?? '')))`);
    if (await js(`return !!document.querySelector('.timeline .katex')`)) throw new Error('rendered while off');
    if (!(await text('.timeline .message')).some((t) => t.includes('\\(x^2\\)'))) throw new Error('formula source not shown as text');
    if (await katexLoaded()) throw new Error('KaTeX loaded while maths is off');
    await setPref('math', true, SETTINGS);
    await until('rendered', () => js(`return document.querySelectorAll('.timeline .katex').length >= 2 && !!document.querySelector('.timeline .katex-display')`));
    if (!(await katexLoaded())) throw new Error('the KaTeX check sees nothing even when loaded');
    if (!(await text('.timeline .message')).some((t) => t.includes('costs $5'))) throw new Error('single $ was touched');
    await until('still at the bottom after rendering', () =>
      js(`const t = document.querySelector('.timeline'); return t.scrollHeight - t.scrollTop - t.clientHeight < 4`),
    );
    await shot('05j-maths');
    await setPref('math', false, SETTINGS);
    await until('plain again', () => js(`return !document.querySelector('.timeline .katex')`));
  });

  await step('uploads off: pasting a file does nothing and there is no attach button (F12)', async () => {
    await click(`.sidebar .item[title="irc.ergo.#blether"]`);
    await until('#blether selected', async () => (await bufferTitle())?.includes('blether'));
    if (await js(`return !!document.querySelector('.composer [data-attach]')`)) throw new Error('attach button shown while off');
    const files = await pastePng();
    if (files !== 1) throw new Error(`synthesized paste carried ${files} files`);
    await sleep(800);
    if (await js(`return !!document.querySelector('[data-upload-sheet]')`)) throw new Error('upload sheet while off');
  });

  await step('pasting an image uploads it, encrypted, to Up1 and inserts the link; it reaches IRC; "Delete now" removes it (F12)', async () => {
    if (!UP1) throw new Error('no Up1 server (podman)');
    await openSettings();
    await clickText('.dialog.settings nav button', 'Uploads');
    await click('.dialog.settings [data-setting="upload_target"] button[data-value="up1"]');
    await js(`document.querySelector('.dialog.settings details.advanced').open = true`);
    for (const [key, value] of [
      ['upload_up1_server', UP1.url],
      ['upload_up1_api_key', UP1.api_key],
    ]) {
      await js(`const i = document.querySelector('.dialog.settings [data-setting="${key}"] input');
        i.value = arguments[0]; i.dispatchEvent(new Event('change', { bubbles: true }));`, value);
    }
    await until('upload settings saved', () => {
      const p = settings().prefs;
      return p.upload_target === 'up1' && p.upload_up1_server === UP1.url && p.upload_up1_api_key === UP1.api_key;
    });
    await closeSettings();
    await until('attach button', () => js(`return !!document.querySelector('.composer [data-attach]')`));

    await clearComposer();
    await pastePng();
    await until('upload sheet with its thumbnail', () =>
      js(`const i = document.querySelector('[data-upload-sheet] img'); return !!i && i.complete && i.naturalWidth === 64 && i.src.startsWith('blether-media:')`),
    );
    await shot('05k-upload-sheet');
    await click('[data-upload-sheet] [data-upload-confirm]');
    await until('link inserted', async () => (await composerValue()).startsWith(`${UP1.url}#`));
    const link = (await composerValue()).trim();
    if (await js(`return !!document.querySelector('[data-upload-sheet]')`)) throw new Error('sheet still open');
    await type('.composer textarea', KEY.enter);
    await until('alice received the link', () => ircLog('alice', '#blether').includes(link));
    UPLOADED.link = link;

    // Remembered with its delete key, in the shares list (from Settings → Uploads): its link,
    // its delete link, and "Delete now" removes it from the server.
    await openSettings();
    await clickText('.dialog.settings nav button', 'Uploads');
    await click('[data-show-shares]');
    await until('shares list, settings closed', () => js(`return !!document.querySelector('[data-shares]') && !document.querySelector('.dialog.settings')`));
    await until('upload listed', () => js(`return document.querySelectorAll('[data-shares] [data-upload]').length === 1`));
    const ident = await js(`return document.querySelector('[data-shares] [data-upload]').dataset.upload`);
    if ((await fetch(`${UP1.url}i/${ident}`)).status !== 200) throw new Error('upload not on the server');
    const shown = await js(`const r = document.querySelector('[data-shares] [data-upload]'); return [r.querySelector('[data-share-link]').textContent, r.querySelector('[data-delete-link]').textContent]`);
    if (shown[0] !== link) throw new Error(`share link: ${shown[0]}`);
    if (shown[1] !== `${UP1.url}del?delkey=${shown[1].split('delkey=')[1]?.split('&')[0]}&ident=${ident}`) throw new Error(`delete link: ${shown[1]}`);
    await shot('05l-shares');
    await type('[data-shares] button', KEY.escape);
    await until('shares closed', () => js(`return !document.querySelector('[data-shares]')`));
    // Upload a second one first (with the sheet turned off), for the preview step.
    await setPref('upload_confirm', false, SETTINGS);
    await clearComposer();
    await pastePng();
    await until('second link inserted without a sheet', async () => (await composerValue()).startsWith(`${UP1.url}#`));
    UPLOADED.kept = (await composerValue()).trim();
    await clearComposer();
    await setPref('upload_confirm', true, SETTINGS);
    // From the ⋯ menu above the buffer list this time.
    await click('[data-sidebar-menu]');
    await until('Shares in the menu', () => js(`return !!document.querySelector('[role=menu] [data-menu-item="shares"]')`));
    await click('[role=menu] [data-menu-item="shares"]');
    await until('two shares', () => js(`return document.querySelectorAll('[data-shares] [data-upload]').length === 2`));
    await click(`[data-shares] [data-upload="${ident}"] [data-upload-delete]`);
    await until('gone from the list', () => js(`return !document.querySelector('[data-shares] [data-upload="${ident}"]')`));
    await until('deleted on the server', async () => (await fetch(`${UP1.url}i/${ident}`)).status === 404);
    await type('[data-shares] button', KEY.escape);
    await until('shares closed again', () => js(`return !document.querySelector('[data-shares]')`));
  });

  await step('a long paste can go as an encrypted link: the text leaves the box, the link takes its place and previews as text; cancelling puts it back (G14)', async () => {
    if (!UP1) throw new Error('no Up1 server (podman)');
    await click(`.sidebar .item[title="irc.ergo.#blether"]`);
    await until('#blether selected', async () => (await bufferTitle())?.includes('blether'));
    const id = Date.now();
    const body = Array.from({ length: 20 }, (_, i) => `paste ${id} row ${i + 1}`).join('\n');
    const pasteAfterPrefix = async () => {
      await clearComposer();
      await type('.composer textarea', 'see ');
      if (!(await pasteText(body))) throw new Error('20 pasted lines went through');
      await until('the sheet offers an upload', () => js(`return !!document.querySelector('[data-paste-sheet] [data-paste-upload]')`));
    };
    await pasteAfterPrefix();
    // #blether takes multiline input on ergo: one message, so the offer alone opened the sheet.
    const sendLabel = (await text('[data-paste-sheet] [data-paste-send]'))[0].trim();
    if (sendLabel !== 'Send') throw new Error(`send button reads ${JSON.stringify(sendLabel)} on a multiline buffer`);
    await shot('05l-paste-upload');
    await click('[data-paste-sheet] [data-paste-upload]');
    await until('upload sheet for paste.txt', () => js(`return document.querySelector('[data-upload-sheet] strong')?.textContent === 'paste.txt'`));
    if ((await composerValue()) !== 'see ') throw new Error(`pasted text still in the box: ${JSON.stringify(await composerValue())}`);
    // Cancelling the upload puts the text back.
    await clickText('[data-upload-sheet] footer .btn', 'Cancel');
    await until('text back in the box', async () => (await composerValue()) === `see ${body}`);
    // Uploading puts the link where the text was.
    await pasteAfterPrefix();
    await click('[data-paste-sheet] [data-paste-upload]');
    await until('upload sheet', () => js(`return !!document.querySelector('[data-upload-sheet] [data-upload-confirm]')`));
    await click('[data-upload-sheet] [data-upload-confirm]');
    await until('link in place of the text', async () => (await composerValue()).startsWith(`see ${UP1.url}#`));
    const link = (await composerValue()).slice(4).trim();
    await type('.composer textarea', KEY.enter);
    await until('alice received the link', () => ircLog('alice', '#blether').includes(link));
    dev('say', 'bob', '#blether', `pasted ${link}`);
    const row = lastRowWith('pasted ');
    await until('chip', () => js(`return !!(${row})?.querySelector('[data-embed="up1"] [data-embed-show]')`));
    await js(`(${row}).querySelector('[data-embed-show]').click()`);
    await until('the text, decrypted', () => js(`return !!(${row})?.querySelector('.embed pre')?.textContent.includes(arguments[0])`, `paste ${id} row 1`));
    await shot('05l-paste-preview');
    await js(`(${row}).querySelector('[data-embed-hide]').click()`);
    await until('preview hidden', () => js(`return !(${row}).querySelector('.embed pre')`));
    // Uploads off: no offer, and nothing else asks on a multiline buffer.
    await openSettings();
    await clickText('.dialog.settings nav button', 'Uploads');
    await click('.dialog.settings [data-setting="upload_target"] button[data-value="off"]');
    await until('uploads off', () => settings().prefs.upload_target === 'off');
    await closeSettings();
    await clearComposer();
    if (await pasteText(body)) throw new Error('pasted text held back with uploads off');
    await sleep(500);
    if (await js(`return !!document.querySelector('[data-paste-sheet]')`)) throw new Error('paste sheet with uploads off');
    await openSettings();
    await clickText('.dialog.settings nav button', 'Uploads');
    await click('.dialog.settings [data-setting="upload_target"] button[data-value="up1"]');
    await until('uploads on again', () => settings().prefs.upload_target === 'up1');
    await closeSettings();
    await clearComposer();
  });

  await step('click to show: nothing is fetched until the click, then the image comes through blether-media: (F11)', async () => {
    await click(`.sidebar .item[title="irc.ergo.#blether"]`);
    await until('#blether selected', async () => (await bufferTitle())?.includes('blether'));
    const before = MEDIA.hits('/a.png');
    dev('say', 'alice', '#blether', `look at this ${MEDIA.url}/a.png`);
    const row = lastRowWith('look at this');
    await until('preview chip', () => js(`return !!(${row})?.querySelector('[data-embed-show]')`));
    await sleep(500);
    if (MEDIA.hits('/a.png') !== before) throw new Error('fetched before the click');
    await js(`(${row}).querySelector('[data-embed-show]').click()`);
    await until('image shown', () =>
      js(`const i = (${row})?.querySelector('.embed img'); return !!i && i.complete && i.naturalWidth === 120 && i.src.startsWith('blether-media:')`),
    );
    if (MEDIA.hits('/a.png') !== before + 1) throw new Error(`expected one fetch, got ${MEDIA.hits('/a.png') - before}`);
    await shot('05m-preview-click');
    // Hide and show again: the session remembers, nothing is fetched again.
    await js(`(${row}).querySelector('[data-embed-hide]').click()`);
    await until('hidden', () => js(`return !(${row}).querySelector('.embed img') && !!(${row}).querySelector('[data-embed-show]')`));
  });

  await step('automatic mode: images, audio and video expand by themselves, not in messages mentioning NSFW; off shows nothing (F11)', async () => {
    await setMediaMode('auto');
    dev('say', 'alice', '#blether', `auto gif ${MEDIA.url}/a.gif`);
    const gif = lastRowWith('auto gif');
    await until('gif shown without a click', () => js(`const i = (${gif})?.querySelector('.embed img'); return !!i && i.complete && i.naturalWidth === 40`));
    dev('say', 'alice', '#blether', `sound and picture ${MEDIA.url}/a.opus ${MEDIA.url}/a.mp4`);
    const av = lastRowWith('sound and picture');
    let avState = null;
    await until('audio and video playable (from blob: URLs)', async () => {
      avState = await js(`const r = (${av}); const a = r?.querySelector('.embed audio'), v = r?.querySelector('.embed video');
        return { html: r?.querySelector('.embed')?.outerHTML.slice(0, 300), a: a && { rs: a.readyState, err: a.error?.code, msg: a.error?.message, src: a.src },
          v: v && { rs: v.readyState, w: v.videoWidth, err: v.error?.code, msg: v.error?.message, src: v.src }, errs: [...(r?.querySelectorAll('[data-embed-error]') ?? [])].map(e => e.textContent) }`);
      const { a, v } = avState;
      return !!a && !!v && a.rs >= 1 && v.rs >= 1 && a.src.startsWith('blob:') && v.src.startsWith('blob:') && v.w === 160;
    }).catch((e) => {
      throw new Error(`${e.message}: ${JSON.stringify(avState)}; requests ${JSON.stringify([MEDIA.hits('/a.mp4'), MEDIA.hits('/a.opus')])}`);
    });
    if (MEDIA.hits('/a.mp4') !== 1 || MEDIA.hits('/a.opus') !== 1) throw new Error('audio/video not fetched exactly once');
    dev('say', 'alice', '#blether', `NSFW warning ${MEDIA.url}/a.jpg`);
    const nsfw = lastRowWith('NSFW warning');
    await until('nsfw line', () => js(`return !!(${nsfw})?.querySelector('[data-embed-show]')`));
    await sleep(800);
    if (await js(`return !!(${nsfw}).querySelector('.embed img')`)) throw new Error('auto-shown despite NSFW');
    if (MEDIA.hits('/a.jpg') !== 0) throw new Error('NSFW image fetched');
    await shot('05n-preview-auto');
    await setMediaMode('off');
    await until('no previews at all', () => js(`return !document.querySelector('.timeline .embed')`));
    await setMediaMode('click');
  });

  await step('previews can be turned off in one buffer only (F11)', async () => {
    await click('.main header [data-previews-menu]');
    await click('[role=menu] [data-menu-item="previews-off"]');
    await until('override saved', () => Object.values(settings().media_overrides ?? {}).some((m) => m['irc.ergo.#blether'] === false));
    await until('no previews in #blether', () => js(`return !document.querySelector('.timeline .embed')`));
    dev('say', 'alice', '#weechat', `elsewhere ${MEDIA.url}/a.png`);
    await click(`.sidebar .item[title="irc.ergo.#weechat"]`);
    await until('#weechat', async () => (await bufferTitle())?.includes('#weechat'));
    await until('previews in #weechat', () => js(`return !!(${lastRowWith('elsewhere')})?.querySelector('[data-embed-show]')`));
    await click(`.sidebar .item[title="irc.ergo.#blether"]`);
    await until('#blether', async () => (await bufferTitle())?.includes('blether'));
    await click('.main header [data-previews-menu]');
    await click('[role=menu] [data-menu-item="previews-default"]');
    await until('previews back', () => js(`return !!document.querySelector('.timeline .embed')`));
  });

  await step('previews off in settings but on in one buffer: they load there (F11)', async () => {
    await setMediaMode('off');
    await until('no previews', () => js(`return !document.querySelector('.timeline .embed')`));
    await click('.main header [data-previews-menu]');
    await click('[role=menu] [data-menu-item="previews-on"]');
    await until('override saved', () => Object.values(settings().media_overrides ?? {}).some((m) => m['irc.ergo.#blether'] === true));
    const before = MEDIA.hits('/a.gif');
    dev('say', 'alice', '#blether', `only here ${MEDIA.url}/a.gif`);
    const row = lastRowWith('only here');
    await until('chip', () => js(`return !!(${row})?.querySelector('[data-embed-show]')`));
    // As in "click to show": the row may still be drawn again just after it appears, and a
    // click on the chip it replaces is lost. Clicked again while the chip is still there.
    await sleep(500);
    await until('the image, fetched for this buffer', () =>
      js(`const r = (${row}), i = r?.querySelector('.embed img');
        if (i) return i.complete && i.naturalWidth > 0;
        r?.querySelector('[data-embed-show]')?.click();
        const e = r?.querySelector('[data-embed-error]');
        if (e) throw new Error(e.textContent);
        return false;`),
    );
    if (MEDIA.hits('/a.gif') !== before + 1) throw new Error('not fetched once');
    await click('.main header [data-previews-menu]');
    await click('[role=menu] [data-menu-item="previews-default"]');
    await setMediaMode('click');
  });

  /** A preview opened just above the view leaves the first line in view where it was. */
  async function keepsReadingPosition(tag) {
    dev('say', 'alice', '#blether', `${tag} ${MEDIA.url}/a.jpg`);
    const row = lastRowWith(tag);
    await until('chip', () => js(`return !!(${row})?.querySelector('[data-embed-show]')`));
    // Local lines (IRC bots are slowed by WeeChat's anti-flood).
    for (let i = 0; i < 60; i++) weechat('irc.ergo.#blether', `/print filler line ${i}`);
    await until('filler', async () => (await text('.timeline .message')).some((t) => t === 'filler line 59'));
    // The view follows each new line to the bottom; let that settle, or a late follow undoes
    // the scroll below before the timeline has seen it leave the bottom.
    await until('settled at the bottom', async () => {
      const at = () => js(`const t = document.querySelector('.timeline'); return [t.scrollTop, t.scrollHeight - t.scrollTop - t.clientHeight]`);
      const [a] = await at();
      await sleep(150);
      const [b, below] = await at();
      return a === b && below < 2;
    });
    // Put the preview's line just above the view (not at the bottom).
    await js(`const t = document.querySelector('.timeline'), r = (${row});
      t.scrollTop += r.getBoundingClientRect().bottom - t.getBoundingClientRect().top + 30;`);
    await sleep(300);
    const geo = await js(`const t = document.querySelector('.timeline'), r = (${row});
      return { below: t.scrollHeight - t.scrollTop - t.clientHeight, top: t.scrollTop, height: t.scrollHeight, client: t.clientHeight,
        row: r && Math.round(r.getBoundingClientRect().top - t.getBoundingClientRect().top) }`);
    if (geo.below < 200) throw new Error(`not scrolled up: the test needs more lines below the preview ${JSON.stringify(geo)}`);
    const probe = `const t = document.querySelector('.timeline'), top = t.getBoundingClientRect().top;
      const first = [...t.querySelectorAll('[data-anchor]')].find(n => n.getBoundingClientRect().top >= top);
      return { key: first.dataset.anchor, offset: first.getBoundingClientRect().top - top };`;
    const before = await js(probe);
    await js(`window.__dbg = []; const t = document.querySelector('.timeline');
      for (const n of ['blether-anchor', 'blether-reflow', 'scroll']) t.addEventListener(n, () => window.__dbg.push(n + ' ' + Math.round(t.scrollTop) + '/' + t.scrollHeight), true);`);
    await js(`(${row}).querySelector('[data-embed-show]').click()`);
    await until('image loaded above', () => js(`const i = (${row}).querySelector('.embed img'); return !!i && i.complete && i.naturalWidth === 120`));
    await sleep(300);
    const after = await js(`const t = document.querySelector('.timeline'), top = t.getBoundingClientRect().top;
      const n = t.querySelector('[data-anchor="${before.key}"]'); return { key: '${before.key}', offset: n.getBoundingClientRect().top - top };`);
    if (Math.abs(after.offset - before.offset) > 2)
      throw new Error(`reading position moved: ${JSON.stringify(before)} → ${JSON.stringify(after)}; ${JSON.stringify(await js('return window.__dbg'))}`);
    await js(`const t = document.querySelector('.timeline'); t.scrollTop = t.scrollHeight;`);
  }

  await step('opening a preview above the view keeps the reading position (F11)', () => keepsReadingPosition('scrolled away'));

  await step('an Up1 link (as from share.riseup.net) previews decrypted by Blether (F11)', async () => {
    if (!UPLOADED.kept) throw new Error('no upload from the F12 step');
    dev('say', 'alice', '#blether', `encrypted ${UPLOADED.kept}`);
    const row = lastRowWith('encrypted');
    await until('chip', () => js(`return !!(${row})?.querySelector('[data-embed="up1"] [data-embed-show]')`));
    await js(`(${row}).querySelector('[data-embed-show]').click()`);
    await until('decrypted image', () =>
      js(`const i = (${row}).querySelector('.embed img'); return !!i && i.complete && i.naturalWidth === 64 && i.src.startsWith('blether-media:')`),
    );
    await shot('05o-preview-up1');
  });

  await step('settings switch theme and layout', async () => {
    await js(`${sidebarItem('irc.ergo.#blether')}.click()`);
    await until('#blether', async () => (await bufferTitle())?.includes('blether'));
    await click('.sidebar header [title^="Settings"]');
    await until('settings', () => js(`return !!document.querySelector('.seg')`));
    await clickText('[data-setting="theme"] .look', 'Light');
    await until('light theme', () => js(`return document.documentElement.dataset.theme === 'light'`));
    await js(`document.querySelector('.dialog.settings header .icon-btn').click()`);
    await sleep(300);
    await shot('05-light');
    await click('.sidebar header [title^="Settings"]');
    await until('settings', () => js(`return !!document.querySelector('.seg')`));
    await clickText('.seg button', 'Classic IRC');
    await clickText('[data-setting="theme"] .look', 'Dark');
    await js(`document.querySelector('.dialog.settings header .icon-btn').click()`);
    await until('compact', () => js(`return !!document.querySelector('.timeline.compact')`));
    // A nick is a control (it mentions them); a line with no one behind it (a join, the
    // server's notice) is not.
    const prefixes = await js(`return { nickless: [...document.querySelectorAll('.timeline .row.c button.prefix')].filter((b) => !b.title).length,
      plain: document.querySelectorAll('.timeline .row.c span.prefix').length, nicks: document.querySelectorAll('.timeline .row.c button.prefix').length }`);
    if (prefixes.nickless || !prefixes.plain || !prefixes.nicks) throw new Error(`compact prefixes: ${JSON.stringify(prefixes)}`);
    await sleep(300);
    await shot('06-compact-dark');
    await click('.sidebar header [title^="Settings"]');
    await clickText('.seg button', 'Cozy');
    await clickText('[data-setting="theme"] .look', 'System');
    await js(`document.querySelector('.dialog.settings header .icon-btn').click()`);
  });

  await step('Cyber theme: top bar, IRC grid, bundled fonts, accents and scanlines', async () => {
    await openSettings();
    await clickText('.dialog.settings nav button', 'Appearance');
    await clickText('.dialog.settings [data-setting="theme"] .look', 'Cyber');
    await until('cyber theme', () => js(`return document.documentElement.dataset.theme === 'cyber' && document.documentElement.dataset.accent === 'acid'`));
    // Each theme's own settings are in the section named after it.
    await click('.dialog.settings [data-setting="theme_more"] button');
    await until('Cyber section', () =>
      js(`return document.querySelector('.dialog.settings .body').dataset.section === 'Theme' && document.querySelector('.dialog.settings .body h3').textContent === 'Cyber'`),
    );
    await click('.dialog.settings [data-setting="cyber_accent"] button[data-value="blood"]');
    await until('blood accent', () => js(`return document.documentElement.dataset.accent === 'blood'`));
    await until('accent saved', () => settings().prefs.cyber_accent === 'blood');
    await closeSettings();
    await until('top bar', () => js(`return !!document.querySelector('[data-topbar]') && !!document.querySelector('[data-texture]')`));
    // Cozy in Cyber is the IRC grid too, with more space between rows.
    await until('grid', () => js(`return !!document.querySelector('.timeline.compact.cozy-grid') && !document.querySelector('.timeline .avatar')`));
    await until('fonts', () => js(`return document.fonts.check('12px "Chakra Petch"') && document.fonts.check('12px "Blether Cyber Mono"')`));
    const font = await js(`return getComputedStyle(document.querySelector('.timeline .message')).fontFamily`);
    if (!font.startsWith('"Blether Cyber Mono"') && !font.startsWith('Blether Cyber Mono')) throw new Error(`timeline font: ${font}`);
    if (!(await js(`return !!document.querySelector('[data-composer-hints]') && !!document.querySelector('.main header [data-kind-label]')`)))
      throw new Error('composer hints or kind line missing');
    await sleep(300);
    await shot('06c-cyber');
    await setPref('texture', false);
    await until('no scanlines', () => js(`return !document.querySelector('[data-texture]')`));
    await until('saved for Cyber', () => settings().prefs.theme_tuning?.cyber?.texture === false);
  });

  await step('Cyber sizes: per region and part, panel widths, row spacing, built-in window buttons', async () => {
    const range = (selector, value) =>
      js(`const i = document.querySelector(arguments[0]); i.value = String(arguments[1]); i.dispatchEvent(new Event('input', {bubbles: true}));`, selector, value);
    await openSettings();
    await click('.dialog.settings nav [data-section-link="Theme"]');
    await range('.dialog.settings [data-size-key="messages"] input', 2);
    await range('.dialog.settings [data-size-key="messages.nick"] input', 1.5);
    await range('.dialog.settings [data-setting="sidebar_w"] input', 300);
    await range('.dialog.settings [data-setting="row_pad"] input', 10);
    await until('sizes saved', () => {
      const t = settings().prefs.theme_tuning?.cyber ?? {};
      return t.text?.messages === 2 && t.text?.['messages.nick'] === 1.5 && t.sidebar_w === 300 && t.row_pad === 10;
    });
    await closeSettings();
    const scale = settings().prefs.font_scale;
    const m = await js(`const row = document.querySelector('.timeline .row.c'), cs = getComputedStyle(row);
      return { text: getComputedStyle(row.querySelector('.message')).fontSize, nick: getComputedStyle(row.querySelector('.prefix')).fontSize,
        cols: cs.gridTemplateColumns.split(' ').map(parseFloat), pad: cs.paddingTop,
        inner: row.clientWidth - parseFloat(cs.paddingLeft) - parseFloat(cs.paddingRight), sidebar: document.querySelector('.sidebar').offsetWidth, w: innerWidth }`);
    const near = (a, b) => Math.abs(a - b) < 1;
    if (!near(parseFloat(m.text), 13 * 2 * scale) || !near(parseFloat(m.nick), 13 * 3 * scale)) throw new Error(`text sizes: ${JSON.stringify(m)}`);
    // The nick column grows with the nick size, up to 35% of the row.
    if (!near(m.cols[1], Math.min(Math.round(124 * 3 * scale), 0.35 * m.inner)) || !near(m.cols[0], 44 * 2 * scale))
      throw new Error(`grid columns: ${JSON.stringify(m)}`);
    if (m.pad !== '10px') throw new Error(`row spacing: ${JSON.stringify(m)}`);
    if (!near(m.sidebar, Math.min(300 * scale, 0.45 * m.w))) throw new Error(`buffer list width: ${JSON.stringify(m)}`);
    await shot('06d-cyber-sizes');

    // Built in window frame: no system title bar, the buttons in the top bar.
    const decorated = () => js(`return window.__TAURI_INTERNALS__.invoke('plugin:window|is_decorated', { label: 'main' })`);
    await openSettings();
    await click('.dialog.settings nav [data-section-link="Theme"]');
    await click('.dialog.settings [data-setting="frameless"] button[data-value="built-in"]');
    await click('.dialog.settings [data-reset-sizes]');
    await click('.dialog.settings [data-setting="row_pad"] .reset');
    await click('.dialog.settings [data-setting="sidebar_w"] .reset');
    await closeSettings();
    await until('window buttons', async () => (await js(`return !!document.querySelector('[data-topbar] [data-window-controls]')`)) && (await decorated()) === false);
    await until('sizes reset', () => {
      const t = settings().prefs.theme_tuning?.cyber ?? {};
      return !Object.keys(t.text ?? {}).length && t.row_pad == null && t.sidebar_w == null && t.frameless === true;
    }).catch((e) => {
      throw new Error(`${e.message}: ${JSON.stringify(settings().prefs.theme_tuning)}`);
    });

    await openSettings();
    await clickText('.dialog.settings nav button', 'Appearance');
    await clickText('.dialog.settings [data-setting="theme"] .look', 'System');
    await until('system theme', () => js(`return !document.documentElement.dataset.theme && !document.documentElement.dataset.accent`));
    if (!(await js(`return document.querySelector('.dialog.settings nav [data-section-link="Theme"]').textContent.trim() === 'System'`)))
      throw new Error('the theme section is not named after System');
    await closeSettings();
    await until('no top bar', () => js(`return !document.querySelector('[data-topbar]') && !document.querySelector('.timeline.compact')`));
    // The built-in frame was Cyber's: System has the system title bar.
    await until('title bar back', async () => (await decorated()) === true);
    const k = await js(`return document.documentElement.style.getPropertyValue('--k-messages')`);
    if (Number(k) !== settings().prefs.font_scale) throw new Error(`Cyber's sizes left behind: --k-messages ${k}`);
  });

  // The looks of lib/looks.ts: each one's root attributes, its own markup and its bundled fonts.
  const LOOKS = [
    { name: 'River', id: 'river', scheme: 'light', accent: 'blue', hooks: ['[data-topbar]', '[data-heat]', '[data-nick-avatar]', '[data-composer-hints]'], fonts: ['Blether Instrument Sans'] },
    { name: 'Constellation', id: 'constellation', scheme: 'dark', accent: 'amber', hooks: ['[data-pulse-bar]'], fonts: ['Blether Inter', 'Blether Space Grotesk'] },
    { name: 'Console', id: 'console', scheme: 'dark', accent: 'orange', hooks: ['[data-status-line]', '.timeline.compact', '.sidebar .item .num', '[data-composer-hints]'], fonts: ['Blether Plex Mono'] },
    { name: 'Threads', id: 'threads', scheme: 'light', accent: 'teal', hooks: ['[data-topbar]', '[data-nick-avatar]'], fonts: ['Blether Inter', 'Blether Bricolage'] },
    { name: 'Riso', id: 'riso', scheme: 'light', accent: 'pink', hooks: ['[data-topbar]'], fonts: ['Blether Archivo', 'Blether Space Mono'] },
    { name: 'Abyss', id: 'abyss', scheme: 'dark', accent: 'glow', hooks: ['[data-topbar]', '[data-gauge]', '[data-nick-avatar]'], fonts: ['Blether Figtree', 'Blether Sora'] },
    { name: 'Concrete', id: 'concrete', scheme: 'light', accent: 'signal', hooks: ['[data-topbar]', '[data-number-block]', '[data-buffer-table-head]', '.timeline.compact', '.sidebar .item .num'], fonts: ['Blether Inter Tight'] },
    { name: 'Ember', id: 'ember', scheme: 'dark', accent: 'ember', hooks: ['[data-topbar]', '[data-faces]'], fonts: ['Blether Atkinson', 'Blether Fraunces'] },
  ];
  const ALL_HOOKS = [...new Set(LOOKS.flatMap((l) => l.hooks)), '[data-texture]'];
  /** Choose a theme card in Settings → Appearance. */
  async function chooseLook(name) {
    await openSettings();
    await clickText('.dialog.settings nav button', 'Appearance');
    if (!(await clickText('.dialog.settings [data-setting="theme"] .look', name))) throw new Error(`no theme card ${name}`);
  }
  const root = () => js(`const d = document.documentElement.dataset; return { theme: d.theme ?? null, scheme: d.scheme ?? null, accent: d.accent ?? null }`);
  /** The root attributes are these (WebDriver may return the keys in any order). */
  const rootIs = async (want) => {
    const r = await root();
    return r.theme === want.theme && r.scheme === want.scheme && r.accent === want.accent;
  };

  await step('the eight looks: attributes, their own markup, bundled fonts, and nothing left of the others', async () => {
    // Something to show: unread lines and a mention elsewhere, recent speakers here.
    await js(`${sidebarItem('irc.ergo.#blether')}.click()`);
    await until('#blether', async () => (await bufferTitle())?.includes('blether'));
    dev('say', 'alice', '#blether', 'looks: a line from alice for the faces');
    dev('say', 'alice', '#weechat', 'looks: unread lines elsewhere');
    dev('say', 'alice', '#weechat', 'blether: and a mention');
    await until('activity elsewhere', () => js(`return !!${sidebarItem('irc.ergo.#weechat')}.querySelector('.badge.hl')`));
    const truncated = [];
    for (const l of LOOKS) {
      await chooseLook(l.name);
      await until(`${l.id} applied`, () => rootIs({ theme: l.id, scheme: l.scheme, accent: l.accent }));
      const more = await js(`return document.querySelector('.dialog.settings [data-setting="theme_more"] button')?.textContent.trim()`);
      if (more !== `${l.name} settings`) throw new Error(`${l.id}: theme settings button reads ${more}`);
      await closeSettings();
      // Every look has the kind line above the title.
      await until(`${l.id}: kind line`, () => js(`return !!document.querySelector('.main header [data-kind-label]')`));
      for (const h of l.hooks) await until(`${l.id}: ${h}`, () => js(`return !!document.querySelector(arguments[0])`, h));
      const stray = await js(`return arguments[0].filter((h) => document.querySelector(h))`, ALL_HOOKS.filter((h) => !l.hooks.includes(h)));
      if (stray.length) throw new Error(`${l.id}: markup of another theme: ${stray.join(', ')}`);
      for (const f of l.fonts)
        await until(`${l.id}: font ${f}`, () =>
          js(`return [...document.fonts].some((x) => x.family.replace(/["']/g, '') === arguments[0] && x.status === 'loaded')`, f),
        );
      // The shell fits the window under the theme's bar.
      const g = await js(`const s = document.querySelector('.shell').getBoundingClientRect(), c = document.querySelector('.composer').getBoundingClientRect();
        return { top: s.top, bottom: s.bottom, composer: c.bottom, h: innerHeight, page: document.scrollingElement.scrollTop }`);
      if (Math.abs(g.bottom - g.h) > 1 || g.composer > g.h + 1 || g.page) throw new Error(`${l.id}: shell outside the window: ${JSON.stringify(g)}`);
      if (l.id === 'concrete') {
        // The red block: messages in the last hour, the buffer's number in its corner.
        const block = () => js(`const b = document.querySelector('[data-number-block]');
          return { pace: b.querySelector('[data-pace]').textContent.trim(), no: b.querySelector('[data-buffer-no]').textContent.trim(),
            label: b.querySelector('small').textContent.trim(), num: ${sidebarItem('irc.ergo.#blether')}.querySelector('.num')?.textContent.trim() }`);
        const before = await block();
        if (!/^\d+\+?$/.test(before.pace) || before.label !== 'Last hour') throw new Error(`concrete: block reads ${JSON.stringify(before)}`);
        if (before.no !== before.num) throw new Error(`concrete: corner number ${before.no}, buffer table ${before.num}`);
        dev('say', 'alice', '#blether', 'looks: one more for the pace');
        // "N+" when every loaded line is from the last hour (a busy relay): it stays "N+1+".
        const want = `${parseInt(before.pace, 10) + 1}${before.pace.endsWith('+') ? '+' : ''}`;
        await until(`pace counts the new line (${before.pace} → ${want})`, async () => (await block()).pace === want);
      }
      await sleep(300);
      // The profile name ("Dev relay") fits beside the sidebar's buttons at this window size.
      // WebKit reports no overflow in scrollWidth for text cut by text-overflow, so measure the text itself.
      const name = await js(`const n = document.querySelector('.sidebar > header .profile strong');
        if (!n) return null;
        const r = document.createRange(); r.selectNodeContents(n);
        return { text: n.textContent, need: Math.ceil(r.getBoundingClientRect().width), has: n.getBoundingClientRect().width }`);
      if (!name) throw new Error(`${l.id}: no profile name in the sidebar`);
      console.log(`    ${l.id}: profile name needs ${name.need}px, has ${Math.round(name.has)}px`);
      if (name.need > name.has + 0.5) truncated.push(`${l.id} (${Math.round(name.has)}px of ${name.need}px)`);
      await shot(`06e-${l.id}`);
    }
    if (truncated.length) throw new Error(`profile name cut short in: ${truncated.join(', ')}`);
  });

  await step('a look keeps the accent chosen for it', async () => {
    await chooseLook('River');
    await click('.dialog.settings nav [data-section-link="Theme"]');
    await click('.dialog.settings [data-setting="accent"] button[data-value="teal"]');
    await until('teal', async () => (await root()).accent === 'teal');
    await until('accent saved', () => settings().prefs.theme_accents?.river === 'teal');
    await click('.dialog.settings nav [data-section-link="Appearance"]');
    await clickText('.dialog.settings [data-setting="theme"] .look', 'Riso');
    await until('riso, its own default', () => rootIs({ theme: 'riso', scheme: 'light', accent: 'pink' }));
    await clickText('.dialog.settings [data-setting="theme"] .look', 'River');
    await until('river, teal again', async () => (await root()).accent === 'teal');
    await closeSettings();
    await sleep(300);
    await shot('06f-river-teal');
    await chooseLook('System');
    await until('system', () => rootIs({ theme: null, scheme: null, accent: null }));
    await closeSettings();
    const left = await js(`return arguments[0].filter((h) => document.querySelector(h))`, [...ALL_HOOKS.filter((h) => h !== '[data-composer-hints]'), '[data-kind-label]']);
    if (left.length) throw new Error(`left behind in System: ${left.join(', ')}`);
    if (await js(`return !!document.querySelector('[data-composer-hints]')`)) throw new Error('composer hints left behind in System');
  });

  await step('every theme has its own sizes, widths, bar, frame and texture, as Cyber does', async () => {
    const range = (selector, value) =>
      js(`const i = document.querySelector(arguments[0]); i.value = String(arguments[1]); i.dispatchEvent(new Event('input', {bubbles: true}));`, selector, value);
    const theme = async (name) => {
      await chooseLook(name);
      await click('.dialog.settings nav [data-section-link="Theme"]');
      await until(`${name} section`, () => js(`return document.querySelector('.dialog.settings .body h3').textContent === arguments[0]`, name));
    };
    // Font sizes in px of a few parts, and the buffer list's width.
    const measure = () =>
      js(`const fs = (s) => { const e = document.querySelector(s); return e ? parseFloat(getComputedStyle(e).fontSize) : null; };
        return { name: fs('.sidebar .item .label'), badge: fs('.sidebar .item .badge'), glyph: fs('.sidebar .item .glyph') ?? fs('.sidebar .item .num'),
          text: fs('.timeline .message'), nick: fs('.timeline .head .nick') ?? fs('.timeline .row.c .prefix'), time: fs('.timeline .time'),
          title: fs('.main > header h1'), composer: fs('.composer textarea'), sidebar: document.querySelector('.sidebar').getBoundingClientRect().width };`);
    const near = (a, b) => Math.abs(a - b) <= Math.max(0.6, b * 0.02);
    await js(`${sidebarItem('irc.ergo.#blether')}.click()`);
    await until('#blether', async () => (await bufferTitle())?.includes('blether'));
    dev('say', 'alice', '#weechat', 'sizes: an unread line for a badge');
    for (const name of ['River', 'Console', 'Dark']) {
      await chooseLook(name);
      await closeSettings();
      await until(`${name}: a badge`, () => js(`return !!document.querySelector('.sidebar .item .badge')`));
      await sleep(200);
      const before = await measure();
      // A region grows as a whole; one part grows alone, never twice over (badges sit in a name row).
      await theme(name);
      await range('.dialog.settings [data-size-key="sidebar"] input', 1.5);
      await range('.dialog.settings [data-size-key="messages.text"] input', 2);
      await range('.dialog.settings [data-size-key="sidebar.badges"] input', 2);
      await range('.dialog.settings [data-size-key="sidebar.names"] input', 1.2);
      await range('.dialog.settings [data-size-key="header.title"] input', 1.25);
      const id = name.toLowerCase();
      await until(`${name}: sizes saved`, () => {
        const t = settings().prefs.theme_tuning?.[id]?.text ?? {};
        return t.sidebar === 1.5 && t['messages.text'] === 2 && t['sidebar.badges'] === 2 && t['sidebar.names'] === 1.2 && t['header.title'] === 1.25;
      });
      await closeSettings();
      await sleep(300);
      const after = await measure();
      const want = { name: 1.8, badge: 3, glyph: 1.5, text: 2, nick: 1, time: 1, title: 1.25, composer: 1 };
      const wrong = Object.entries(want).filter(([k, f]) => before[k] != null && !near(after[k], before[k] * f));
      if (wrong.length) throw new Error(`${name}: ${wrong.map(([k, f]) => `${k} ${before[k]} → ${after[k]}, want ×${f}`).join('; ')}`);
      if (!(after.sidebar > before.sidebar * 1.3)) throw new Error(`${name}: the buffer list did not grow: ${before.sidebar} → ${after.sidebar}`);
      await shot(`06g-${id}-sizes`);
      // A width of its own, then back to the theme's default with everything else.
      await theme(name);
      await range('.dialog.settings [data-setting="sidebar_w"] input', 220);
      await until(`${name}: width saved`, () => settings().prefs.theme_tuning?.[id]?.sidebar_w === 220);
      await until(`${name}: 220 px × 150%`, () => js(`return Math.abs(document.querySelector('.sidebar').getBoundingClientRect().width - 330 * arguments[0]) < 1.5`, settings().prefs.font_scale));
      await click('.dialog.settings [data-reset-sizes]');
      await click('.dialog.settings [data-setting="sidebar_w"] .reset');
      await until(`${name}: reset`, () => !settings().prefs.theme_tuning?.[id]);
      await closeSettings();
      await sleep(300);
      const reset = await measure();
      const off = Object.keys(want).filter((k) => before[k] != null && !near(reset[k], before[k]));
      if (off.length || !near(reset.sidebar, before.sidebar)) throw new Error(`${name}: not back after reset: ${JSON.stringify({ before, reset })}`);
    }

    // Each theme keeps its own: River's sizes stay River's.
    await theme('River');
    await range('.dialog.settings [data-size-key="messages"] input', 1.5);
    await until('river messages saved', () => settings().prefs.theme_tuning?.river?.text?.messages === 1.5);
    await chooseLook('Dark');
    await closeSettings();
    const k = await js(`return Number(document.documentElement.style.getPropertyValue('--f-messages'))`);
    if (k !== 1) throw new Error(`River's messages size leaked into Dark: --f-messages ${k}`);
    if (settings().prefs.theme_tuning?.river?.text?.messages !== 1.5) throw new Error('River lost its size');
    // The reading position holds with Messages at 150% too.
    await theme('Dark');
    await range('.dialog.settings [data-size-key="messages"] input', 1.5);
    await closeSettings();
    await setMediaMode('click');
    await keepsReadingPosition('scaled away');
    await theme('Dark');
    await click('.dialog.settings [data-reset-sizes]');

    // A built-in frame in a theme with no bar: the bar comes with it, the window buttons in it.
    const decorated = () => js(`return window.__TAURI_INTERNALS__.invoke('plugin:window|is_decorated', { label: 'main' })`);
    if (await js(`return !!document.querySelector('[data-topbar]')`)) throw new Error('Dark has a bar by default');
    await click('.dialog.settings [data-setting="frameless"] button[data-value="built-in"]');
    await until('bar row forced on', () => js(`const i = document.querySelector('.dialog.settings [data-setting="bar"] input'); return i.checked && i.disabled`));
    await closeSettings();
    await until('Dark: window buttons in its bar', async () => (await js(`return !!document.querySelector('[data-topbar] [data-window-controls]')`)) && (await decorated()) === false);
    await shot('06h-dark-frameless');
    await theme('Dark');
    await click('.dialog.settings [data-setting="frameless"] button[data-value="system"]');
    await closeSettings();
    await until('Dark: title bar back, no bar', async () => (await decorated()) === true && !(await js(`return !!document.querySelector('[data-topbar]')`)));
    // Preferences are written once the changes stop: wait for the file.
    await until('Dark keeps no tuning', () => !settings().prefs.theme_tuning?.dark);

    // A look's texture, out of the pointer's way; System, Light and Dark have none to offer.
    if (await js(`return !!document.querySelector('.dialog.settings [data-setting="texture"]')`)) throw new Error('Dark offers a texture');
    await theme('Riso');
    await click('.dialog.settings [data-setting="texture"] input');
    await closeSettings();
    await until('texture', () => js(`const t = document.querySelector('[data-texture]'); return !!t && getComputedStyle(t).pointerEvents === 'none' && getComputedStyle(t).backgroundImage !== 'none'`));
    await sleep(300);
    await shot('06i-riso-texture');
    // Clicks go through it.
    await js(`${sidebarItem('irc.ergo.#weechat')}.click()`);
    await until('#weechat through the texture', async () => (await bufferTitle())?.includes('#weechat'));
    await js(`${sidebarItem('irc.ergo.#blether')}.click()`);
    // The kind line, the prompt and the quick switch's title and hints.
    await until('Riso: kind line and prompt', () => js(`return !!document.querySelector('[data-kind-label]') && document.querySelector('.composer .me .caret')?.textContent.trim() === '→'`));
    await click('.sidebar > .jump');
    await until('Riso: quick switch chrome', () => js(`return !!document.querySelector('[data-switcher-title]') && !!document.querySelector('[data-switcher-hints]') && document.querySelector('.switcher .prompt')?.textContent === '→'`));
    await js(`document.querySelector('.backdrop').click()`);
    await theme('Riso');
    await click('.dialog.settings [data-setting="bar"] input');
    await closeSettings();
    await until('Riso without its bar', () => js(`return !document.querySelector('[data-topbar]') && Math.round(document.querySelector('.shell').getBoundingClientRect().top) === 0`));
    await until('Riso tuning saved', () => {
      const t = settings().prefs.theme_tuning?.riso;
      return t?.texture === true && t?.bar === false;
    });
    await chooseLook('System');
    await closeSettings();
    await until('System: none of it', () =>
      js(`return !document.querySelector('[data-texture]') && !document.querySelector('[data-topbar]') && !document.querySelector('[data-kind-label]') && !document.querySelector('.composer .me .caret')`),
    );
    await click('.sidebar > .jump');
    await until('System quick switch', () => js(`return !!document.querySelector('.dialog.switcher')`));
    if (await js(`return !!document.querySelector('[data-switcher-title]') || !!document.querySelector('.switcher .prompt')`)) throw new Error('System quick switch has the looks\' chrome');
    await js(`document.querySelector('.backdrop').click()`);
  });

  // ---- Layout: window sizes, long lists, drawer and member overlay ----
  const LAYOUT_CHANNELS = Array.from({ length: 45 }, (_, i) => `#layout${i}`);
  /** Where the main panels are, against the window. */
  const geometry = () =>
    js(`const r = (s) => document.querySelector(s)?.getBoundingClientRect() ?? null;
      const nav = document.querySelector('.sidebar nav'), side = document.querySelector('.sidebar');
      return { w: innerWidth, h: innerHeight, shell: r('.shell'), header: r('.main header'), composer: r('.composer'), nav: r('.sidebar nav'),
        navScroll: [nav.scrollHeight, nav.clientHeight], nicklistInline: !!document.querySelector('.view > .nicklist'),
        sidebarShown: getComputedStyle(side).visibility === 'visible' && side.getBoundingClientRect().right > 0,
        drawerButton: !!document.querySelector('[data-open-sidebar]'), pageScroll: [document.scrollingElement.scrollTop, document.getElementById('app').scrollTop] };`);

  await step('with many buffers every panel stays inside the window at any size; the buffer list scrolls', async () => {
    weechat('irc.server.ergo', `/join ${LAYOUT_CHANNELS.join(',')}`);
    await until('the channels in the sidebar', () => js(`return !!(${sidebarItem('irc.ergo.#layout44')})`), 30000);
    await js(`${sidebarItem('irc.ergo.#blether')}.click()`);
    await until('#blether selected', async () => (await bufferTitle())?.includes('blether'));
    for (const [w, h, sidebar, nicklist] of [
      [1240, 800, true, true],
      [880, 640, true, false],
      [480, 600, false, false],
      [360, 420, false, false],
    ]) {
      const inner = await windowSize(w, h);
      if (inner[0] !== w) throw new Error(`window not resized to ${w}×${h}: ${inner}`);
      await sleep(200);
      const g = await geometry();
      const at = `${w}×${h}: ${JSON.stringify(g)}`;
      if (Math.round(g.shell.top) !== 0 || Math.round(g.shell.height) !== g.h) throw new Error(`shell is not the window's height at ${at}`);
      if (g.header.top < 0 || g.composer.bottom > g.h || g.composer.top < g.header.bottom) throw new Error(`header or composer outside the window at ${at}`);
      if (g.nav.bottom > g.h + 1) throw new Error(`buffer list taller than the window at ${at}`);
      if (g.navScroll[0] <= g.navScroll[1]) throw new Error(`the buffer list does not scroll at ${at}`);
      if (g.pageScroll[0] || g.pageScroll[1]) throw new Error(`the page itself scrolled at ${at}`);
      if (g.sidebarShown !== sidebar || g.drawerButton === sidebar) throw new Error(`sidebar inline should be ${sidebar} at ${at}`);
      if (g.nicklistInline !== nicklist) throw new Error(`nicklist inline should be ${nicklist} at ${at}`);
      await shot(`07-layout-${w}x${h}`);
    }
    // The last buffer can be scrolled to and opened.
    await windowSize(1240, 800);
    await js(`document.querySelector('.sidebar nav').scrollTop = 1e6`);
    await click(`.sidebar .item[title="irc.ergo.#layout44"]`);
    await until('#layout44 selected', async () => (await bufferTitle())?.includes('layout44'));
  });

  await step('the Members button hides and shows the member list beside the chat (and saves it)', async () => {
    await js(`${sidebarItem('irc.ergo.#blether')}.click()`);
    await until('nicklist', () => js(`return !!document.querySelector('.view > .nicklist')`));
    await click('[data-members]');
    await until('nicklist hidden', () => js(`return !document.querySelector('.nicklist')`));
    await until('saved off', () => settings().prefs.show_nicklist === false);
    await click('[data-members]');
    await until('nicklist back', () => js(`return !!document.querySelector('.view > .nicklist')`));
    await until('saved on', () => settings().prefs.show_nicklist === true);
  });

  await step('a narrow window opens the member list over the chat; picking a nick opens the chat and closes it', async () => {
    await windowSize(880, 640);
    await until('no inline nicklist', () => js(`return !document.querySelector('.nicklist')`));
    await click('[data-members]');
    await until('overlay', () => js(`return !!document.querySelector('[data-nicklist-overlay] .nicklist')`));
    const nicks = await text('[data-nicklist-overlay] li button');
    if (!nicks.some((t) => t.replace(/\s+/g, '') === '@alice')) throw new Error(`overlay nicks: ${nicks}`);
    await shot('08-members-overlay');
    await js(`[...document.querySelectorAll('[data-nicklist-overlay] li button')].find(b => b.textContent.replace(/\\s+/g, '') === '@alice').click()`);
    await until('query opened', async () => (await bufferTitle())?.includes('alice'));
    await until('overlay closed', () => js(`return !document.querySelector('[data-nicklist-overlay]')`));
    await sleep(500); // past the wait before preferences are written
    if (settings().prefs.show_nicklist !== true) throw new Error('the overlay changed the saved preference');
    await js(`${sidebarItem('irc.ergo.#blether')}.click()`);
    await until('#blether again', async () => (await bufferTitle())?.includes('blether'));
    // The header stays usable while it is open: Members closes it again.
    await click('[data-members]');
    await until('overlay again', () => js(`return !!document.querySelector('[data-nicklist-overlay]')`));
    await click('[data-members]');
    await until('closed by its button', () => js(`return !document.querySelector('[data-nicklist-overlay]')`));
    await clearComposer();
  });

  await step('a narrow window keeps the buffer list in a drawer: it shows activity elsewhere, and closes on a choice or Escape', async () => {
    await windowSize(480, 640);
    await until('drawer button', () => js(`return !!document.querySelector('[data-open-sidebar]')`));
    if (await js(`return !!document.querySelector('[data-attention]')`)) await js(`${sidebarItem('irc.ergo.alice')}?.click()`);
    await js(`${sidebarItem('irc.ergo.#blether')}.click()`);
    dev('say', 'alice', 'blether', `psst ${Date.now()}`);
    await until('attention dot', () => js(`return !!document.querySelector('[data-attention]')`));
    await click('[data-open-sidebar]');
    await until('drawer open', () => js(`return getComputedStyle(document.querySelector('.sidebar')).visibility === 'visible'`));
    await sleep(250);
    await shot('09-drawer');
    await click(`.sidebar .item[title="irc.ergo.#weechat"]`);
    await until('#weechat selected', async () => (await bufferTitle())?.includes('#weechat'));
    // Closed once its slide-out has ended (until then it still covers the header's left end).
    const drawerHidden = () => js(`return !document.querySelector('.shell.open') && getComputedStyle(document.querySelector('.sidebar')).visibility === 'hidden'`);
    await until('drawer closed', drawerHidden);
    await click('[data-open-sidebar]');
    await until('drawer open again', () => js(`return !!document.querySelector('.shell.open')`));
    await js(`window.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }))`);
    await until('closed by Escape', drawerHidden);
    await click('[data-open-sidebar]');
    await until('drawer open once more', () => js(`return !!document.querySelector('[data-sidebar-scrim]')`));
    // The scrim's centre is under the drawer: click the part beside it.
    await js(`const s = document.querySelector('[data-sidebar-scrim]'), d = document.querySelector('.sidebar').getBoundingClientRect();
      const x = (d.right + innerWidth) / 2, y = innerHeight / 2;
      if (document.elementFromPoint(x, y) !== s) throw new Error('scrim not exposed beside the drawer');
      s.click();`);
    await until('closed by the scrim', () => js(`return !document.querySelector('.shell.open')`));
    // Back to a wide window: no drawer button, the sidebar is beside the chat again.
    await windowSize(1240, 800);
    await until('inline sidebar', () => js(`return !document.querySelector('[data-open-sidebar]') && getComputedStyle(document.querySelector('.sidebar')).position !== 'absolute'`));
    weechat('irc.server.ergo', `/allchan -include=#layout* /close`);
    await until('layout channels closed', () => js(`return !(${sidebarItem('irc.ergo.#layout0')})`), 20000);
  });

  await step('preferences are persisted by the backend', async () => {
    const saved = JSON.parse(readFileSync(join(config, 'blether/settings.json'), 'utf8'));
    if (saved.prefs.layout !== 'cozy' || saved.profiles[0]?.name !== 'Dev relay') throw new Error(JSON.stringify(saved));
    const secrets = JSON.parse(readFileSync(join(config, 'blether/secrets.json'), 'utf8'));
    if (!Object.values(secrets).includes('dev-password')) throw new Error('password not stored');
  });

  console.log(`\n${passedCount()} passed`);
  await stopApp();
  await UP1?.stop();
} catch (e) {
  reportFailure(e);
  console.log(`\n${passedCount()} passed, 1 failed`);
  await stopApp();
  await UP1?.stop();
  process.exit(1);
}
