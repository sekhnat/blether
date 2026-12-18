// Managing a connected WeeChat from Settings, against a real WeeChat (weechat-testkit `serve`)
// and a real IRC server (ergo, podman): Networks (add, edit, disconnect, connect, remove),
// joining channels from the buffer list (by name and from the network's /list), WeeChat options
// (search, change, reset, help) and Scripts (from a repository served here: allow downloads,
// install, unload, remove).
//
//   cargo build -p weechat-testkit --example serve --example ergo && cargo tauri build --no-bundle --features test-hooks
//   node ui/e2e/weechat.e2e.mjs [screenshot-dir]
import { createHash } from 'node:crypto';
import { readFileSync } from 'node:fs';
import { createServer } from 'node:http';
import { mkdtempSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { gzipSync } from 'node:zlib';
import {
  bufferTitle,
  click,
  closeSettings,
  js,
  openSettings,
  passedCount,
  reportFailure,
  serveErgo,
  serveWeechat,
  setShotsDir,
  shot,
  sidebarItem,
  startApp,
  statusText,
  step,
  stopApp,
  text,
  type,
  until,
} from './lib.mjs';

const SHOTS = resolve(process.argv[2] ?? join(tmpdir(), 'blether-e2e'));
setShotsDir(SHOTS);
const config = mkdtempSync(join(tmpdir(), 'blether-e2e-config-'));

/** Set an input's value as typing would (Svelte listens to `input`), then `change` if asked. */
const setValue = (css, value, change = false) =>
  js(
    `const i = document.querySelector(arguments[0]); i.value = arguments[1]; i.dispatchEvent(new Event('input', { bubbles: true }));
     if (arguments[2]) i.dispatchEvent(new Event('change', { bubbles: true }));`,
    css,
    value,
    change,
  );
const jsClick = (css) => js(`document.querySelector(arguments[0]).click()`, css);
const exists = (css) => js(`return !!document.querySelector(arguments[0])`, css);
const textOf = (css) => js(`return document.querySelector(arguments[0])?.textContent.trim() ?? null`, css);

async function section(name) {
  await openSettings();
  await click(`.dialog.settings nav [data-section-link="${name}"]`);
  await until(`section ${name}`, () => js(`return document.querySelector('.dialog.settings .body')?.dataset.section === arguments[0]`, name));
}

/** A script repository as weechat.org serves it (one element a line), and the script. */
function serveScripts() {
  const script = "import weechat\nweechat.register('hello', 'e2e', '1.0', 'MIT', 'says hello', '', '')\n";
  let port = 0;
  const xml = () =>
    [
      '<?xml version="1.0" encoding="utf-8"?>',
      '<plugins>',
      '  <plugin id="1">',
      '    <popularity>1</popularity>',
      '    <name>hello</name>',
      '    <version>1.0</version>',
      `    <url>http://127.0.0.1:${port}/hello.py</url>`,
      '    <language>python</language>',
      '    <license>MIT</license>',
      '    <md5sum></md5sum>',
      `    <sha512sum>${createHash('sha512').update(script).digest('hex')}</sha512sum>`,
      '    <tags>test,greeting</tags>',
      '    <desc_en>Says hello.</desc_en>',
      '    <disabled></disabled>',
      '    <requirements></requirements>',
      '    <min_weechat>1.0</min_weechat>',
      '    <max_weechat></max_weechat>',
      '    <author>e2e</author>',
      '    <mail>e2e</mail>',
      '    <added>2025-01-01 00:00:00+00:00</added>',
      '    <updated>2025-01-02 00:00:00+00:00</updated>',
      '  </plugin>',
      '</plugins>',
    ].join('\n');
  const server = createServer((req, res) => {
    if (req.url === '/plugins.xml.gz') res.end(gzipSync(xml()));
    else if (req.url === '/hello.py') res.end(script);
    else res.writeHead(404).end();
  });
  return new Promise((r) =>
    server.listen(0, '127.0.0.1', () => {
      port = server.address().port;
      r({ url: `http://127.0.0.1:${port}/plugins.xml.gz`, allow: `127.0.0.1:${port}`, close: () => server.close() });
    }),
  );
}

let ERGO = null;
let P = null;
let REPO = null;
try {
  console.log(`Blether WeeChat management e2e — screenshots in ${SHOTS}`);
  ERGO = await serveErgo();
  if (!ERGO) throw new Error('no IRC server (podman and the ergo image are needed)');
  P = await serveWeechat(['--script', 'lines.py']);
  REPO = await serveScripts();
  // The list's address comes from WeeChat, so Blether fetches it only from public addresses
  // (or this test's server, in a test-hooks build).
  await startApp({ XDG_CONFIG_HOME: config, BLETHER_SECRETS: 'file', BLETHER_MEDIA_ALLOW: REPO.allow });

  await step('connects to the relay', async () => {
    await until('connect form', () => exists('.kinds'));
    await type('input[placeholder="https://chat.example.org:9001"]', P.url);
    await type('.form input[type="password"]', P.password);
    await click('.form button.primary');
    await until('connected', async () => (await statusText()).startsWith('Connected'), 20000);
  });

  await step('Settings → Networks: none yet; Add a network sets one up, connects it and joins its channel', async () => {
    await section('Networks');
    await until('empty', () => exists('[data-networks-empty]'));
    await click('[data-network-add]');
    await until('dialog', () => exists('[data-irc-setup]'));
    const title = await textOf('[data-irc-setup] h2');
    if (title !== 'Add an IRC network') throw new Error(`title: ${title}`);
    await click('[data-irc-setup] [data-network="other"]');
    await setValue('[data-irc-setup] [data-irc-host]', '127.0.0.1');
    await setValue('[data-irc-setup] [data-irc-port]', String(ERGO.port));
    await setValue('[data-irc-setup] [data-irc-nick]', 'netse2e');
    await setValue('[data-irc-setup] [data-irc-channels]', '#first');
    await click('[data-irc-setup] [data-irc-tls]');
    await click('[data-irc-setup] [data-irc-setup-connect]');
    await until('dialog closed (welcome)', async () => !(await exists('[data-irc-setup]')), 30000);
    await until('channel joined', () => js(`return !!${sidebarItem('irc.net127.#first')}`), 20000);
    await until('listed, connected', async () => (await textOf('[data-network-row="net127"] [data-network-state]')) === 'Connected', 10000);
    const row = await textOf('[data-network-row="net127"]');
    if (!row.includes('netse2e') || !row.includes('#first') || !row.includes(`127.0.0.1/${ERGO.port}`)) throw new Error(row);
    await shot('50-networks');
  });

  await step('Edit: the form is filled in, the sign-in kept; saving reconnects and joins the channel added', async () => {
    await click('[data-network-row="net127"] [data-network-edit]');
    await until('edit dialog', () => exists('[data-irc-setup][data-irc-edit="net127"]'));
    const nick = await js(`return document.querySelector('[data-irc-setup] [data-irc-nick]').value`);
    if (nick !== 'netse2e') throw new Error(`nick ${nick}`);
    if (!(await exists('[data-irc-setup] [data-sign-in="keep"][aria-checked="true"]'))) throw new Error('sign-in not kept');
    if (await exists('[data-irc-setup] [data-network="libera"]')) throw new Error('network choice shown when editing');
    const channels = await js(`return document.querySelector('[data-irc-setup] [data-irc-channels]').value`);
    if (channels !== '#first') throw new Error(`channels ${channels}`);
    await shot('51-network-edit');
    await setValue('[data-irc-setup] [data-irc-channels]', '#first, #second');
    await click('[data-irc-setup] [data-irc-setup-connect]');
    await until('dialog closed', async () => !(await exists('[data-irc-setup]')), 30000);
    await until('#second joined', () => js(`return !!${sidebarItem('irc.net127.#second')}`), 20000);
    await until('row updated', async () => (await textOf('[data-network-row="net127"]'))?.includes('#second'));
  });

  await step('Disconnect and Connect', async () => {
    await click('[data-network-row="net127"] [data-network-disconnect]');
    await until('not connected', async () => (await textOf('[data-network-row="net127"] [data-network-state]')) === 'Not connected', 10000);
    await click('[data-network-row="net127"] [data-network-connect]');
    await until('connected again', async () => (await textOf('[data-network-row="net127"] [data-network-state]')) === 'Connected', 20000);
    await closeSettings();
  });

  await step('+ in the buffer list joins a channel by name, and opens it', async () => {
    await until('join button', () => exists('[data-join-open="net127"]'));
    await jsClick('[data-join-open="net127"]');
    await until('join dialog', () => exists('[data-join="net127"]'));
    await setValue('[data-join] [data-join-channel]', 'typed');
    await click('[data-join] [data-join-submit]');
    await until('dialog closed', async () => !(await exists('[data-join]')));
    await until('#typed shown', async () => (await bufferTitle())?.includes('#typed') || !!(await js(`return ${sidebarItem('irc.net127.#typed')}?.classList.contains('active')`)), 15000);
  });

  await step('… or from the network\'s channel list, searched; the list buffer closes with the dialog', async () => {
    await jsClick('[data-join-open="net127"]');
    await until('join dialog', () => exists('[data-join="net127"]'));
    await click('[data-join] [data-join-browse]');
    await until('channels listed', async () => (await text('[data-join] [data-join-pick]')).length >= 3, 20000);
    const listed = await js(`return [...document.querySelectorAll('[data-join] [data-join-pick]')].map((b) => b.dataset.joinPick)`);
    for (const c of ['#first', '#second', '#typed']) if (!listed.includes(c)) throw new Error(`listed: ${listed}`);
    await shot('52-join-list');
    await setValue('[data-join] [data-join-filter]', 'sec');
    await until('filtered', async () => {
      const l = await js(`return [...document.querySelectorAll('[data-join] [data-join-pick]')].map((b) => b.dataset.joinPick)`);
      return l.length === 1 && l[0] === '#second';
    });
    await click('[data-join] [data-join-pick="#second"]');
    await until('dialog closed', async () => !(await exists('[data-join]')));
    await until('#second shown', () => js(`return ${sidebarItem('irc.net127.#second')}?.classList.contains('active')`));
    await until('list buffer closed', () => js(`return !${sidebarItem('irc.list_net127')}`));
  });

  await step('WeeChat options: search, a switch saved in WeeChat, Reset, and its help', async () => {
    const conf = () => readFileSync(join(P.dir, 'weechat.conf'), 'utf8');
    await section('WeeChat');
    await until('names', async () => (await textOf('[data-options-search] small'))?.includes('options'));
    await setValue('[data-options-filter]', 'look confirm_quit');
    const row = '[data-option="weechat.look.confirm_quit"]';
    await until('the option and its value', () => exists(`${row} input[type=checkbox]`));
    if (await js(`return document.querySelector(arguments[0]).checked`, `${row} input`)) throw new Error('on already');
    await click(`${row} input[type=checkbox]`);
    await until('saved on', () => /confirm_quit = on/.test(conf()), 10000);
    await click(`${row} [data-option-reset]`);
    await until('saved off', () => /confirm_quit = off/.test(conf()), 10000);
    await until('unchecked', () => js(`return !document.querySelector(arguments[0]).checked`, `${row} input`));
    await click(`${row} [data-option-help]`);
    await until('help', async () => (await textOf(`${row} [data-option-helptext]`))?.includes('default off'), 10000);
    // A string with spaces and quotes.
    await setValue('[data-options-filter]', 'weechat.look.prefix_suffix');
    const s = '[data-option="weechat.look.prefix_suffix"]';
    await until('string option', () => exists(`${s} input.text`));
    await setValue(`${s} input.text`, '» "x"', true);
    await until('saved string', () => conf().includes('prefix_suffix = "» \\"x\\""'), 10000);
    await click(`${s} [data-option-reset]`);
    // WeeChat's default is a box-drawing bar.
    await until('string reset', () => conf().includes('prefix_suffix = "│"'), 10000);
    await shot('53-options');
  });

  await step('Scripts: loaded ones listed; downloads allowed; one installed from the repository, unloaded and removed', async () => {
    await P.ctl(`command /set script.scripts.url "${REPO.url}"`);
    await section('Scripts');
    await until('loaded', async () => (await js(`return document.querySelectorAll('[data-script-loaded]').length`)) >= 1);
    await until('downloads off', () => exists('[data-scripts-enable]'));
    await click('[data-scripts-enable]');
    await until('browse', () => exists('[data-scripts-browse]'), 10000);
    await click('[data-scripts-browse]');
    await until('repository listed', () => exists('[data-script-repo="hello.py"]'), 15000);
    await setValue('[data-scripts-filter]', 'greeting');
    await until('found by tag', async () => (await js(`return document.querySelectorAll('[data-script-repo]').length`)) === 1);
    await click('[data-script-repo="hello.py"] [data-script-install]');
    await until('installed and loaded', () => exists('[data-script-loaded="hello.py"]'), 20000);
    await until('marked installed', () => exists('[data-script-repo="hello.py"] [data-script-is-installed]'));
    await shot('54-scripts');
    await click('[data-script-loaded="hello.py"] [data-script-unload]');
    await until('installed, not loaded', () => exists('[data-script-installed="hello.py"]'), 15000);
    await click('[data-script-installed="hello.py"] [data-script-remove]');
    await until('removed', async () => !(await exists('[data-script-installed="hello.py"]')) && !(await exists('[data-script-loaded="hello.py"]')), 15000);
  });

  await step('Remove asks first, then deletes the network and closes its buffers', async () => {
    await section('Networks');
    await until('row', () => exists('[data-network-row="net127"] [data-network-remove]'));
    await click('[data-network-row="net127"] [data-network-remove]');
    await until('asked', () => exists('.dialog.confirm [data-confirm-ok]'));
    await click('.dialog.confirm [data-confirm-ok]');
    await until('gone', () => exists('[data-networks-empty]'), 15000);
    await closeSettings();
    await until('buffers closed', () => js(`return !${sidebarItem('irc.server.net127')} && !${sidebarItem('irc.net127.#first')}`), 10000);
  });

  console.log(`\n${passedCount()} passed`);
} catch (e) {
  reportFailure(e);
  console.log(`\n${passedCount()} passed, 1 failed`);
  process.exitCode = 1;
} finally {
  await stopApp();
  REPO?.close();
  await P?.stop?.();
  await ERGO?.stop();
}
