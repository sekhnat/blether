// "This computer": the app provisions its own weechat-headless as a systemd user service,
// connects over its private UNIX socket, and WeeChat keeps running while the app is closed.
// Uses the real systemd user session and default XDG paths, so it refuses to run if any of
// them already exist, and removes everything it created afterwards. With
// BLETHER_E2E_MOVE_CONFIG=1, an existing ~/.config/blether is moved aside for the run (to
// blether.e2e-backup) and put back afterwards, also when a step fails; Blether must not be
// running then.
//
//   cargo build -p weechat-testkit --example ergo
//   cargo tauri build --no-bundle && node ui/e2e/managed.e2e.mjs [screenshot-dir]
import { execFileSync } from 'node:child_process';
import { existsSync, readFileSync, renameSync, rmSync, statSync } from 'node:fs';
import { homedir, tmpdir } from 'node:os';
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
const UNIT = 'blether-weechat';
const CONFIG = join(process.env.XDG_CONFIG_HOME ?? join(homedir(), '.config'), 'blether');
const DATA = join(process.env.XDG_DATA_HOME ?? join(homedir(), '.local/share'), 'blether');
const UNIT_FILE = join(process.env.XDG_CONFIG_HOME ?? join(homedir(), '.config'), 'systemd/user', `${UNIT}.service`);
const systemctl = (...a) => {
  try {
    return sh('systemctl', ['--user', ...a]).trim();
  } catch (e) {
    return (e.stdout?.toString() ?? '').trim() || 'error';
  }
};

// The user's own settings, moved aside for the run when asked to (and put back on exit).
const BACKUP = `${CONFIG}.e2e-backup`;
let moved = false;
function restoreConfig() {
  if (!moved) return;
  rmSync(CONFIG, { recursive: true, force: true });
  renameSync(BACKUP, CONFIG);
  moved = false;
  console.log(`restored ${CONFIG}`);
}
if (existsSync(CONFIG) && process.env.BLETHER_E2E_MOVE_CONFIG === '1') {
  let running = false;
  try {
    running = !!execFileSync('pgrep', ['-x', 'blether']).toString().trim();
  } catch {
    // pgrep exits 1 when nothing matches.
  }
  if (running) {
    console.log('refusing to run: Blether is running (quit it first: its settings are moved aside for the test)');
    process.exit(2);
  }
  if (existsSync(BACKUP)) {
    console.log(`refusing to run: ${BACKUP} exists (left by an earlier run? put it back as ${CONFIG} first)`);
    process.exit(2);
  }
  renameSync(CONFIG, BACKUP);
  moved = true;
  process.on('exit', restoreConfig);
  for (const sig of ['SIGINT', 'SIGTERM']) process.on(sig, () => process.exit(130));
  console.log(`moved ${CONFIG} aside to ${BACKUP} for the run`);
}
for (const p of [CONFIG, DATA, UNIT_FILE]) {
  if (existsSync(p)) {
    restoreConfig();
    console.log(`refusing to run: ${p} exists (this test would modify a real Blether setup)`);
    process.exit(2);
  }
}
if (systemctl('cat', `${UNIT}.service`) !== 'error') {
  restoreConfig();
  console.log(`refusing to run: a ${UNIT} unit is already known to systemd`);
  process.exit(2);
}

async function connectedLocal() {
  await until('connected to Local WeeChat', async () =>
    (await statusText()).startsWith('Connected') && (await text('.sidebar .meta strong'))[0] === 'Local WeeChat', 30000);
}

let ERGO = null;
try {
  console.log(`Blether managed e2e — screenshots in ${SHOTS}`);
  ERGO = await serveErgo();
  await startApp({ BLETHER_SECRETS: 'file' });

  await step('"This computer" shows the installed WeeChat and sets it up', async () => {
    await until('connect form', () => js(`return !!document.querySelector('.kinds')`));
    await clickText('.kinds .kind strong', 'This computer');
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
    if (!profile.onboarded) throw new Error('profile not marked as set up');
    const irc = readFileSync(join(DATA, 'weechat/irc.conf'), 'utf8');
    if (!irc.includes('net127.nicks = "managede2e"') || !irc.includes('net127.autojoin = "#setup,#second"')) throw new Error('irc.conf not saved as set up');
  });

  await step('the setup is in Settings → Connection too; Skip closes it', async () => {
    await click('.sidebar header [title^="Settings"]');
    await clickText('.dialog.settings nav button', 'Connection');
    await until('setup button', () => js(`return !!document.querySelector('[data-irc-setup-open] button')`));
    await click('[data-irc-setup-open] button');
    await until('dialog', () => js(`return !!document.querySelector('[data-irc-setup]')`));
    await click('[data-irc-setup] [data-irc-setup-skip]');
    await until('closed', () => js(`return !document.querySelector('[data-irc-setup]')`));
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
    await startApp({ BLETHER_SECRETS: 'file' });
    await connectedLocal();
    await until('buffer survived', () => js(`return !!${sidebarItem('core.managed_e2e')}`));
    // Set up already: not offered again.
    await new Promise((r) => setTimeout(r, 1500));
    if (await js(`return !!document.querySelector('[data-irc-setup]')`)) throw new Error('setup offered again');
    if (systemctl('show', '-p', 'MainPID', '--value', `${UNIT}.service`) !== pid) throw new Error('WeeChat was restarted');
    await shot('21-managed-connected');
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
  rmSync(DATA, { recursive: true, force: true });
  rmSync(CONFIG, { recursive: true, force: true });
  const left = [CONFIG, DATA, UNIT_FILE].filter(existsSync);
  console.log(left.length ? `cleanup incomplete: ${left}` : 'cleaned up (unit disabled and removed, data and config deleted)');
  restoreConfig();
  await ERGO?.stop();
}
