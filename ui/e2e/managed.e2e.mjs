// "This computer": the app provisions its own weechat-headless as a systemd user service,
// connects over its private UNIX socket, and WeeChat keeps running while the app is closed.
// Uses the real systemd user session and default XDG paths, so it refuses to run if any of
// them already exist, and removes everything it created afterwards.
//
//   cargo tauri build --no-bundle && node ui/e2e/managed.e2e.mjs [screenshot-dir]
import { existsSync, readFileSync, rmSync, statSync } from 'node:fs';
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

for (const p of [CONFIG, DATA, UNIT_FILE]) {
  if (existsSync(p)) {
    console.log(`refusing to run: ${p} exists (this test would modify a real Blether setup)`);
    process.exit(2);
  }
}
if (systemctl('cat', `${UNIT}.service`) !== 'error') {
  console.log(`refusing to run: a ${UNIT} unit is already known to systemd`);
  process.exit(2);
}

async function connectedLocal() {
  await until('connected to Local WeeChat', async () =>
    (await statusText()).startsWith('Connected') && (await text('.sidebar .meta strong'))[0] === 'Local WeeChat', 30000);
}

try {
  console.log(`Blether managed e2e — screenshots in ${SHOTS}`);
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

  await step('runs as an enabled systemd user service; socket, secrets and profile are private to the user', async () => {
    if (systemctl('is-active', `${UNIT}.service`) !== 'active') throw new Error('unit not active');
    if (systemctl('is-enabled', `${UNIT}.service`) !== 'enabled') throw new Error('unit not enabled');
    const unit = readFileSync(UNIT_FILE, 'utf8');
    if (!unit.includes('weechat-headless') || !unit.includes(join(DATA, 'weechat'))) throw new Error(unit);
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
}
