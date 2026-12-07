// Connection scenarios of the real app against real WeeChat instances (weechat-testkit
// `serve`): auth errors, TLS certificate trust, TOTP, UNIX socket and SSH profiles, reconnect
// after restart, /upgrade, scrollback paging, desktop notifications and the tray item.
//
//   cargo build -p weechat-testkit --example serve && cargo tauri build --no-bundle
//   node ui/e2e/connections.e2e.mjs [screenshot-dir]
import { spawn } from 'node:child_process';
import { existsSync, mkdtempSync, readFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import {
  APP,
  bufferTitle,
  click,
  clickText,
  js,
  passedCount,
  readPng,
  selectBuffer,
  send,
  serveWeechat,
  setShotsDir,
  sh,
  shot,
  sidebarItem,
  sleep,
  startApp,
  statusText,
  step,
  stopApp,
  text,
  totp,
  type,
  until,
} from './lib.mjs';

const SHOTS = resolve(process.argv[2] ?? join(tmpdir(), 'blether-e2e'));
setShotsDir(SHOTS);
const config = mkdtempSync(join(tmpdir(), 'blether-e2e-config-'));
const TOTP_SECRET = 'JBSWY3DPEHPK3PXP';
const settings = () => JSON.parse(readFileSync(join(config, 'blether/settings.json'), 'utf8'));

const servers = [];
const monitors = [];

async function connectedTo(name, timeout = 20000) {
  await until(
    `connected to ${name}`,
    async () => (await statusText()).startsWith('Connected') && (await text('.sidebar .meta strong'))[0] === name,
    timeout,
  );
}
const problemTitle = async () => (await text('.problem .ptitle'))[0] ?? '';
const chooseKind = (label) => clickText('.kinds .kind strong', label);
const passwordInput = '.form input[type="password"]';

async function openNewConnection() {
  if (await js(`return !!document.querySelector('.sidebar .profile')`)) await click('.sidebar .profile');
  await until('connection manager', () => js(`return !!document.querySelector('.card')`));
  if (await js(`return !document.querySelector('.kinds')`)) {
    await until('New button', () => clickText('.section-head .btn', 'New'));
  }
  await until('connection form', () => js(`return !!document.querySelector('.kinds')`));
}

/** Watch freedesktop notifications on the session bus (the real D-Bus path the app uses). */
function watchNotifications() {
  const p = spawn('dbus-monitor', ['--session', "type='method_call',interface='org.freedesktop.Notifications',member='Notify'"], {
    stdio: ['ignore', 'pipe', 'ignore'],
  });
  let out = '';
  p.stdout.on('data', (d) => (out += d));
  monitors.push(p);
  return { output: () => out, stop: () => p.kill() };
}

/** The app's StatusNotifierItem (tray icon) on D-Bus, found by process id. */
function trayItem() {
  const pid = sh('ps', ['-eo', 'pid,args'])
    .split('\n')
    .find((l) => l.trim().split(/\s+/)[1] === APP)
    ?.trim()
    .split(/\s+/)[0];
  if (!pid) throw new Error('app process not found');
  const items = sh('busctl', ['--user', 'get-property', 'org.kde.StatusNotifierWatcher', '/StatusNotifierWatcher', 'org.kde.StatusNotifierWatcher', 'RegisteredStatusNotifierItems']);
  for (const item of items.match(/"[^"]+"/g) ?? []) {
    const raw = item.slice(1, -1);
    const slash = raw.indexOf('/');
    const [bus, path] = [raw.slice(0, slash), raw.slice(slash)];
    try {
      const owner = sh('busctl', ['--user', 'call', 'org.freedesktop.DBus', '/org/freedesktop/DBus', 'org.freedesktop.DBus', 'GetConnectionUnixProcessID', 's', bus]);
      if (owner.trim().split(/\s+/)[1] === pid) {
        const prop = (name) => sh('busctl', ['--user', 'get-property', bus, path, 'org.kde.StatusNotifierItem', name]).trim();
        return { bus, path, prop };
      }
    } catch {
      /* item of another app went away */
    }
  }
  return null;
}

try {
  console.log(`Blether connection e2e — screenshots in ${SHOTS}`);
  const P = await serveWeechat(['--script', 'lines.py']);
  servers.push(P);
  await P.ctl('command /buffer add history');
  await P.ctl('command /repeat 1500 /print -buffer core.history history line ${repeat_index}');
  await P.ctl('command /buffer add notifyme');
  await startApp({ XDG_CONFIG_HOME: config, BLETHER_SECRETS: 'file' });

  await step('wrong password shows an authentication error', async () => {
    await until('connect form', () => js(`return !!document.querySelector('.kinds')`));
    await type('input[placeholder="https://chat.example.org:9001"]', P.url);
    await type(passwordInput, 'wrong-password');
    await click('.form button.primary');
    await until('auth problem', async () => (await problemTitle()).includes('Authentication failed'));
    await shot('10-auth-failed');
  });

  await step('editing the connection with the right password connects', async () => {
    await clickText('.problem .btn', 'Edit connection');
    await until('edit form', () => js(`return !!document.querySelector('.form')`));
    await type(passwordInput, P.password);
    await click('.form button.primary');
    const name = new URL(P.url).host;
    await connectedTo(name);
    await until('history buffer', () => js(`return !!${sidebarItem('core.history')}`));
  });

  await step('scrolling up pages in all 1500 lines of history, keeping the view anchored', async () => {
    await selectBuffer('core.history');
    await until('history selected', async () => (await bufferTitle()) === 'history');
    await until('latest line', async () => (await text('.timeline .message')).includes('history line 1500'));
    const initial = (await text('.timeline .message')).length;
    if (initial >= 1500) throw new Error(`expected a partial initial window, got ${initial}`);
    let anchoredChecks = 0;
    let loads = 0;
    for (let i = 0; i < 40; i++) {
      const done = await js(`return !!document.querySelector('.history.start')`);
      if (done) break;
      // Reaching the top triggers loading; the oldest line on screen at that moment must
      // stay on screen once older lines are inserted above it.
      const before = await js(`const t = document.querySelector('.timeline');
        t.scrollTop = 0;
        const first = t.querySelector('.message');
        t.dispatchEvent(new Event('scroll'));
        return first ? first.textContent : null;`);
      await sleep(400);
      if (before && before !== 'history line 1') {
        loads++;
        // The line that was at the top before loading must still be visible (no jump).
        const visible = await js(`const t = document.querySelector('.timeline'), r = t.getBoundingClientRect();
          const m = [...t.querySelectorAll('.message')].find(m => m.textContent === arguments[0]);
          if (!m) return false; const b = m.getBoundingClientRect(); return b.bottom > r.top && b.top < r.bottom;`, before);
        if (visible) anchoredChecks++;
        if (process.env.E2E_DEBUG)
          console.log('   ', i, JSON.stringify(before), visible, await js(`const t = document.querySelector('.timeline');
            return [t.scrollTop, t.scrollHeight, t.querySelectorAll('.message').length, t.querySelector('.message')?.textContent]`));
      }
    }
    const all = await text('.timeline .message');
    if (!all.includes('history line 1') || all.length !== 1500)
      throw new Error(`got ${all.length} lines, first ${all[0]}, start marker ${await js(`return !!document.querySelector('.history.start')`)}`);
    if (loads < 3 || anchoredChecks !== loads) throw new Error(`scroll position jumped (${anchoredChecks}/${loads} loads anchored)`);
    await shot('11-history-start');
  });

  await step('highlights and private messages raise desktop notifications (D-Bus)', async () => {
    const mon = watchNotifications();
    await sleep(500);
    await P.ctl('command /tk_print core.notifyme notify_highlight,nick_carol carol ping from carol');
    await P.ctl('command /tk_print core.notifyme notify_private,nick_dave dave a private word');
    await until('highlight notification', () => mon.output().includes('ping from carol') && mon.output().includes('carol in notifyme'));
    await until('private notification', () => mon.output().includes('a private word'));
    // Nothing for the buffer being viewed in a focused window.
    await selectBuffer('core.notifyme');
    await until('notifyme selected', async () => (await bufferTitle()) === 'notifyme');
    await P.ctl('command /tk_print core.notifyme notify_highlight,nick_carol carol you are looking at me');
    await until('line shown', async () => (await text('.timeline .message')).some((t) => t.includes('you are looking at me')));
    await sleep(1000);
    if (mon.output().includes('you are looking at me')) throw new Error('notified for the viewed buffer');
    mon.stop();
  });

  await step('tray icon shows a red badge for mentions and clears it when read', async () => {
    const tray = await until('tray item on D-Bus', () => trayItem(), 10000);
    const unq = (v) => v.replace(/^s "|"$/g, '');
    // What the panel draws: <IconThemePath>/<IconName>.png, badge dot in the bottom-right corner.
    const badge = () => {
      const img = readPng(join(unq(tray.prop('IconThemePath')), `${unq(tray.prop('IconName'))}.png`));
      const r = Math.min(img.width, img.height) * 0.24;
      return img.px(Math.round(img.width - r), Math.round(img.height - r));
    };
    const isRed = ([r, g, b, a]) => r > 200 && g < 100 && b < 100 && a > 200;
    await P.ctl('command /buffer add trayme');
    await until('trayme', () => js(`return !!${sidebarItem('core.trayme')}`));
    await P.ctl('command /tk_print core.trayme notify_highlight,nick_carol carol tray test');
    await until('red badge', () => isRed(badge()));
    await selectBuffer('core.trayme');
    await until('badge no longer red', () => !isRed(badge()));
    console.log(`    tray item ${tray.bus}${tray.path}; badge pixel after reading: ${badge()}`);
  });

  await step('reconnects and resyncs after WeeChat restarts', async () => {
    const seen = new Set();
    let polling = true;
    const poller = (async () => {
      while (polling) {
        seen.add((await statusText().catch(() => '')).split(' ')[0]);
        await sleep(100);
      }
    })();
    await P.ctl('restart');
    await until('reconnected', async () => seen.has('Reconnecting') && (await statusText()).startsWith('Connected'), 30000);
    polling = false;
    await poller;
    // A fresh WeeChat: buffers created before the restart are gone after the resync.
    await until('resynced', () => js(`return !${sidebarItem('core.history')} && !!${sidebarItem('core.weechat')}`));
    await shot('12-after-restart');
  });

  await step('/upgrade typed in the composer keeps the session', async () => {
    await selectBuffer('core.weechat');
    await until('core selected', async () => (await bufferTitle()) === 'weechat');
    await send('/upgrade');
    await until('upgrade done', async () => (await text('.timeline .message')).some((t) => t.includes('Upgrade done')), 20000);
    await until('connected', async () => (await statusText()).startsWith('Connected'));
    await P.ctl('command /buffer add after_upgrade');
    await until('live after upgrade', () => js(`return !!${sidebarItem('core.after_upgrade')}`));
  });

  const T = await serveWeechat(['--tls', '--totp', TOTP_SECRET]);
  servers.push(T);
  const tlsName = new URL(T.tls_url).host;

  await step('self-signed TLS relay asks to trust the certificate fingerprint', async () => {
    await openNewConnection();
    await type('input[placeholder="https://chat.example.org:9001"]', T.tls_url);
    await type(passwordInput, T.password);
    await click('.form button.primary');
    await until('certificate problem', async () => (await problemTitle()).includes('Unverified certificate'));
    const shown = (await text('.problem .fp'))[0];
    const real = sh('openssl', ['x509', '-in', join(T.dir, 'relay.pem'), '-noout', '-fingerprint', '-sha256']).split('=')[1].trim();
    if (shown !== real) throw new Error(`fingerprint shown ${shown} != openssl ${real}`);
    await shot('13-trust-certificate');
  });

  await step('trusting it pins the certificate, then asks for a TOTP code', async () => {
    await clickText('.problem .btn', 'Trust and connect');
    await until('totp problem', async () => (await problemTitle()).includes('Two-factor code'));
    await shot('14-totp');
    const pinned = settings().profiles.find((p) => p.name === tlsName)?.target.pinned_cert;
    const real = sh('openssl', ['x509', '-in', join(T.dir, 'relay.pem'), '-noout', '-fingerprint', '-sha256']).split('=')[1].trim();
    if (pinned?.toUpperCase() !== real.replaceAll(':', '')) throw new Error(`pinned ${pinned}`);
  });

  await step('a wrong TOTP code is refused and asked again; the current code connects', async () => {
    await type('.totp input', '000000');
    await click('.totp button');
    await until('code rejected', async () => (await text('.problem p.bad'))[0]?.includes('not accepted'));
    if ((await statusText()).startsWith('Connected')) throw new Error('connected with a wrong TOTP code');
    await shot('14b-totp-rejected');
    await type('.totp input', totp(TOTP_SECRET));
    await click('.totp button');
    await connectedTo(tlsName);
  });

  await step('with the TOTP secret stored, it connects without asking', async () => {
    await click('.sidebar .profile');
    await until('profiles', () => js(`return !!document.querySelector('.profiles')`));
    await clickText('.profiles li .btn', 'Disconnect');
    await until('disconnected', async () => !(await statusText()).startsWith('Connected'));
    await js(`const li = [...document.querySelectorAll('.profiles li')].find(l => l.querySelector('strong').textContent === arguments[0]);
      li.querySelector('button[title="Edit"]').click();`, tlsName);
    await until('edit form', () => js(`return !!document.querySelector('.form')`));
    await type('input[placeholder="Base32, if 2FA is enabled"]', TOTP_SECRET);
    await click('.form button.primary');
    await connectedTo(tlsName);
    if (!settings().profiles.find((p) => p.name === tlsName)?.has_totp_secret) throw new Error('has_totp_secret not saved');
  });

  const U = await serveWeechat(['--sshd']);
  servers.push(U);

  await step('local UNIX socket profile', async () => {
    await openNewConnection();
    await chooseKind('Local socket');
    await type('input[placeholder="/run/user/1000/weechat/relay-api.sock"]', U.socket);
    await type(passwordInput, U.password);
    await click('.form button.primary');
    await connectedTo('Local socket');
  });

  await step('SSH profile tunnels to the remote relay socket', async () => {
    await openNewConnection();
    await chooseKind('Over SSH');
    await type('input[placeholder="me@server or a Host from ~/.ssh/config"]', U.sshd.destination);
    await type('input[placeholder="22"]', String(U.sshd.port));
    await type('.grid2 input[placeholder="/run/user/1000/weechat/relay-api.sock"]', U.socket);
    await type('input[placeholder="IdentityFile=~/.ssh/irc, ProxyJump=bastion"]', U.sshd.options.join(', '));
    await type(passwordInput, U.password);
    await shot('15-ssh-form');
    await click('.form button.primary');
    await connectedTo(U.sshd.destination);
    const p = settings().profiles.find((p) => p.target.type === 'ssh');
    if (JSON.stringify(p.target.options) !== JSON.stringify(U.sshd.options)) throw new Error(`options ${JSON.stringify(p.target.options)}`);
    const sock = join(process.env.XDG_RUNTIME_DIR, 'blether', `tunnel-${p.id.replace(/[^A-Za-z0-9-]/g, '_')}.sock`);
    if (!existsSync(sock)) throw new Error(`tunnel socket ${sock} missing`);
    await shot('16-ssh-connected');
  });

  console.log(`\n${passedCount()} passed`);
  await stopApp();
} catch (e) {
  console.log(`\n${passedCount()} passed, 1 failed`);
  await stopApp();
  process.exitCode = 1;
} finally {
  monitors.forEach((m) => m.kill());
  await Promise.all(servers.map((s) => s.stop()));
}
