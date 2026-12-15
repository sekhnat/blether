// Managing the rest of a connected WeeChat from Settings and the buffer menus, against a real
// WeeChat (weechat-testkit `serve`) and a real IRC server (ergo, podman): filters, ignores,
// channel settings, sign-in tools, aliases, triggers, plugins, secured data, the relay, proxies,
// WeeChat's files and logs.
//
//   cargo build -p weechat-testkit --example serve --example ergo && cargo tauri build --no-bundle --features test-hooks
//   node ui/e2e/manage.e2e.mjs [screenshot-dir]
import { existsSync, readFileSync, mkdtempSync } from 'node:fs';
import { createServer } from 'node:net';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import {
  click,
  clickText,
  closeSettings,
  js,
  openSettings,
  passedCount,
  reportFailure,
  serveErgo,
  serveWeechat,
  setShotsDir,
  selectBuffer,
  shot,
  sidebarItem,
  startApp,
  statusText,
  step,
  stopApp,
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
const exists = (css) => js(`return !!document.querySelector(arguments[0])`, css);
const textOf = (css) => js(`return document.querySelector(arguments[0])?.textContent.trim() ?? null`, css);
const count = (css) => js(`return document.querySelectorAll(arguments[0]).length`, css);
const checked = (css) => js(`return !!document.querySelector(arguments[0])?.checked`, css);
/** Click once the control is there and enabled (sections disable theirs while WeeChat answers). */
async function press(css) {
  await until(`${css} enabled`, () => js(`const e = document.querySelector(arguments[0]); return !!e && !e.disabled`, css), 15000);
  await click(css);
}

async function section(name) {
  await openSettings();
  // The list of sections scrolls on its own: the link may be below its fold.
  await js(`document.querySelector(arguments[0]).scrollIntoView({ block: 'nearest' })`, `.dialog.settings nav [data-section-link="${name}"]`);
  await click(`.dialog.settings nav [data-section-link="${name}"]`);
  await until(`section ${name}`, () => js(`return document.querySelector('.dialog.settings .body')?.dataset.section === arguments[0]`, name));
}

/** Confirm the dialog that asks first. */
async function confirm() {
  await until('asked', () => exists('.dialog.confirm [data-confirm-ok]'));
  await click('.dialog.confirm [data-confirm-ok]');
}

let ERGO = null;
let P = null;
try {
  console.log(`Blether WeeChat management e2e (filters, ignores, channels…) — screenshots in ${SHOTS}`);
  ERGO = await serveErgo();
  if (!ERGO) throw new Error('no IRC server (podman and the ergo image are needed)');
  P = await serveWeechat();
  const conf = (file) => readFileSync(join(P.dir, file), 'utf8');
  await startApp({ XDG_CONFIG_HOME: config, BLETHER_SECRETS: 'file' });

  await step('connects to the relay', async () => {
    await until('connect form', () => exists('.kinds'));
    await type('input[placeholder="https://chat.example.org:9001"]', P.url);
    await type('.form input[type="password"]', P.password);
    await click('.form button.primary');
    await until('connected', async () => (await statusText()).startsWith('Connected'), 20000);
  });

  await step('Filters: a preset added, one added by hand, edited, switched off, filtering off, deleted', async () => {
    await section('Filters');
    await until('none', () => exists('[data-filters-none]'), 10000);
    await click('[data-filter-preset="irc_smart"] button');
    await until('preset added', () => exists('[data-filter="irc_smart"]'), 10000);
    await press('[data-filter-add]');
    await setValue('[data-filter-name]', 'bots');
    await setValue('[data-filter-buffers]', 'irc.ergo.#a, irc.ergo.#b');
    await setValue('[data-filter-regex]', '^bot\\t');
    await click('[data-filter-save]');
    await until('added', () => exists('[data-filter="bots"]'), 10000);
    const text = await textOf('[data-filter="bots"] small');
    if (!text.includes('matching ^bot\\t') || !text.includes('irc.ergo.#a, irc.ergo.#b')) throw new Error(text);
    await until('saved', () => conf('weechat.conf').includes('bots = on;irc.ergo.#a,irc.ergo.#b;*;^bot\\t'), 10000);
    await shot('60-filters');

    await press('[data-filter="bots"] [data-filter-edit]');
    await until('form filled in', async () => (await js(`return document.querySelector('[data-filter-name]').value`)) === 'bots');
    await setValue('[data-filter-name]', 'robots');
    await setValue('[data-filter-tags]', 'irc_privmsg');
    await click('[data-filter-save]');
    await until('renamed', async () => (await exists('[data-filter="robots"]')) && !(await exists('[data-filter="bots"]')), 10000);

    await press('[data-filter="robots"] [data-filter-switch]');
    await until('switched off', async () => !(await checked('[data-filter="robots"] [data-filter-switch]')), 10000);
    await until('saved off', () => conf('weechat.conf').includes('robots = off;'), 10000);
    await press('[data-filtering-switch]');
    await until('filtering off', async () => (await textOf('[data-filtering] small')).startsWith('Off'), 10000);
    await press('[data-filtering-switch]');
    await until('filtering on', async () => !(await textOf('[data-filtering] small')).startsWith('Off'), 10000);

    await press('[data-filter="robots"] [data-filter-delete]');
    await confirm();
    await until('deleted', async () => !(await exists('[data-filter="robots"]')), 10000);
    if ((await count('[data-filter]')) !== 1) throw new Error('one filter left');
  });

  await step('an IRC network on ergo, with a channel', async () => {
    await P.ctl(`command /server add ergo 127.0.0.1/${ERGO.port} -notls -nicks=mgr -autojoin=#manage`);
    await P.ctl('command /connect ergo');
    await until('channel joined', () => js(`return !!${sidebarItem('irc.ergo.#manage')}`), 30000);
  });

  await step('Ignores: added everywhere and on a network, listed in words, one deleted', async () => {
    await section('Ignores');
    await until('none', () => exists('[data-ignores-none]'), 10000);
    await setValue('[data-ignore-mask]', 'troll');
    await press('[data-ignore-add]');
    await until('troll', () => exists('[data-ignore="troll"]'), 10000);
    await setValue('[data-ignore-mask]', '*!*@spam.example');
    await setValue('[data-ignore-server]', 'ergo', true);
    await until('channel field', () => exists('[data-ignore-channel]'));
    await setValue('[data-ignore-channel]', '#manage');
    await press('[data-ignore-add]');
    await until('mask', () => exists('[data-ignore="*!*@spam.example"]'), 10000);
    const t = await textOf('[data-ignore="*!*@spam.example"] small');
    if (t !== 'in #manage on ergo') throw new Error(t);
    if ((await textOf('[data-ignore="troll"] small')) !== 'everywhere') throw new Error('troll everywhere');
    await until('saved', () => conf('irc.conf').includes('spam'), 10000);
    await shot('61-ignores');
    await press('[data-ignore="troll"] [data-ignore-delete]');
    await confirm();
    await until('deleted', async () => !(await exists('[data-ignore="troll"]')), 10000);
    if ((await count('[data-ignore]')) !== 1) throw new Error('one ignore left');
  });

  await closeSettings();

  await step('Channel settings from the buffer menu: topic, moderated, key, limit, joining on connect, a ban added and removed', async () => {
    await selectBuffer('irc.ergo.#manage');
    await js(
      `const el = ${sidebarItem('irc.ergo.#manage')}; const r = el.getBoundingClientRect();
       el.dispatchEvent(new MouseEvent('contextmenu', { bubbles: true, cancelable: true, clientX: r.x + 10, clientY: r.y + 5 }))`,
    );
    await click('[data-menu-item="channel-settings"]');
    const d = '[data-channel-settings="#manage"]';
    await until('dialog', () => exists(d));
    // mgr created the channel: an operator.
    await until('operator', async () => !(await exists('[data-channel-not-op]')), 10000);
    await setValue('[data-channel-topic]', 'Managed from Blether');
    await press('[data-channel-topic-save]');
    await until('topic', () => js(`return document.querySelector('.main header .topic')?.textContent.includes('Managed from Blether')`), 15000);
    await press('[data-channel-mode="m"] input');
    await until('moderated', () => js(`return document.querySelector('.main header .modes')?.textContent.includes('m')`), 15000);
    await setValue('[data-channel-key]', 's3cret');
    await press('[data-channel-key-set]');
    await until('key', () => exists('[data-channel-key-remove]'), 15000);
    await setValue('[data-channel-limit]', '25');
    await press('[data-channel-limit-set]');
    await until('limit', async () => (await textOf('[data-channel-limit-row] small')) === 'At most 25 people.', 15000);
    // The network was added with #manage to join: off, then on again.
    const autojoined = () => conf('irc.conf').split('\n').some((l) => l.startsWith('ergo.autojoin =') && l.includes('#manage'));
    if (!(await checked('[data-channel-autojoin] input'))) throw new Error('joined on connect at first');
    await press('[data-channel-autojoin] input');
    await until('not joined on connect', async () => !autojoined(), 15000);
    await press('[data-channel-autojoin] input');
    await until('joined on connect', autojoined, 15000);
    await setValue('[data-channel-list-mask]', 'bad!*@*');
    await press('[data-channel-list-add]');
    await until('ban listed', () => exists('[data-channel-list-entry="bad!*@*"]'), 30000);
    await shot('62-channel-settings');
    await press('[data-channel-list-entry="bad!*@*"] [data-channel-list-remove]');
    await until('ban removed', () => exists('[data-channel-list-empty]'), 30000);
    await press('[data-channel-key-remove]');
    await until('no key', async () => !(await exists('[data-channel-key-remove]')), 15000);
    await click('[data-channel-close]');
    await until('closed', async () => !(await exists(d)));
    // The header's gear opens it too.
    await click('[data-channel-settings-open]');
    await until('dialog again', () => exists(d));
    await click('[data-channel-close]');
  });

  await step('Networks → Account: register the nick with NickServ, sign in, check the sign-in; Reconnect all', async () => {
    await section('Networks');
    await press('[data-network-row="ergo"] [data-network-account]');
    const panel = '[data-network-account-panel="ergo"]';
    await until('panel', () => exists(panel));
    await setValue(`${panel} [data-account-new-password]`, 'hunter22');
    await press(`${panel} [data-account-register]`);
    await until('NickServ answered', async () => (await textOf(`${panel} [data-account-answer]`))?.includes('Account created'), 15000);
    await setValue(`${panel} [data-account-password]`, 'hunter22');
    await press(`${panel} [data-account-identify]`);
    await until('NickServ answered again', async () => !(await textOf(`${panel} [data-account-answer]`))?.includes('Account created'), 15000);
    await shot('63-network-account');
    await press(`${panel} [data-account-check]`);
    // No SASL set up: reconnected, nothing to tell of SASL.
    await until('checked', () => exists(`${panel} [data-account-check-result="null"]`), 40000);
    await until('connected again', async () => (await textOf('[data-network-row="ergo"] [data-network-state]')) === 'Connected', 20000);
    await press('[data-networks-reconnect-all]');
    await until('connected after all', async () => (await textOf('[data-network-row="ergo"] [data-network-state]')) === 'Connected', 30000);
    await closeSettings();
  });

  await step('Aliases: searched, one added with its command\'s help, renamed, deleted; the defaults restored', async () => {
    await section('Aliases');
    await until('defaults', () => exists('[data-alias="j"]'), 10000);
    await setValue('[data-aliases-search]', 'join');
    await until('searched', async () => (await count('[data-alias]')) >= 1 && !(await exists('[data-alias="q"]')));
    await press('[data-alias-add]');
    await setValue('[data-alias-name]', 'hi');
    await setValue('[data-alias-command]', '/msg * hello $1');
    await until("the command's help", async () => (await textOf('[data-alias-help]'))?.includes('/msg'));
    await press('[data-alias-save]');
    await setValue('[data-aliases-search]', '');
    await until('added', () => exists('[data-alias="hi"]'), 10000);
    await until('saved', () => conf('alias.conf').includes('hi = "/msg * hello $1"'), 10000);
    await shot('64-aliases');
    await press('[data-alias="hi"] [data-alias-edit]');
    await setValue('[data-alias-name]', 'hey');
    await press('[data-alias-save]');
    await until('renamed', async () => (await exists('[data-alias="hey"]')) && !(await exists('[data-alias="hi"]')), 10000);
    await press('[data-alias="hey"] [data-alias-delete]');
    await confirm();
    await until('deleted', async () => !(await exists('[data-alias="hey"]')), 10000);
    await press('[data-alias="j"] [data-alias-delete]');
    await confirm();
    await until('j deleted', async () => !(await exists('[data-alias="j"]')), 10000);
    await press('[data-aliases-restore]');
    await until('j restored', () => exists('[data-alias="j"]'), 10000);
    await closeSettings();
  });

  await step('Triggers: one added that runs on a command, edited off, deleted; a default deleted and restored; the monitor opened', async () => {
    await section('Triggers');
    await until('defaults', () => exists('[data-trigger="beep"]'), 10000);
    await press('[data-trigger-add]');
    await setValue('[data-trigger-name]', 'hello');
    await setValue('[data-trigger-hook]', 'command_run', true);
    await setValue('[data-trigger-arguments]', '/hello');
    await setValue('[data-trigger-command]', '/print -core said "hi"');
    await setValue('[data-trigger-return]', 'ok_eat', true);
    await press('[data-trigger-save]');
    await until('added', () => exists('[data-trigger="hello"]'), 10000);
    await until('saved', () => conf('trigger.conf').includes('hello.command = "/print -core said \\"hi\\""'), 10000);
    await shot('65-triggers');
    await press('[data-trigger="hello"] [data-trigger-edit]');
    await press('[data-trigger-enabled]');
    await press('[data-trigger-save]');
    await until('off', async () => (await exists('[data-trigger="hello"]')) && !(await checked('[data-trigger="hello"] [data-trigger-switch]')), 10000);
    await press('[data-trigger="hello"] [data-trigger-delete]');
    await confirm();
    await until('deleted', async () => !(await exists('[data-trigger="hello"]')), 10000);
    await press('[data-trigger="beep"] [data-trigger-delete]');
    await confirm();
    await until('restorable', () => exists('[data-trigger-default="beep"]'), 10000);
    await press('[data-trigger-default="beep"] [data-trigger-restore]');
    await until('restored', () => exists('[data-trigger="beep"]'), 10000);
    await press('[data-triggers-monitor]');
    await until('monitor shown', async () => (await js(`return document.querySelector('.main header h1')?.textContent`))?.includes('monitor'), 10000);
  });

  await step('Plugins: listed; one unloaded and loaded again; kept from loading at start; the relay cannot be unloaded', async () => {
    await section('Plugins');
    await until('listed', () => exists('[data-plugin="typing"]'), 10000);
    if (!(await js(`return document.querySelector('[data-plugin="relay"] [data-plugin-unload]').disabled`))) throw new Error('relay unloadable');
    await press('[data-plugin="typing"] [data-plugin-unload]');
    await until('unloaded', async () => (await textOf('[data-plugin="typing"] [data-plugin-state]')) === 'Not loaded', 10000);
    await press('[data-plugin="typing"] [data-plugin-load]');
    await until('loaded', async () => (await textOf('[data-plugin="typing"] [data-plugin-state]')) === 'Loaded', 10000);
    await press('[data-plugin="tcl"] [data-plugin-autoload]');
    await until('not at start', () => /autoload = "[^"]*!tcl/.test(conf('weechat.conf')), 10000);
    await shot('66-plugins');
    await press('[data-plugin="tcl"] [data-plugin-autoload]');
    await until('at start again', () => conf('weechat.conf').includes('autoload = "*"'), 10000);
    await closeSettings();
  });

  await step('Secured data: added, where it is used, replaced, deleted; a passphrase set and removed', async () => {
    await section('Secured');
    await until('read', () => exists('[data-secured-passphrase="false"]'), 10000);
    await setValue('[data-secured-name]', 'e2e_secret');
    await setValue('[data-secured-value]', 'hunter2 with spaces');
    await press('[data-secured-add]');
    await until('added', () => exists('[data-secured="e2e_secret"]'), 10000);
    await P.ctl('command /set weechat.look.prefix_join "${sec.data.e2e_secret}"');
    await press('[data-secured="e2e_secret"] [data-secured-usage]');
    await until('used', async () => (await textOf('[data-secured="e2e_secret"] small'))?.includes('weechat.look.prefix_join'), 10000);
    await press('[data-secured="e2e_secret"] [data-secured-replace]');
    await setValue('[data-secured-new-value]', 'other');
    await press('[data-secured-replace-save]');
    await until('replaced', async () => !(await exists('[data-secured-new-value]')), 10000);
    // No passphrase: WeeChat keeps the value as it is.
    await until('the new value saved', () => conf('sec.conf').includes('e2e_secret = "other"'), 10000);
    await press('[data-secured-passphrase-set]');
    await setValue('[data-passphrase]', 'a long passphrase');
    await setValue('[data-passphrase-again]', 'a long passphrase');
    await press('[data-passphrase-save]');
    await until('encrypted', () => exists('[data-secured-passphrase="true"]'), 10000);
    await until('sec.conf encrypted', () => conf('sec.conf').includes('__passphrase__ = on'), 10000);
    await shot('67-secured-data');
    await press('[data-secured-passphrase-remove]');
    await confirm();
    await until('not encrypted', () => exists('[data-secured-passphrase="false"]'), 10000);
    await press('[data-secured="e2e_secret"] [data-secured-delete]');
    await until('asked, naming the option', async () => (await textOf('.dialog.confirm'))?.includes('weechat.look.prefix_join'), 10000);
    await confirm();
    await until('deleted', () => exists('[data-secured-none]'), 10000);
    await closeSettings();
  });

  await step('Proxies: one added with a password, chosen for the network, edited (its password kept), deleted after asking', async () => {
    await section('Proxies');
    await until('none', () => exists('[data-proxies-none]'), 10000);
    await press('[data-proxy-add]');
    await setValue('[data-proxy-name]', 'tor');
    await setValue('[data-proxy-password]', 's3cret');
    await press('[data-proxy-save]');
    await until('added', () => exists('[data-proxy="tor"]'), 10000);
    await until('saved', () => conf('weechat.conf').includes('tor.password = "${sec.data.blether_proxy_tor}"'), 10000);
    await setValue('[data-network-proxy="ergo"] select', 'tor', true);
    await until('used', async () => (await textOf('[data-proxy="tor"] small'))?.includes('used by ergo'), 10000);
    await shot('69-proxies');
    await press('[data-proxy="tor"] [data-proxy-edit]');
    await setValue('[data-proxy-kind]', 'http', true);
    await setValue('[data-proxy-port]', '3128');
    await press('[data-proxy-save]');
    await until('edited', async () => (await textOf('[data-proxy="tor"] small'))?.startsWith('http · 127.0.0.1:3128'), 10000);
    if (!(await textOf('[data-proxy="tor"] small')).includes('with a password')) throw new Error('password lost');
    await press('[data-proxy="tor"] [data-proxy-delete]');
    await until('asked, naming ergo', async () => (await textOf('.dialog.confirm'))?.includes('ergo'), 10000);
    await confirm();
    await until('deleted', () => exists('[data-proxies-none]'), 10000);
    await setValue('[data-network-proxy="ergo"] select', '\u0000default', true);
    await until('back to the default', () => !/ergo\.proxy = "tor"/.test(conf('irc.conf')), 10000);
    await closeSettings();
  });

  await step("WeeChat options: WeeChat's files saved now and read again (asked first); saving on quit switched", async () => {
    await P.ctl('command /set weechat.look.prefix_suffix "x"');
    await section('WeeChat');
    await until('files', () => exists('[data-weechat-save-on-exit] input'), 10000);
    await press('[data-weechat-save]');
    await until('saved', () => conf('weechat.conf').includes('prefix_suffix = "x"'), 10000);
    await P.ctl('command /set weechat.look.prefix_suffix "y"');
    await press('[data-weechat-reload]');
    await confirm();
    await until('read again', async () => (await textOf('[data-weechat-files] small')) === 'Read again from the files.', 10000);
    await press('[data-weechat-save-on-exit] input');
    await until('not on quit', () => conf('weechat.conf').includes('save_config_on_exit = off'), 10000);
    await press('[data-weechat-save-on-exit] input');
    await until('on quit', () => conf('weechat.conf').includes('save_config_on_exit = on'), 10000);
    await press('[data-weechat-save]');
    await until('the value read again kept', () => conf('weechat.conf').includes('prefix_suffix = "x"'), 10000);
    await closeSettings();
  });

  await step('Logs: from a buffer\'s Logging…, a level set for it and changed; rotation set; logs turned off and on', async () => {
    await js(
      `const el = ${sidebarItem('irc.ergo.#manage')}; const r = el.getBoundingClientRect();
       el.dispatchEvent(new MouseEvent('contextmenu', { bubbles: true, cancelable: true, clientX: r.x + 10, clientY: r.y + 5 }))`,
    );
    await click('[data-menu-item="logging"]');
    await until('Logs, the buffer filled in', async () => (await js(`return document.querySelector('[data-log-buffer]')?.value`)) === 'irc.ergo.#manage', 10000);
    await setValue('[data-log-level-new]', '4', true);
    await press('[data-log-level-add]');
    await until('set', () => exists('[data-log-level="irc.ergo.#manage"]'), 10000);
    await until('saved', () => conf('logger.conf').includes('irc.ergo.#manage = 4'), 10000);
    await setValue('[data-log-level="irc.ergo.#manage"] select', '9', true);
    await until('changed', () => conf('logger.conf').includes('irc.ergo.#manage = 9'), 10000);
    await setValue('[data-log-file="logger.file.rotation_size_max"] input', '50m');
    await press('[data-log-file="logger.file.rotation_size_max"] [data-log-file-save]');
    await until('rotation', () => conf('logger.conf').includes('rotation_size_max = "50m"'), 10000);
    await shot('70-logs');
    await press('[data-logs-auto] input');
    await until('off', () => conf('logger.conf').includes('auto_log = off'), 10000);
    await press('[data-logs-auto] input');
    await until('on', () => conf('logger.conf').includes('auto_log = on'), 10000);
    await press('[data-log-level="irc.ergo.#manage"] [data-log-level-remove]');
    await until('removed', async () => !(await exists('[data-log-level="irc.ergo.#manage"]')), 10000);
    await closeSettings();
  });

  await step('Relay: Blether\'s own port kept; a port added and removed; the password changed (Blether gets in again with it); TOTP on and off; addresses that shut Blether out asked first', async () => {
    const relayPort = new URL(P.url).port;
    await section('Relay');
    await until('ports', () => exists('[data-relay-port="ipv4.api"] [data-relay-ours]'), 10000);
    if (!(await js(`return document.querySelector('[data-relay-port="ipv4.api"] [data-relay-port-remove]').disabled`))) throw new Error('own port removable');
    await press('[data-relay-add]');
    await setValue('[data-relay-protocol]', 'weechat', true);
    const free = await new Promise((r) => {
      const srv = createServer().listen(0, '127.0.0.1', () => {
        const port = srv.address().port;
        srv.close(() => r(port));
      });
    });
    await setValue('[data-relay-port-number]', String(free));
    await press('[data-relay-add-save]');
    await until('added', () => exists('[data-relay-port="weechat"]'), 10000);
    await press('[data-relay-port="weechat"] [data-relay-port-remove]');
    await confirm();
    await until('removed', async () => !(await exists('[data-relay-port="weechat"]')), 10000);

    await press('[data-relay-password-change]');
    await setValue('[data-relay-new-password]', 'n3w relay pass');
    await setValue('[data-relay-new-password-again]', 'n3w relay pass');
    await press('[data-relay-password-save]');
    await confirm();
    await until('saved', () => conf('relay.conf').includes('password = "n3w relay pass"'), 10000);
    // Blether's own copy changed first; it connects again with it.
    const stored = () => {
      const f = join(config, 'blether/secrets.json');
      return existsSync(f) ? Object.entries(JSON.parse(readFileSync(f, 'utf8'))).find(([k]) => k.endsWith(':password'))?.[1] : undefined;
    };
    if (stored() !== 'n3w relay pass') throw new Error(`stored: ${stored()}`);
    await closeSettings();
    await click('.sidebar .profile');
    await until('connections', () => exists('.profiles'));
    await clickText('.profiles li .btn', 'Disconnect');
    await until('disconnected', async () => !(await statusText()).startsWith('Connected'), 15000);
    const connectButton = `[...document.querySelectorAll('button')].find((b) => b.textContent.trim() === 'Connect')`;
    await until('Connect', () => js(`return !!${connectButton}`), 10000);
    await js(`${connectButton}.click()`);
    await until('connected again with the new password', async () => (await statusText()).startsWith('Connected'), 30000);

    await section('Relay');
    await until('read again', () => exists('[data-relay-totp="false"]'), 10000);
    await press('[data-relay-totp-switch]');
    await confirm();
    await until('secret shown', () => exists('[data-relay-totp-secret] code'), 10000);
    await until('totp saved', () => /totp_secret = "[A-Z2-7]{32}"/.test(conf('relay.conf')), 10000);
    await until('shown on', () => exists('[data-relay-totp="true"]'), 10000);
    await shot('68-relay');
    await press('[data-relay-totp-switch]');
    await confirm();
    await until('totp off', () => exists('[data-relay-totp="false"]'), 10000);

    await setValue('[data-relay-allowed]', '^10\\.');
    await press('[data-relay-allowed-save]');
    await until('asked', async () => (await textOf('.dialog.confirm'))?.includes('127.0.0.1'), 10000);
    await click('.dialog.confirm .btn:not([data-confirm-ok])');
    await until('not saved', () => !conf('relay.conf').includes('allowed_ips = "^10'), 5000);
    // The test server's password back, for what follows.
    await press('[data-relay-password-change]');
    await setValue('[data-relay-new-password]', P.password);
    await setValue('[data-relay-new-password-again]', P.password);
    await press('[data-relay-password-save]');
    await confirm();
    await until('the first password back', () => conf('relay.conf').includes(`password = "${P.password}"`), 10000);
    await closeSettings();
  });

  console.log(`\n${passedCount()} passed`);
} catch (e) {
  reportFailure(e);
  console.log(`\n${passedCount()} passed, 1 failed`);
  process.exitCode = 1;
} finally {
  await stopApp();
  await P?.stop?.();
  await ERGO?.stop();
}
