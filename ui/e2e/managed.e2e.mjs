// The built-in WeeChat: the app provisions its own weechat-headless as a systemd user service,
// connects over its private UNIX socket, and WeeChat keeps running while the app is closed;
// Settings → Connection runs the service (restart, stop, start, start at login, its log).
// Uses the real systemd user session, beside a Blether already running: the app gets its own
// config and data directories (the WeeChat directory under $XDG_RUNTIME_DIR, which the
// service's sandbox can write to), its own unit name (blether-weechat-e2e) and its unit file in
// $XDG_RUNTIME_DIR/systemd/user, all removed afterwards.
//
//   cargo build -p weechat-testkit --example ergo
//   cargo tauri build --no-bundle --features test-hooks && node ui/e2e/managed.e2e.mjs [screenshot-dir]
import { mkdtempSync, existsSync, readFileSync, rmSync, statSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import {
  bufferTitle,
  click,
  clickText,
  js,
  passedCount,
  reportFailure,
  selectBuffer,
  send,
  serveErgo,
  setShotsDir,
  sh,
  shot,
  sidebarItem,
  startApp,
  statusText,
  step,
  stopApp,
  text,
  until,
} from './lib.mjs';

const SHOTS = resolve(process.argv[2] ?? join(tmpdir(), 'blether-e2e'));
setShotsDir(SHOTS);
const UNIT = 'blether-weechat-e2e';
const RUNTIME = process.env.XDG_RUNTIME_DIR;
if (!RUNTIME) {
  console.log('refusing to run: no XDG_RUNTIME_DIR (a systemd user session is needed)');
  process.exit(2);
}
const CONFIG_HOME = mkdtempSync(join(tmpdir(), 'blether-e2e-managed-config-'));
const DATA_HOME = mkdtempSync(join(RUNTIME, 'blether-e2e-managed-data-'));
const CONFIG = join(CONFIG_HOME, 'blether');
const DATA = join(DATA_HOME, 'blether');
const UNIT_DIR = join(RUNTIME, 'systemd/user');
const UNIT_FILE = join(UNIT_DIR, `${UNIT}.service`);
const ENV = {
  XDG_CONFIG_HOME: CONFIG_HOME,
  XDG_DATA_HOME: DATA_HOME,
  BLETHER_SECRETS: 'file',
  BLETHER_MANAGED_UNIT: UNIT,
  BLETHER_SYSTEMD_UNIT_DIR: UNIT_DIR,
};
const systemctl = (...a) => {
  try {
    return sh('systemctl', ['--user', ...a]).trim();
  } catch (e) {
    return (e.stdout?.toString() ?? '').trim() || 'error';
  }
};
if (systemctl('cat', `${UNIT}.service`) !== 'error') {
  console.log(`refusing to run: a ${UNIT} unit is already known to systemd (left by an earlier run? systemctl --user disable --now ${UNIT}; rm ${UNIT_FILE}; systemctl --user daemon-reload)`);
  process.exit(2);
}

async function connectedLocal() {
  await until('connected to Built-in WeeChat', async () =>
    (await statusText()).startsWith('Connected') && (await text('.sidebar .meta strong'))[0] === 'Built-in WeeChat', 30000);
}
const openSettingsAt = async (name) => {
  if (!(await js(`return !!document.querySelector('.dialog.settings')`))) await click('.sidebar header [title^="Settings"]');
  await until('settings', () => js(`return !!document.querySelector('.dialog.settings')`));
  await click(`.dialog.settings nav [data-section-link="${name}"]`);
  await until(name, () => js(`return document.querySelector('.dialog.settings .body')?.dataset.section === arguments[0]`, name));
};
const closeSettings = async () => {
  await js(`document.querySelector('.dialog.settings header .icon-btn')?.click()`);
  await until('settings closed', () => js(`return !document.querySelector('.dialog.settings')`));
};
const serviceState = () => js(`return document.querySelector('[data-service-state]')?.textContent.trim() ?? ''`);

let ERGO = null;
try {
  console.log(`Blether managed e2e — screenshots in ${SHOTS}`);
  ERGO = await serveErgo();
  await startApp(ENV);

  await step('"Built-in WeeChat" shows the installed WeeChat and sets it up', async () => {
    await until('connect form', () => js(`return !!document.querySelector('.kinds')`));
    await clickText('.kinds .kind strong', 'Built-in WeeChat');
    await until('facts', async () => (await text('.facts li')).some((t) => t.includes('WeeChat: 4.')));
    const facts = await text('.facts li');
    if (!facts.some((t) => t.includes('will be created'))) throw new Error(`facts: ${facts}`);
    await shot('20-managed-setup');
    await click('.form button.primary');
    await connectedLocal();
  });

  await step('a WeeChat with no IRC network offers "Set up your IRC": the network is added, connected and its channel joined (G18)', async () => {
    if (!ERGO) throw new Error('no IRC server (podman)');
    await until('the setup offered', () => js(`return !!document.querySelector('[data-irc-setup]')`), 15000);
    await click('[data-irc-setup] [data-network="other"]');
    const set = (css, value) =>
      js(`const i = document.querySelector(arguments[0]); i.value = arguments[1]; i.dispatchEvent(new Event('input', { bubbles: true }));`, css, value);
    await set('[data-irc-setup] [data-irc-host]', '127.0.0.1');
    await set('[data-irc-setup] [data-irc-port]', String(ERGO.port));
    await set('[data-irc-setup] [data-irc-nick]', 'managede2e');
    await set('[data-irc-setup] [data-irc-channels]', 'setup, #second');
    await click('[data-irc-setup] [data-irc-tls]');
    await shot('20b-irc-setup');
    await click('[data-irc-setup] [data-irc-setup-connect]');
    await until('the server buffer shown', async () => (await bufferTitle())?.includes('net127'), 30000);
    if (await js(`return !!document.querySelector('[data-irc-setup]')`)) throw new Error('dialog still open');
    await until('channels joined', () => js(`return !!${sidebarItem('irc.net127.#setup')} && !!${sidebarItem('irc.net127.#second')}`), 20000);
    const profile = JSON.parse(readFileSync(join(CONFIG, 'settings.json'), 'utf8')).profiles[0];
    if (profile.name !== 'Built-in WeeChat') throw new Error(`profile named ${profile.name}`);
    if (!profile.onboarded) throw new Error('profile not marked as set up');
    const irc = readFileSync(join(DATA, 'weechat/irc.conf'), 'utf8');
    if (!irc.includes('net127.nicks = "managede2e"') || !irc.includes('net127.autojoin = "#setup,#second"')) throw new Error('irc.conf not saved as set up');
  });

  await step('the network is in Settings → Networks, where Add a network opens the form; Cancel closes it', async () => {
    await openSettingsAt('Networks');
    await until('the network', () => js(`return !!document.querySelector('[data-network-row="net127"]')`));
    await click('[data-network-add]');
    await until('dialog', () => js(`return !!document.querySelector('[data-irc-setup]')`));
    await click('[data-irc-setup] [data-irc-setup-skip]');
    await until('closed', () => js(`return !document.querySelector('[data-irc-setup]')`));
    await closeSettings();
  });

  await step('runs as an enabled systemd user service; socket, secrets and profile are private to the user', async () => {
    if (systemctl('is-active', `${UNIT}.service`) !== 'active') throw new Error('unit not active');
    if (systemctl('is-enabled', `${UNIT}.service`) !== 'enabled') throw new Error('unit not enabled');
    const unit = readFileSync(UNIT_FILE, 'utf8');
    if (!unit.includes('weechat-headless') || !unit.includes(join(DATA, 'weechat'))) throw new Error(unit);
    // Sandboxed: WeeChat may write in its own directory only, where a user service may use
    // mount namespaces (not with Ubuntu's restriction of user namespaces: then the rest only).
    let namespaces = true;
    try {
      sh('systemd-run', ['--user', '--wait', '--collect', '--quiet', ...['ProtectSystem=strict', 'ProtectHome=read-only', 'PrivateTmp=true', 'PrivateDevices=true', 'ProtectKernelTunables=true', 'ProtectControlGroups=true'].flatMap((d) => ['-p', d]), 'true']);
    } catch {
      namespaces = false;
    }
    const shown = Object.fromEntries(
      systemctl('show', `${UNIT}.service`, '-p', 'NoNewPrivileges,ProtectSystem,ProtectHome,ReadWritePaths,PrivateTmp,PrivateDevices,ProtectKernelTunables,ProtectControlGroups,RestrictAddressFamilies,SystemCallFilter,UMask')
        .split('\n')
        .map((l) => [l.slice(0, l.indexOf('=')), l.slice(l.indexOf('=') + 1)]),
    );
    const want = {
      NoNewPrivileges: 'yes',
      ...(namespaces
        ? {
            ProtectSystem: 'strict',
            ProtectHome: 'read-only',
            ReadWritePaths: join(DATA, 'weechat'),
            PrivateTmp: 'yes',
            PrivateDevices: 'yes',
            ProtectKernelTunables: 'yes',
            ProtectControlGroups: 'yes',
          }
        : { ProtectSystem: 'no', PrivateTmp: 'no' }),
      RestrictAddressFamilies: 'AF_INET AF_INET6 AF_UNIX',
      UMask: '0077',
    };
    for (const [k, v] of Object.entries(want)) if (shown[k] !== v) throw new Error(`${k}=${shown[k]}, expected ${v}`);
    if (!shown.SystemCallFilter) throw new Error('no SystemCallFilter');
    const password = JSON.parse(readFileSync(join(CONFIG, 'secrets.json'), 'utf8'));
    const pw = Object.entries(password).find(([k]) => k.endsWith(':password'))?.[1];
    if (!pw || pw.length < 20) throw new Error('no generated password stored');
    for (const f of [UNIT_FILE, join(DATA, 'weechat/relay.conf')])
      if (readFileSync(f, 'utf8').includes(pw)) throw new Error(`password in clear in ${f}`);
    // WeeChat keeps /secure data unencrypted unless a passphrase is set: it must be user-only.
    if (!readFileSync(join(DATA, 'weechat/sec.conf'), 'utf8').includes(pw)) throw new Error('password not in sec.conf');
    for (const [f, want] of [[join(DATA, 'weechat/sec.conf'), 0o600], [join(DATA, 'weechat'), 0o700]])
      if ((statSync(f).mode & 0o777) !== want) throw new Error(`${f} mode ${(statSync(f).mode & 0o777).toString(8)}`);
    const sock = join(DATA, 'weechat/relay-api.sock');
    if ((statSync(sock).mode & 0o077) !== 0) throw new Error(`socket mode ${(statSync(sock).mode & 0o777).toString(8)}`);
  });

  await step('commands work against the managed WeeChat', async () => {
    await selectBuffer('core.weechat');
    await until('core buffer', async () => (await bufferTitle()) === 'weechat');
    await send('/buffer add managed_e2e');
    await until('new buffer', () => js(`return !!${sidebarItem('core.managed_e2e')}`));
  });

  await step('WeeChat keeps running while the app is closed; the app reconnects on start', async () => {
    const pid = systemctl('show', '-p', 'MainPID', '--value', `${UNIT}.service`);
    await stopApp();
    if (systemctl('is-active', `${UNIT}.service`) !== 'active') throw new Error('WeeChat stopped with the app');
    await startApp(ENV);
    await connectedLocal();
    await until('buffer survived', () => js(`return !!${sidebarItem('core.managed_e2e')}`));
    // Set up already: not offered again.
    await new Promise((r) => setTimeout(r, 1500));
    if (await js(`return !!document.querySelector('[data-irc-setup]')`)) throw new Error('setup offered again');
    if (systemctl('show', '-p', 'MainPID', '--value', `${UNIT}.service`) !== pid) throw new Error('WeeChat was restarted');
    await shot('21-managed-connected');
  });

  await step('Settings → Connection shows the service: running since, the version installed, start at login, its log', async () => {
    await openSettingsAt('Connection');
    await until('service', async () => (await serviceState()).startsWith('Running since'), 10000);
    const version = await js(`return document.querySelector('[data-service-version]').textContent.trim()`);
    if (!/^4\./.test(version)) throw new Error(`version ${version}`);
    if (!(await js(`return document.querySelector('[data-service-enabled] input').checked`))) throw new Error('not shown as started at login');
    await click('[data-service-log-toggle]');
    await until('log', async () => ((await js(`return document.querySelector('[data-service-log]')?.textContent ?? ''`)) || '').length > 0, 10000);
    await shot('22-managed-service');
    // Hidden again: refreshed after each action, it would move the buttons under the next clicks.
    await click('[data-service-log-toggle]');
    await until('log hidden', () => js(`return !document.querySelector('[data-service-log]')`));
  });

  await step('start at login can be turned off and on', async () => {
    await click('[data-service-enabled] input');
    await until('disabled', () => systemctl('is-enabled', `${UNIT}.service`) !== 'enabled', 10000);
    const ready = (on) => js(`const i = document.querySelector('[data-service-enabled] input'); return !i.disabled && i.checked === arguments[0]`, on);
    await until('shown off', () => ready(false));
    await click('[data-service-enabled] input');
    await until('enabled', () => systemctl('is-enabled', `${UNIT}.service`) === 'enabled', 10000);
    await until('shown on', () => ready(true));
  });

  await step('Restart is WeeChat\'s /upgrade: the same process, buffers and IRC connection kept, Blether connected again', async () => {
    const pid = systemctl('show', '-p', 'MainPID', '--value', `${UNIT}.service`);
    await js(`document.querySelector('[data-service-restart]').scrollIntoView({ block: 'center' })`);
    await click('[data-service-restart]');
    await until('reconnected', async () => (await statusText()).startsWith('Connected'), 30000);
    await new Promise((r) => setTimeout(r, 1500));
    await until('connected after the upgrade', async () => (await statusText()).startsWith('Connected'), 30000);
    if (systemctl('show', '-p', 'MainPID', '--value', `${UNIT}.service`) !== pid) throw new Error('a new process: not /upgrade');
    await until('buffers kept', () => js(`return !!${sidebarItem('core.managed_e2e')} && !!${sidebarItem('irc.net127.#setup')}`), 15000);
    // WeeChat says so in its core buffer, shown for it (behind Settings): the buffer reopened at
    // the last start is the one last saved, which a quick close may have left behind.
    await js(`${sidebarItem('core.weechat')}.click()`);
    await until('upgrade done', () => js(`return [...document.querySelectorAll('.timeline .message')].some((m) => /Upgrade done/.test(m.textContent))`), 15000);
  });

  await step('Stop disconnects and stops it; Start runs it and connects again', async () => {
    await until('stop button', () => js(`const b = document.querySelector('[data-service-stop]'); return !!b && !b.disabled`), 10000);
    // Near the bottom of the scrolled Settings body a WebDriver click can miss it: centred first.
    await js(`document.querySelector('[data-service-stop]').scrollIntoView({ block: 'center' })`);
    await click('[data-service-stop]');
    await until('stopped', () => systemctl('is-active', `${UNIT}.service`) !== 'active', 15000).catch(async (e) => {
      throw new Error(`${e.message}; stop disabled: ${await js(`return document.querySelector('[data-service-stop]')?.disabled`)}; state: ${await js(`return document.querySelector('[data-service-state]')?.textContent`)}; status: ${await statusText()}; open: ${JSON.stringify(JSON.parse(readFileSync(join(CONFIG, 'settings.json'), 'utf8')).open_profiles)}`);
    });
    await until('shown stopped', async () => (await serviceState()) === 'Stopped', 10000);
    // Not started again by a reconnection.
    await new Promise((r) => setTimeout(r, 3000));
    if (systemctl('is-active', `${UNIT}.service`) === 'active') throw new Error('started again');
    await closeSettings();
    await until('connection screen', () => js(`return !!document.querySelector('[data-connect]')`), 10000);
    // Settings with nothing connected: Ctrl+, (the service's Start is there).
    await js(`window.dispatchEvent(new KeyboardEvent('keydown', { key: ',', ctrlKey: true, bubbles: true }))`);
    await until('settings', () => js(`return !!document.querySelector('.dialog.settings')`));
    await click('.dialog.settings nav [data-section-link="Connection"]');
    await until('start button', () => js(`return !!document.querySelector('[data-service-start]')`), 10000);
    await click('[data-service-start]');
    await until('active', () => systemctl('is-active', `${UNIT}.service`) === 'active', 15000);
    await closeSettings();
    await connectedLocal();
    await until('IRC back', () => js(`return !!${sidebarItem('irc.net127.#setup')}`), 30000);
  });

  console.log(`\n${passedCount()} passed`);
} catch (e) {
  reportFailure(e);
  console.log(`\n${passedCount()} passed, 1 failed`);
  process.exitCode = 1;
} finally {
  await stopApp();
  systemctl('disable', '--now', `${UNIT}.service`);
  rmSync(UNIT_FILE, { force: true });
  systemctl('daemon-reload');
  rmSync(DATA_HOME, { recursive: true, force: true });
  rmSync(CONFIG_HOME, { recursive: true, force: true });
  const left = [CONFIG_HOME, DATA_HOME, UNIT_FILE].filter(existsSync);
  console.log(left.length ? `cleanup incomplete: ${left}` : 'cleaned up (unit disabled and removed, data and config deleted)');
  await ERGO?.stop();
}
