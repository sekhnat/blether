// Connection scenarios of the real app against real WeeChat instances (weechat-testkit
// `serve`): auth errors, TLS certificate trust, TOTP, UNIX socket and SSH profiles, reconnect
// after restart, /upgrade, scrollback paging, desktop notifications and the tray item.
//
//   cargo build -p weechat-testkit --example serve && cargo tauri build --no-bundle --features test-hooks
//   node ui/e2e/connections.e2e.mjs [screenshot-dir]
import { spawn } from 'node:child_process';
import { existsSync, mkdtempSync, readdirSync, readFileSync, statSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import {
  APP,
  KEY,
  appEnv,
  clearComposer,
  composerValue,
  bufferTitle,
  click,
  clickText,
  closeSettings,
  js,
  openSettings,
  PLASMA,
  passedSummary,
  reportFailure,
  sniPixmap,
  restartApp,
  selectBuffer,
  send,
  serveErgo,
  serveWeechat,
  setPref,
  setShotsDir,
  sh,
  shot,
  sidebarItem,
  skipStep,
  sleep,
  startApp,
  statusText,
  step,
  stopApp,
  text,
  freshTotp,
  type,
  until,
  windowSize,
  windowTitle,
  watchNotifications,
  runAsked,
} from './lib.mjs';

const SHOTS = resolve(process.argv[2] ?? join(tmpdir(), 'blether-e2e'));
setShotsDir(SHOTS);
const config = mkdtempSync(join(tmpdir(), 'blether-e2e-config-'));
const TOTP_SECRET = 'JBSWY3DPEHPK3PXP';
const SETTINGS = join(config, 'blether/settings.json');
/** Drafts are data, not settings: in the data directory e2e/lib.mjs gives the app. */
const DRAFTS = join(`${config}-data`, 'blether/drafts.json');
const drafts = () => (existsSync(DRAFTS) ? JSON.parse(readFileSync(DRAFTS, 'utf8')) : {});
const settings = () => JSON.parse(readFileSync(SETTINGS, 'utf8'));
const secrets = () => (existsSync(join(config, 'blether/secrets.json')) ? JSON.parse(readFileSync(join(config, 'blether/secrets.json'), 'utf8')) : {});
const isListed = (name) => js(`return !!(${sidebarItem(name)})`);
const badgeOf = (name) => js(`return ${sidebarItem(name)}?.querySelector('.badge')?.textContent.trim() ?? null`);

/** A step that needs Plasma's notification server or tray host: skipped without one (CI). */
const plasmaStep = (name, fn) => (PLASMA ? step(name, fn) : skipStep(name, 'needs a Plasma session'));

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

/** Close every open connection: the next one is the only one (each scenario has its relay). */
async function closeConnections() {
  for (const profileId of settings().open_profiles ?? []) {
    await js(`return window.__TAURI_INTERNALS__.invoke('disconnect', { profileId: arguments[0] })`, profileId);
  }
  await until('no connection left', () => js(`return !document.querySelector('.sidebar')`));
}

/** The form for a new connection; with `keep`, beside the connections open (else they close). */
async function openNewConnection({ keep = false } = {}) {
  if (!keep) await closeConnections();
  if (await js(`return !!document.querySelector('.sidebar .profile')`)) await click('.sidebar .profile');
  await until('connection manager', () => js(`return !!document.querySelector('.card')`));
  if (await js(`return !document.querySelector('.kinds')`)) {
    // A connection's form left open (editing one): back to the list first.
    await js(`[...document.querySelectorAll('.section-head .btn')].find((b) => b.textContent.trim() === 'Back')?.click()`);
    await until('New button', () => clickText('.section-head .btn', 'New'));
  }
  await until('connection form', () => js(`return !!document.querySelector('.kinds')`));
}

/** Notifications sent on the session bus, with the id the server gave each (busctl monitor):
 *  `list()` → [{ summary, body, actions, id }]. */
function watchNotifyIds() {
  const p = spawn('busctl', ['--user', 'monitor', 'org.freedesktop.Notifications', '--json=short'], { stdio: ['ignore', 'pipe', 'ignore'] });
  const calls = new Map();
  const shown = [];
  let buf = '';
  p.stdout.on('data', (d) => {
    buf += d;
    let nl;
    while ((nl = buf.indexOf('\n')) >= 0) {
      const line = buf.slice(0, nl);
      buf = buf.slice(nl + 1);
      let m;
      try {
        m = JSON.parse(line);
      } catch {
        continue;
      }
      if (m.type === 'method_call' && m.member === 'Notify') {
        const [, , , summary, body, actions] = m.payload.data;
        calls.set(`${m.sender}/${m.cookie}`, { summary, body, actions, id: null });
      } else if (m.type === 'method_return') {
        const call = calls.get(`${m.destination}/${m.reply_cookie}`);
        if (call) {
          call.id = m.payload.data[0];
          shown.push(call);
        }
      }
    }
  });
  monitors.push(p);
  return { list: () => shown, stop: () => p.kill() };
}

/** What the notification server sends when a notification's action is chosen. */
const invokeAction = (id, action) =>
  sh('gdbus', ['emit', '--session', '--object-path', '/org/freedesktop/Notifications', '--signal', 'org.freedesktop.Notifications.ActionInvoked', `uint32 ${id}`, `'${action}'`]);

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
        const json = (name) =>
          JSON.parse(sh('busctl', ['--user', '--json=short', 'get-property', bus, path, 'org.kde.StatusNotifierItem', name])).data;
        /** What the panel calls on a left click. */
        const activate = () => sh('busctl', ['--user', 'call', bus, path, 'org.kde.StatusNotifierItem', 'Activate', 'ii', '0', '0']);
        return { bus, path, prop, json, activate };
      }
    } catch {
      /* item of another app went away */
    }
  }
  return null;
}

/** 1.5 s of silence as a WAV file: a real sound for the players, no noise on the desktop. */
function silentWav(path) {
  const rate = 44100, samples = Math.round(rate * 1.5), data = samples * 2;
  const b = Buffer.alloc(44 + data);
  b.write('RIFF', 0);
  b.writeUInt32LE(36 + data, 4);
  b.write('WAVEfmt ', 8);
  b.writeUInt32LE(16, 16);
  b.writeUInt16LE(1, 20); // PCM
  b.writeUInt16LE(1, 22); // mono
  b.writeUInt32LE(rate, 24);
  b.writeUInt32LE(rate * 2, 28);
  b.writeUInt16LE(2, 32);
  b.writeUInt16LE(16, 34);
  b.write('data', 36);
  b.writeUInt32LE(data, 40);
  writeFileSync(path, b);
  return path;
}

/** Audio streams of the notification sound players (PipeWire, through its Pulse API). */
const playerStreams = () =>
  sh('pactl', ['list', 'sink-inputs'])
    .split(/\n(?=Sink Input #)/)
    .filter((s) => /application\.(process\.binary|name) = "(canberra-gtk-play|pw-play)"/.test(s)).length;

/** Watch for a player stream while `fn` runs; resolves to whether one appeared. */
async function soundPlayedDuring(fn, ms = 4000) {
  let seen = false;
  const end = Date.now() + ms;
  const poll = (async () => {
    while (Date.now() < end && !seen) {
      if (playerStreams() > 0) seen = true;
      await sleep(80);
    }
  })();
  await fn();
  await poll;
  return seen;
}

const notificationServer = (method) =>
  sh('gdbus', ['call', '--session', '--dest', 'org.freedesktop.Notifications', '--object-path', '/org/freedesktop/Notifications', '--method', method]);
const dndOn = () =>
  sh('busctl', ['--user', 'get-property', 'org.freedesktop.Notifications', '/org/freedesktop/Notifications', 'org.freedesktop.Notifications', 'Inhibited'])
    .trim() === 'b true';

/** Choose the sound mode (and file) in the settings dialog, as a user would. */
async function setSound(mode, file) {
  await openSettings();
  await clickText('.dialog.settings nav button', 'Notifications');
  await click(`.dialog.settings [data-setting="sound"] button[data-value="${mode}"]`);
  if (file) {
    await until('file field', () => js(`return !!document.querySelector('.dialog.settings [data-setting="sound_file"] input')`));
    await js(`const i = document.querySelector('.dialog.settings [data-setting="sound_file"] input');
      i.value = arguments[0]; i.dispatchEvent(new Event('change', { bubbles: true }));`, file);
  }
  await until(`sound ${mode} saved`, () => settings().prefs.sound === mode && (!file || settings().prefs.sound_file === file));
  await closeSettings();
}

try {
  console.log(`Blether connection e2e — screenshots in ${SHOTS}`);
  const P = await serveWeechat(['--script', 'lines.py']);
  servers.push(P);
  await P.ctl('command /buffer add history');
  await P.ctl('command /repeat 1500 /print -buffer core.history history line ${repeat_index}');
  await P.ctl('command /buffer add notifyme');
  await P.ctl('command /buffer add soundme');
  // More buffers than are loaded with the sync (G24: the first 25 by number).
  await P.ctl('command /repeat 30 /buffer add lazy${repeat_index}');
  await P.ctl('command /repeat 30 /print -buffer core.lazy${repeat_index} lazy line ${repeat_index}');
  await startApp({ XDG_CONFIG_HOME: config, BLETHER_SECRETS: 'file' });

  await step('wrong password shows an authentication error', async () => {
    await until('connect form', () => js(`return !!document.querySelector('.kinds')`));
    // BLETHER_SECRETS=file: the form says a saved password goes to a plain file.
    await until('file storage told', () => js(`return !!document.querySelector('[data-file-storage]')`));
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

  await step('buffers beyond the first 25 get their lines when first shown (G24)', async () => {
    await until('lazy30 listed', () => js(`return !!${sidebarItem('core.lazy30')}`));
    await selectBuffer('core.lazy30');
    await until('lazy30 selected', async () => (await bufferTitle()) === 'lazy30');
    await until('its line', async () => (await text('.timeline .message')).includes('lazy line 30'));
    if (await js(`return !!document.querySelector('.timeline [data-loading]')`)) throw new Error('still loading');
  });

  await step('scrolling up pages in all 1500 lines of history, keeping the view anchored', async () => {
    await selectBuffer('core.history');
    await until('history selected', async () => (await bufferTitle()) === 'history');
    await until('latest line', async () => (await text('.timeline .message')).includes('history line 1500'));
    const count = () => js(`return document.querySelectorAll('.timeline .message').length`);
    const atStart = () => js(`return !!document.querySelector('.history.start')`);
    if ((await count()) >= 1500) throw new Error(`expected a partial initial window, got ${await count()}`);
    // Each scroll to the top shows older lines: drawn from those loaded, or fetched from
    // WeeChat in pages. The line that was at the top stays on screen (no jump), and at most
    // 600 lines are drawn (the newest are dropped while reading back).
    const steps = [];
    for (let i = 0; i < 60 && !(await atStart()); i++) {
      const before = await js(`const t = document.querySelector('.timeline');
        t.scrollTop = 0;
        const first = t.querySelector('.message');
        t.dispatchEvent(new Event('scroll'));
        return first ? first.textContent : null;`);
      const t0 = Date.now();
      await until('older lines', async () => (await js(`return document.querySelector('.timeline .message')?.textContent ?? null`)) !== before || (await atStart()));
      const ms = Date.now() - t0;
      await sleep(300);
      const drawn = await count();
      if (drawn > 600) throw new Error(`${drawn} lines drawn`);
      const visible = await js(`const t = document.querySelector('.timeline'), r = t.getBoundingClientRect();
        const m = [...t.querySelectorAll('.message')].find(m => m.textContent === arguments[0]);
        if (!m) return false; const b = m.getBoundingClientRect(); return b.bottom > r.top && b.top < r.bottom;`, before);
      const shown = await js(`const t = document.querySelector('.timeline'), r = t.getBoundingClientRect();
        return [...t.querySelectorAll('.message')].find(m => m.getBoundingClientRect().bottom > r.top)?.textContent ?? null;`);
      steps.push({ top: before, drawn, anchored: visible, ms, shown });
    }
    if (!(await atStart())) throw new Error(`the start was not reached: ${JSON.stringify(steps.slice(-3))}`);
    const first = (await text('.timeline .message'))[0];
    if (first !== 'history line 1') throw new Error(`first line at the start: ${first}`);
    if (steps.length < 3) throw new Error(`expected several steps back, got ${JSON.stringify(steps)}`);
    if (!steps.every((c) => c.anchored)) throw new Error(`scroll position jumped: ${JSON.stringify(steps)}`);
    await shot('11-history-start');
  });

  await plasmaStep('highlights and private messages raise desktop notifications (D-Bus)', async () => {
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

  await plasmaStep('notifications offer Open and Mark read: Mark read clears the buffer, Open shows it (G7)', async () => {
    const mon = watchNotifyIds();
    await P.ctl('command /buffer add actme');
    await until('actme listed', () => js(`return !!${sidebarItem('core.actme')}`));
    await selectBuffer('core.weechat');
    await until('core selected', async () => (await bufferTitle()) === 'weechat');
    await sleep(500);
    await P.ctl('command /tk_print core.actme notify_highlight,nick_carol carol mark me read');
    const first = await until('notification', () => mon.list().find((n) => n.body.includes('mark me read')));
    if (JSON.stringify(first.actions) !== JSON.stringify(['default', 'Open', 'mark-read', 'Mark read'])) throw new Error(`actions: ${first.actions}`);
    await until('unread badge', () => badgeOf('core.actme'));
    invokeAction(first.id, 'mark-read');
    await until('marked read', async () => !(await badgeOf('core.actme')));
    if ((await bufferTitle()) !== 'weechat') throw new Error('Mark read changed the buffer');

    await P.ctl('command /tk_print core.actme notify_highlight,nick_carol carol open me');
    const second = await until('second notification', () => mon.list().find((n) => n.body.includes('open me')));
    invokeAction(second.id, 'default');
    await until('opened', async () => (await bufferTitle()) === 'actme');
    mon.stop();
  });

  await plasmaStep('notification sound: with the notification, or played here; none when off (F8)', async () => {
    // The e2e window has focus (viewing core.notifyme), so sound must be allowed while focused.
    await setPref('sound_when_focused', true, SETTINGS);
    await setSound('theme');
    const serverPlays = notificationServer('org.freedesktop.Notifications.GetCapabilities').includes("'sound'");
    const dnd = dndOn();
    let mon = watchNotifications();
    await sleep(300);
    const theme = await soundPlayedDuring(async () => {
      await P.ctl('command /tk_print core.soundme notify_highlight,nick_carol carol sound check one');
      await until('notified', () => mon.output().includes('sound check one'));
    });
    mon.stop();
    if (serverPlays) {
      if (!/"sound-name"\s*variant\s*string "message-new-instant"/.test(mon.output())) throw new Error(`no sound-name hint: ${mon.output()}`);
      if (theme) throw new Error('played locally although the notification server plays the sound');
    } else if (theme === dnd) throw new Error(`server without sound: local playback ${theme}, do-not-disturb ${dnd}`);

    // Notifications off: the sound file is played here (unless do-not-disturb is on).
    await setPref('notifications', false, SETTINGS);
    await setSound('file', silentWav(join(config, 'silence.wav')));
    await sleep(2100); // one sound every 2 s at most
    mon = watchNotifications();
    await sleep(300);
    const played = await soundPlayedDuring(() => P.ctl('command /tk_print core.soundme notify_highlight,nick_carol carol sound check two'));
    mon.stop();
    if (played === dnd) throw new Error(`notifications off: played ${played}, do-not-disturb ${dnd}`);
    if (mon.output().includes('sound check two')) throw new Error('notified although notifications are off');

    // Sound off: silence.
    await setSound('off');
    await sleep(2100);
    const silent = !(await soundPlayedDuring(() => P.ctl('command /tk_print core.soundme notify_highlight,nick_carol carol sound check three'), 3000));
    if (!silent) throw new Error('played a sound with the setting off');
    await setPref('notifications', true, SETTINGS);
    await setPref('sound_when_focused', false, SETTINGS);
    // Read them, so later steps start with no unread highlights.
    await selectBuffer('core.soundme');
    await until('soundme read', async () => (await badgeOf('core.soundme')) === null);
  });

  // What the panel draws: the item's IconPixmap, badge dot in the bottom-right corner.
  const trayBadge = (tray) => {
    const img = sniPixmap(tray.json('IconPixmap'));
    const r = Math.min(img.width, img.height) * 0.24;
    return img.px(Math.round(img.width - r), Math.round(img.height - r));
  };
  const isRed = ([r, g, b, a]) => r > 200 && g < 100 && b < 100 && a > 200;

  await plasmaStep('tray icon shows a red badge for mentions and clears it when read', async () => {
    const tray = await until('tray item on D-Bus', () => trayItem(), 10000);
    const badge = () => trayBadge(tray);
    await P.ctl('command /buffer add trayme');
    await until('trayme', () => js(`return !!${sidebarItem('core.trayme')}`));
    await P.ctl('command /tk_print core.trayme notify_highlight,nick_carol carol tray test');
    await until('red badge', () => isRed(badge()));
    await selectBuffer('core.trayme');
    await until('badge no longer red', () => !isRed(badge()));
    console.log(`    tray item ${tray.bus}${tray.path}; badge pixel after reading: ${badge()}`);
  });

  await step('Settings shows this connection; latency appears after the first ping (G1)', async () => {
    await openSettings();
    await clickText('.dialog.settings nav button', 'Connection');
    await until('connection info', async () => (await text('[data-info="weechat"]'))[0] === (await P.get('/api/version')).weechat_version);
    await until('relay api version', async () => /^\d+\.\d+/.test((await text('[data-info="relay"]'))[0] ?? ''));
    await until('scripts listed', async () => (await text('[data-scripts] summary'))[0]?.includes('loaded in WeeChat'));
    await until('round trip shown', async () => /^\d+ ms$/.test((await text('[data-info="latency"]'))[0] ?? ''), 40000);
    await shot('12b-connection-info');
    await closeSettings();
  });

  await step('WeeChat stopped: the status says so; Reconnect now connects without waiting (G1, G2)', async () => {
    // Relay clients may not run /quit (relay.network.commands "*,!quit"); SIGTERM runs it, as
    // `systemctl stop` does (weechat.signal.sigterm "quit -yes").
    await P.ctl('term');
    await until('stopped', async () => (await statusText()).startsWith('WeeChat stopped'), 15000);
    // Failed attempts double the wait; let it grow past what the test allows below.
    await until('long wait', async () => Number((await statusText()).match(/in (\d+)s/)?.[1] ?? 0) >= 8, 30000);
    await P.ctl('restart');
    await openSettings();
    await clickText('.dialog.settings nav button', 'Connection');
    await until('Reconnect now button', () => js(`return !!document.querySelector('[data-reconnect-now]')`));
    const start = Date.now();
    await click('[data-reconnect-now]');
    await until('connected', async () => (await statusText()).startsWith('Connected'), 6000);
    console.log(`    reconnected ${Date.now() - start} ms after Reconnect now`);
    await closeSettings();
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
    // Every status the sidebar shows, however briefly (the restart takes a fraction of a second).
    await js(`window.__statuses = new Set();
      const el = document.querySelector('[data-status-text]');
      window.__statusObserver = new MutationObserver(() => window.__statuses.add(el.textContent.trim()));
      window.__statusObserver.observe(el, { childList: true, characterData: true, subtree: true });`);
    await send('/upgrade');
    await runAsked('/upgrade');
    await until('upgrade done', async () => (await text('.timeline .message')).some((t) => t.includes('Upgrade done')), 20000);
    await until('connected', async () => (await statusText()).startsWith('Connected'));
    const statuses = await js(`window.__statusObserver.disconnect(); return [...window.__statuses]`);
    if (!statuses.includes('WeeChat is restarting…')) throw new Error(`statuses during /upgrade: ${statuses} (G2)`);
    await P.ctl('command /buffer add after_upgrade');
    await until('live after upgrade', () => js(`return !!${sidebarItem('core.after_upgrade')}`));
  });

  // ---- Glowing Bear parity, phase 1 (docs/specs/glowing-bear-parity.md) ----

  await step('unread indicators: tray badge and title count, each can be turned off (F7)', async () => {
    // Without a tray host (no Plasma), the title count only.
    const tray = PLASMA ? await until('tray item on D-Bus', () => trayItem(), 10000) : null;
    const red = () => tray !== null && isRed(trayBadge(tray));
    await P.ctl('command /buffer add indicators');
    await until('indicators', () => js(`return !!${sidebarItem('core.indicators')}`));
    await P.ctl('command /print -buffer core.indicators -tags notify_highlight,nick_carol carol ping for indicators');
    await until('title count', async () => /^\(\d+\) Blether$/.test(await windowTitle()));
    if (tray) await until('red badge', red);
    await setPref('tray_badge', false, SETTINGS);
    await until('badge gone', () => !red());
    if (!/^\(\d+\) Blether$/.test(await windowTitle())) throw new Error(`title count lost: ${await windowTitle()}`);
    await setPref('title_unread_count', false, SETTINGS);
    await until('plain title', async () => (await windowTitle()) === 'Blether');
    await P.ctl('command /print -buffer core.indicators -tags notify_highlight,nick_carol carol another ping');
    await until('unread badge in sidebar', async () => (await badgeOf('core.indicators')) === '2');
    await sleep(500);
    if ((await windowTitle()) !== 'Blether' || red()) throw new Error('an indicator came back while off');
    await setPref('tray_badge', true, SETTINGS);
    await setPref('title_unread_count', true, SETTINGS);
    await until('both back', async () => (!tray || red()) && /^\(\d+\) Blether$/.test(await windowTitle()));
    await selectBuffer('core.indicators');
    await until('read', async () => (await windowTitle()) === 'Blether' && !red());
  });

  await step('read-state sync off: reading clears Blether only, WeeChat keeps its hotlist (F2)', async () => {
    await setPref('sync_read_state', false, SETTINGS);
    await P.ctl('command /buffer add syncoff');
    await until('syncoff', () => js(`return !!${sidebarItem('core.syncoff')}`));
    await P.ctl('command /print -buffer core.syncoff -tags notify_highlight,nick_dave dave unread one');
    await P.ctl('command /print -buffer core.syncoff -tags notify_highlight,nick_dave dave unread two');
    await until('badge 2', async () => (await badgeOf('core.syncoff')) === '2');
    const id = (await P.get('/api/buffers/core.syncoff')).id;
    const marker = (await P.get('/api/buffers/core.syncoff')).last_read_line_id;
    await selectBuffer('core.syncoff');
    await until('read here', async () => (await badgeOf('core.syncoff')) === null);
    await selectBuffer('core.weechat');
    await sleep(2500); // reconciler runs ~1 s after bursts
    if ((await badgeOf('core.syncoff')) !== null) throw new Error('the reconciler brought the read count back');
    const hot = (await P.get('/api/hotlist')).find((h) => h.buffer_id === id);
    if (hot?.count[3] !== 2) throw new Error(`WeeChat's hotlist changed: ${JSON.stringify(hot)}`);
    if ((await P.get('/api/buffers/core.syncoff')).last_read_line_id !== marker) throw new Error("WeeChat's read marker moved");
    await P.ctl('command /print -buffer core.syncoff -tags notify_highlight,nick_dave dave unread three');
    await until('new line counts', async () => (await badgeOf('core.syncoff')) === '1');
    await setPref('sync_read_state', true, SETTINGS);
    await until("back to WeeChat's counts", async () => (await badgeOf('core.syncoff')) === '3');
  });

  await step('mark all as read, with confirmation, also clears WeeChat; the menu item can be hidden (F6)', async () => {
    for (const b of ['all1', 'all2']) {
      await P.ctl(`command /buffer add ${b}`);
      await until(b, () => js(`return !!${sidebarItem('core.' + b)}`));
      await P.ctl(`command /print -buffer core.${b} -tags notify_highlight,nick_erin erin unread in ${b}`);
    }
    await until('badges', async () => (await badgeOf('core.all1')) && (await badgeOf('core.all2')));
    await click('[data-sidebar-menu]');
    await until('menu', () => js(`return !!document.querySelector('[role=menu] [data-menu-item="mark-all-read"]')`));
    await shot('17-sidebar-menu');
    await click('[data-menu-item="mark-all-read"]');
    await until('confirmation', () => js(`return !!document.querySelector('[role=alertdialog]')`));
    const message = await js(`return document.querySelector('[role=alertdialog] p').textContent`);
    if (!message.includes('WeeChat')) throw new Error(`confirmation does not mention WeeChat: ${message}`);
    await shot('18-mark-all-read-confirm');
    await clickText('[role=alertdialog] .btn', 'Mark all as read');
    await until('no badges', () => js(`return !document.querySelector('.sidebar .badge')`));
    await until("WeeChat's hotlist empty", async () => (await P.get('/api/hotlist')).length === 0);

    await setPref('mark_all_read_confirm', false, SETTINGS);
    await P.ctl('command /print -buffer core.all1 -tags notify_highlight,nick_erin erin again');
    await until('badge', async () => (await badgeOf('core.all1')) === '1');
    await click('[data-sidebar-menu]');
    await until('menu', () => js(`return !!document.querySelector('[data-menu-item="mark-all-read"]')`));
    await click('[data-menu-item="mark-all-read"]');
    await until('cleared without asking', () => js(`return !document.querySelector('.sidebar .badge') && !document.querySelector('[role=alertdialog]')`));

    await setPref('mark_all_read_menu', false, SETTINGS);
    // The menu stays (Set away…), without the item.
    await click('[data-sidebar-menu]');
    await until('menu', () => js(`return !!document.querySelector('[role=menu]')`));
    if (await js(`return !!document.querySelector('[data-menu-item="mark-all-read"]')`)) throw new Error('menu item still shown');
    await type('[role=menu]', KEY.escape);
    await until('menu closed', () => js(`return !document.querySelector('[role=menu]')`));
    await setPref('mark_all_read_menu', true, SETTINGS);
    await setPref('mark_all_read_confirm', true, SETTINGS);
  });

  const profileName = new URL(P.url).host;

  await step('unsent text and sent lines survive a restart, in a private drafts.json (G8)', async () => {
    const entry = () => Object.values(drafts())[0]?.['core.after_upgrade'];
    await selectBuffer('core.after_upgrade');
    await until('after_upgrade selected', async () => (await bufferTitle()) === 'after_upgrade');
    await clearComposer();
    await type('.composer textarea', 'an unsent thought');
    await until('draft saved', () => entry()?.draft === 'an unsent thought');
    if ((statSync(DRAFTS).mode & 0o777) !== 0o600) throw new Error(`drafts.json mode ${(statSync(DRAFTS).mode & 0o777).toString(8)}`);
    await restartApp();
    await connectedTo(profileName);
    await selectBuffer('core.after_upgrade');
    await until('draft restored', async () => (await composerValue()) === 'an unsent thought');
    await type('.composer textarea', KEY.enter);
    await until('sent: draft gone, line kept', () => !entry()?.draft && entry()?.history?.includes('an unsent thought'));
    // Up recalls the line sent before the restart too.
    await restartApp();
    await connectedTo(profileName);
    await selectBuffer('core.after_upgrade');
    await until('composer empty', async () => (await composerValue()) === '');
    await type('.composer textarea', KEY.up);
    await until('history recalled', async () => (await composerValue()) === 'an unsent thought');
    await clearComposer();
  });

  await step('reopens the last buffer after a restart; with the setting off, the default buffer (F4)', async () => {
    await selectBuffer('core.after_upgrade');
    await until('saved', () => Object.values(settings().last_buffer ?? {}).includes('core.after_upgrade'), 5000);
    await restartApp();
    await connectedTo(profileName);
    await until('last buffer selected', async () => (await bufferTitle()) === 'after_upgrade');
    await setPref('restore_last_buffer', false, SETTINGS);
    await restartApp();
    await connectedTo(profileName);
    await sleep(500);
    if ((await bufferTitle()) === 'after_upgrade') throw new Error('restored the last buffer while the setting is off');
    await setPref('restore_last_buffer', true, SETTINGS);
  });

  await step('history on this computer: read offline with a note, searched beyond WeeChat, deleted (G19)', async () => {
    const HISTORY = join(`${config}-data`, 'blether/history.db');
    const stored = (like) =>
      Number(
        sh('python3', [
          '-c',
          'import sqlite3,sys; c=sqlite3.connect(sys.argv[1]); print(c.execute("select count(*) from lines where message like ?", (sys.argv[2],)).fetchone()[0])',
          HISTORY,
          like,
        ]).trim(),
      );
    if (existsSync(HISTORY)) throw new Error('history.db exists before the history was turned on');
    await openSettings();
    await clickText('.dialog.settings nav button', 'Connection');
    await click('[data-setting="history"] input');
    await until('saved on the profile', () => settings().profiles.every((p) => p.history));
    await closeSettings();
    await selectBuffer('core.after_upgrade');
    await P.ctl('command /print -buffer core.after_upgrade kept on this computer');
    await until('line shown', async () => (await text('.timeline .message')).includes('kept on this computer'));
    await until('stored', () => existsSync(HISTORY) && stored('%kept on this computer%') === 1, 10000);
    if ((statSync(HISTORY).mode & 0o777) !== 0o600) throw new Error(`history.db mode ${(statSync(HISTORY).mode & 0o777).toString(8)}`);
    // WeeChat forgets the line; then it is down when Blether starts.
    await P.ctl('command /buffer clear core.after_upgrade');
    await until('cleared', async () => !(await text('.timeline .message')).includes('kept on this computer'));
    await P.ctl('kill');
    await restartApp();
    await until('offline note', () => js(`return !!document.querySelector('[data-offline-history]')`), 15000);
    await selectBuffer('core.after_upgrade');
    await until('stored line shown offline', async () => (await text('.timeline .message')).includes('kept on this computer'));
    await shot('13b-offline-history');
    await P.ctl('restart');
    await until('connected again', async () => (await statusText()).startsWith('Connected'), 40000);
    if (await js(`return !!document.querySelector('[data-offline-history]')`)) throw new Error('offline note after the sync');
    // WeeChat no longer has it (the buffer was made before the restart, as again now);
    // search still finds it.
    await P.ctl('command /buffer add after_upgrade');
    await until('buffer back', () => js(`return !!${sidebarItem('core.after_upgrade')}`));
    await selectBuffer('core.after_upgrade');
    await until('after_upgrade selected', async () => (await bufferTitle()) === 'after_upgrade');
    await click('header [data-search]');
    await until('search panel', () => js(`return !!document.querySelector('[data-search-panel] [data-search-input]')`));
    await type('[data-search-panel] [data-search-input]', 'kept on this computer');
    await until('found in the history', () => js(`return document.querySelectorAll('[data-search-panel] [data-search-hit]').length === 1`));
    await click('header [data-search]');
    // Delete, after a confirmation.
    await openSettings();
    await clickText('.dialog.settings nav button', 'Connection');
    // Off first: what is stored stays until deleted.
    await click('[data-setting="history"] input');
    await until('history off', () => settings().profiles.every((p) => !p.history));
    if (stored('%kept on this computer%') !== 1) throw new Error('turning the history off deleted it');
    await clickText('[data-delete-history] .btn', 'Delete history');
    await until('confirmation', () => js(`return !!document.querySelector('[role=alertdialog]')`));
    await clickText('[role=alertdialog] .btn', 'Delete history');
    await until('deleted', async () => (await text('[data-delete-history] small'))[0] === 'Deleted.');
    if (stored('%') !== 0) throw new Error(`${stored('%')} lines left after Delete history`);
    await closeSettings();
  });

  await step('settings export and import: no secrets; connections added, kept or replaced; risky SSH options accepted first (G22)', async () => {
    // The native file dialog is outside the web view: the path it would return is queued
    // for the UI's file chooser (lib/dialogs.ts). Export and import themselves run for real.
    const answer = (path) => js(`(window.__bletherDialogAnswers ??= []).push(arguments[0])`, path);
    const invoke = (cmd, args) => js(`return window.__TAURI_INTERNALS__.invoke(arguments[0], arguments[1])`, cmd, args);
    const EXPORT = `${config}-export.json`;
    const EDITED = `${config}-edited.json`;
    const runImport = async (path, replace) => {
      await answer(path);
      await click('[data-import-settings]');
      await until('import choices', () => js(`return !!document.querySelector('[data-import] [data-import-run]')`));
      for (const name of replace) await click(`[data-import-profile="${name}"] input`);
      await click('[data-import-run]');
      await until('imported', () => js(`return !document.querySelector('[data-import]')`));
      const note = (await text('[data-settings-transfer] small'))[0] ?? '';
      if (!note.startsWith('Imported')) throw new Error(`import: ${note}`);
    };
    await openSettings();
    await clickText('.dialog.settings nav button', 'Connection');
    await answer(EXPORT);
    await click('[data-export-settings]');
    await until('exported', () => existsSync(EXPORT));
    if ((statSync(EXPORT).mode & 0o777) !== 0o600) throw new Error(`export mode ${(statSync(EXPORT).mode & 0o777).toString(8)}`);
    const exported = readFileSync(EXPORT, 'utf8');
    for (const [key, secret] of Object.entries(secrets())) if (exported.includes(secret)) throw new Error(`${key} is in the export`);
    const file = JSON.parse(exported);
    if (!file.profiles.some((p) => p.name === profileName)) throw new Error('the connection is not in the export');
    // The same file with another connection, and this one renamed.
    const id = file.profiles[0].id;
    file.profiles.push({ ...file.profiles[0], id: 'imported-e2e', name: 'Imported e2e' });
    file.profiles[0].name = 'Renamed in the file';
    writeFileSync(EDITED, JSON.stringify(file));
    await shot('13c-settings-transfer');
    await runImport(EDITED, []);
    if (!settings().profiles.some((p) => p.id === 'imported-e2e')) throw new Error('the new connection was not added');
    if (settings().profiles.find((p) => p.id === id).name !== profileName) throw new Error('an existing connection was replaced without asking');
    // Deleted, then imported again: back; this time replacing the existing one too.
    await invoke('delete_profile', { id: 'imported-e2e' });
    await runImport(EDITED, ['Renamed in the file']);
    await until('back', () => settings().profiles.some((p) => p.id === 'imported-e2e'));
    if (settings().profiles.find((p) => p.id === id).name !== 'Renamed in the file') throw new Error('not replaced');
    // As before.
    await runImport(EXPORT, [profileName]);
    await invoke('delete_profile', { id: 'imported-e2e' });
    await until('restored', () => !settings().profiles.some((p) => p.id === 'imported-e2e') && settings().profiles.find((p) => p.id === id).name === profileName);
    // An SSH connection whose options run a command: shown with them, and left out unless
    // they are accepted. Importing never runs them.
    const SSH = `${config}-ssh.json`;
    const ran = `${config}-proxycommand-ran`;
    const option = `ProxyCommand=touch ${ran}`;
    const target = { type: 'ssh', destination: 'nobody@127.0.0.1', port: 1, remote_socket: null, remote_port: 9001, options: ['IdentityFile=~/.ssh/none', option] };
    writeFileSync(SSH, JSON.stringify({ ...file, profiles: [{ ...file.profiles[0], id: 'risky-e2e', name: 'Risky e2e', target }] }));
    const importSsh = async (accept) => {
      await answer(SSH);
      await click('[data-import-settings]');
      await until('its SSH options shown', () =>
        js(`return [...document.querySelectorAll('[data-import-risky="Risky e2e"] code')].map(c => c.textContent).join('|') === arguments[0]`, option),
      );
      if (accept) await click('[data-import-risky="Risky e2e"] input');
      await click('[data-import-run]');
      await until('imported', () => js(`return !document.querySelector('[data-import]')`));
      return (await text('[data-settings-transfer] small'))[0] ?? '';
    };
    const note = await importSsh(false);
    if (!note.includes('left out')) throw new Error(`import note: ${note}`);
    if (settings().profiles.some((p) => p.id === 'risky-e2e')) throw new Error('imported without accepting its SSH options');
    await importSsh(true);
    await until('imported once accepted', () => settings().profiles.find((p) => p.id === 'risky-e2e')?.target.options?.includes(option));
    if (existsSync(ran)) throw new Error('the ProxyCommand ran on import');
    await invoke('delete_profile', { id: 'risky-e2e' });
    await closeSettings();
  });

  await step('connect on launch off: starts on the connection screen without connecting (F3)', async () => {
    await setPref('connect_on_launch', false, SETTINGS);
    await restartApp();
    await until('connection screen', () => js(`return !!document.querySelector('.profiles')`));
    await sleep(2000);
    if (await js(`return !!document.querySelector('.sidebar')`)) throw new Error('connected on launch');
    if (await js(`return !!document.querySelector('.progress, .problem')`)) throw new Error('a connection was attempted');
    await clickText('.profiles li .btn', 'Connect');
    await connectedTo(profileName);
    await setPref('connect_on_launch', true, SETTINGS);
  });

  await step('remember password off: never stored, asked for when connecting and on launch (F3)', async () => {
    const id = settings().profiles.find((p) => p.name === profileName).id;
    if (!secrets()[`${id}:password`]) throw new Error('expected a stored password before');
    await click('.sidebar .profile');
    await until('profiles', () => js(`return !!document.querySelector('.profiles')`));
    await clickText('.profiles li .btn', 'Disconnect');
    await until('disconnected', async () => !(await statusText()).startsWith('Connected'));
    await js(`const li = [...document.querySelectorAll('.profiles li')].find(l => l.querySelector('strong').textContent === arguments[0]);
      li.querySelector('button[title="Edit"]').click();`, profileName);
    await until('edit form', () => js(`return !!document.querySelector('.form')`));
    await click('[data-setting="remember_password"]');
    await click('.form button.primary');
    await until('password asked', async () => (await problemTitle()).includes('Relay password'));
    if (secrets()[`${id}:password`]) throw new Error('password still stored');
    if (settings().profiles.find((p) => p.id === id).remember_password !== false) throw new Error('remember_password not saved');
    await shot('19-password-asked');
    await type('.password-ask input', P.password);
    await click('.password-ask button');
    await connectedTo(profileName);
    await restartApp();
    await until('asked on launch', async () => (await problemTitle()).includes('Relay password'));
    await type('.password-ask input', P.password);
    await click('.password-ask button');
    await connectedTo(profileName);
    if (secrets()[`${id}:password`]) throw new Error('typed password was stored');
  });

  const S = await serveWeechat(['--socks']);
  servers.push(S);

  await step('a connection through a SOCKS5 proxy; a proxy that cannot be read is refused in the form (G23)', async () => {
    await openNewConnection();
    await type('input[placeholder="https://chat.example.org:9001"]', S.url);
    await type('[data-proxy]', 'socks4://127.0.0.1:1080');
    await type(passwordInput, S.password);
    await click('.form button.primary');
    await until('form error', async () => (await text('.form .error'))[0]?.includes('socks5h://'));
    await js(`const i = document.querySelector('[data-proxy]'); i.value = ''; i.dispatchEvent(new Event('input'));`);
    await type('[data-proxy]', S.socks);
    await click('.form button.primary');
    await connectedTo(new URL(S.url).host);
    await S.ctl('command /buffer add via_socks');
    await until('live through the proxy', () => js(`return !!${sidebarItem('core.via_socks')}`));
    const saved = settings().profiles.find((p) => p.target.url === S.url);
    if (saved?.target.proxy !== S.socks) throw new Error(`proxy not saved: ${JSON.stringify(saved?.target)}`);
  });

  const R = await serveWeechat(['--proxy', '/weechat']);
  servers.push(R);

  await step('relay behind nginx under a URL path (F1)', async () => {
    await openNewConnection();
    await type('input[placeholder="https://chat.example.org:9001"]', R.proxy.url);
    await type(passwordInput, R.password);
    await click('.form button.primary');
    await connectedTo(new URL(R.proxy.url).host);
    await until('core buffer', () => js(`return !!${sidebarItem('core.weechat')}`));
    await R.ctl('command /buffer add via_nginx');
    await until('live through the proxy', () => js(`return !!${sidebarItem('core.via_nginx')}`));
    const saved = settings().profiles.find((p) => p.target.url === R.proxy.url);
    if (!saved) throw new Error(`profile URL not saved as typed: ${JSON.stringify(settings().profiles.map((p) => p.target))}`);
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
    await type('.totp input', await freshTotp(TOTP_SECRET));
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
    // Blether makes the code: not just before it changes.
    await freshTotp(TOTP_SECRET);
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
    // One socket per connection, named after the profile.
    const dir = join(process.env.XDG_RUNTIME_DIR, 'blether');
    const prefix = `tunnel-${p.id.replace(/[^A-Za-z0-9-]/g, '_')}-`;
    if (!readdirSync(dir).some((f) => f.startsWith(prefix) && f.endsWith('.sock'))) throw new Error(`no ${prefix}*.sock in ${dir}`);
    await shot('16-ssh-connected');
  });

  const SSH_PASSPHRASE = 'correct horse battery';
  const E = await serveWeechat(['--ssh-passphrase', SSH_PASSPHRASE]);
  servers.push(E);
  const sshName = 'Encrypted SSH';
  const sshPrompt = () => js(`return document.querySelector('[data-ssh-prompt]')?.dataset.sshPrompt ?? null`);
  const profileButton = (label) =>
    js(
      `const li = [...document.querySelectorAll('.profiles li')].find(l => l.querySelector('strong').textContent === arguments[0]);
       const b = [...li.querySelectorAll('button')].find(b => b.textContent.trim() === arguments[1] || b.title === arguments[1]);
       if (!b) return false; b.click(); return true;`,
      sshName,
      label,
    );

  await step('SSH key passphrase is asked for in a pop-up; saving warns and stores it once it works', async () => {
    await openNewConnection();
    await chooseKind('Over SSH');
    await type('input[placeholder="me@server or a Host from ~/.ssh/config"]', E.sshd.destination);
    await type('input[placeholder="22"]', String(E.sshd.port));
    await type('.grid2 input[placeholder="/run/user/1000/weechat/relay-api.sock"]', E.socket);
    await type('input[placeholder="IdentityFile=~/.ssh/irc, ProxyJump=bastion"]', E.sshd.options.join(', '));
    await type(passwordInput, E.password);
    await type(`.form input[placeholder="${E.sshd.destination}"]`, sshName);
    await click('.form button.primary');
    await until('passphrase pop-up', async () => (await sshPrompt()) === 'passphrase');
    await shot('17-ssh-passphrase');
    await type('[data-ssh-prompt] input[type="password"]', 'wrong');
    await click('[data-ssh-prompt] button.primary');
    await until('asked again after a wrong passphrase', () => js(`return !!document.querySelector('[data-ssh-retry]')`));
    if (await js(`return !!document.querySelector('[data-ssh-warning]')`)) throw new Error('warning shown before Save is ticked');
    await click('[data-ssh-save]');
    // BLETHER_SECRETS=file: the warning must say it goes to a plain file.
    await until('save warning', () => js(`return !!document.querySelector('[data-ssh-warning] [data-ssh-file-storage]')`));
    await shot('18-ssh-passphrase-save-warning');
    await type('[data-ssh-prompt] input[type="password"]', SSH_PASSPHRASE);
    await click('[data-ssh-prompt] button.primary');
    await connectedTo(sshName);
    if (await sshPrompt()) throw new Error('pop-up still open');
    const p = settings().profiles.find((p) => p.name === sshName);
    await until('has_ssh_secret saved', () => settings().profiles.find((x) => x.id === p.id)?.has_ssh_secret === true);
    if (secrets()[`${p.id}:ssh-passphrase`] !== SSH_PASSPHRASE) throw new Error(`secrets ${JSON.stringify(Object.keys(secrets()))}`);
  });

  await step('a saved SSH passphrase connects without asking; Forget removes it', async () => {
    await click('.sidebar .profile');
    await until('connection manager', () => js(`return !!document.querySelector('.profiles')`));
    await until('disconnect', () => profileButton('Disconnect'));
    await until('connect', () => profileButton('Connect'));
    await connectedTo(sshName);
    if (await sshPrompt()) throw new Error('asked although the passphrase is saved');

    await click('.sidebar .profile');
    await until('edit', () => profileButton('Edit'));
    await until('saved SSH login shown', () => js(`return !!document.querySelector('[data-ssh-saved]')`));
    await click('[data-ssh-forget]');
    await shot('19-ssh-forget');
    await click('.form button.primary');
    await until('asked again after Forget', async () => (await sshPrompt()) === 'passphrase');
    const p = settings().profiles.find((p) => p.name === sshName);
    if (p.has_ssh_secret || secrets()[`${p.id}:ssh-passphrase`]) throw new Error('not forgotten');
    await click('[data-ssh-prompt] button.btn:not(.primary)');
    await until('cancelled', async () => (await text('.problem .mono'))[0] === 'SSH login cancelled');
    await sleep(2000);
    if (await sshPrompt()) throw new Error('asked again after Cancel');
  });

  await plasmaStep('closing asks once; "keep running" hides to the tray, a left click on it brings the window back', async () => {
    const win = (cmd) => js(`return window.__TAURI_INTERNALS__.invoke('plugin:window|' + arguments[0], { label: 'main' })`, cmd);
    const tray = await until('tray item on D-Bus', () => trayItem(), 10000);
    // Left click activates (ItemIsMenu false); right click opens the exported menu.
    if (tray.json('ItemIsMenu') !== false) throw new Error(`ItemIsMenu ${tray.prop('ItemIsMenu')}`);
    if (!/^\/./.test(tray.json('Menu'))) throw new Error(`Menu ${tray.prop('Menu')}`);

    await win('close');
    await until('close dialog', () => js(`return !!document.querySelector('[data-close-ask]')`));
    if (!(await win('is_visible'))) throw new Error('hidden before answering');
    await shot('20-close-ask');
    await click('[data-close-keep]');
    await until('hidden to the tray', async () => (await win('is_visible')) === false);
    const { prefs } = settings();
    if (!prefs.close_to_tray || !prefs.close_to_tray_asked) throw new Error(`prefs ${prefs.close_to_tray} ${prefs.close_to_tray_asked}`);

    tray.activate();
    await until('shown by a left click', async () => (await win('is_visible')) === true);
    await win('close');
    await until('hidden again, without asking', async () => (await win('is_visible')) === false);
    if (await js(`return !!document.querySelector('[data-close-ask]')`)) throw new Error('asked twice');
    tray.activate();
    await until('shown again', async () => (await win('is_visible')) === true);
  });

  await step('start at login: the toggles write and remove the autostart entry; started with --tray the window waits in the tray (G25)', async () => {
    const win = (cmd) => js(`return window.__TAURI_INTERNALS__.invoke('plugin:window|' + arguments[0], { label: 'main' })`, cmd);
    const entry = join(config, 'autostart/blether.desktop');
    const exec = () => (existsSync(entry) ? readFileSync(entry, 'utf8').match(/^Exec=(.*)$/m)?.[1] : null);
    const row = (key) => `.dialog.settings [data-setting="${key}"] input[type=checkbox]`;
    const toggle = async (key) => {
      await js(`document.querySelector(arguments[0]).scrollIntoView({ block: 'center' })`, row(key));
      await click(row(key));
    };
    const connectionSection = async () => {
      await openSettings();
      await click('.dialog.settings nav [data-section-link="Connection"]');
      await until('autostart row', () => js(`return !!document.querySelector(arguments[0])`, row('autostart')));
    };

    // Left on the connection screen (SSH login cancelled): connect to a profile that keeps its
    // password, so the sidebar (and Settings) is there and a start with --tray connects.
    await closeConnections();
    await until('Local socket: Connect', () =>
      js(
        `const li = [...document.querySelectorAll('.profiles li')].find(l => l.querySelector('strong').textContent === 'Local socket');
         const b = li && [...li.querySelectorAll('button')].find(b => b.textContent.trim() === 'Connect');
         if (!b) return false; b.click(); return true;`,
      ),
    );
    await connectedTo('Local socket');

    await connectionSection();
    if (await js(`return !!document.querySelector(arguments[0])`, row('autostart_tray'))) throw new Error('tray row shown while off');
    await toggle('autostart');
    // In the tray by default; the program is the one running (a build: Kind::Dev).
    const expected = process.env.BLETHER_APP ? null : `${APP} --tray`;
    await until('entry written', () => (expected ? exec() === expected : / --tray$/.test(exec() ?? '')));
    await until('tray row', () => js(`return document.querySelector(arguments[0])?.checked === true`, row('autostart_tray')));
    await toggle('autostart_tray');
    await until('--tray gone', () => exec() !== null && !exec().includes('--tray'));
    await toggle('autostart_tray');
    await until('--tray back', () => / --tray$/.test(exec() ?? ''));
    await closeSettings();

    // As at login: hidden, in the tray, connected.
    await restartApp(undefined, ['--tray']);
    if ((await win('is_visible')) !== false) throw new Error('window shown when started with --tray');
    if (PLASMA) await until('tray item on D-Bus', () => trayItem(), 10000);
    await until('connected while hidden', async () => (await statusText()).startsWith('Connected'), 20000);
    // Starting Blether again (from the menu) shows the running one.
    const again = spawn(APP, [], { env: appEnv(), stdio: 'ignore' });
    await until('shown by a second start', async () => (await win('is_visible')) === true);
    again.kill();

    // Removed by the desktop's own settings: shown as off.
    sh('rm', [entry]);
    await connectionSection();
    if (await js(`return document.querySelector(arguments[0]).checked`, row('autostart'))) throw new Error('on after the entry was removed');
    await toggle('autostart');
    await until('entry written again', () => exec() !== null);
    await toggle('autostart');
    await until('entry removed', () => !existsSync(entry));
    await closeSettings();
  });

  const SECURE_PASSPHRASE = 'a secure e2e passphrase';
  const L = await serveWeechat();
  servers.push(L);
  await L.ctl(`lock ${SECURE_PASSPHRASE}`);
  const lockedName = 'Locked WeeChat';
  const securePrompt = () => js(`return !!document.querySelector('[data-secure-prompt]')`);
  const decrypted = async () =>
    (await L.get('/api/buffers/core.weechat/lines?lines=-100&colors=strip')).some((l) => l.message === 'Encrypted data has been successfully decrypted');
  const lockedProfile = () => settings().profiles.find((p) => p.name === lockedName);

  await step("WeeChat's encrypted /secure data: the passphrase is asked for, refused when wrong, remembered when asked", async () => {
    await openNewConnection();
    await chooseKind('Local socket');
    await type('input[placeholder="/run/user/1000/weechat/relay-api.sock"]', L.socket);
    await type(passwordInput, L.password);
    await js(
      `const f = [...document.querySelectorAll('.form label.field')].find(l => l.querySelector('span')?.textContent.trim() === 'Name');
       const i = f.querySelector('input'); i.value = arguments[0]; i.dispatchEvent(new Event('input', { bubbles: true }));`,
      lockedName,
    );
    await click('.form button.primary');
    await connectedTo(lockedName);
    await until('the pop-up', securePrompt);
    await shot('21-secure-prompt');
    await type('[data-secure-passphrase]', 'wrong');
    await click('[data-secure-decrypt]');
    await until('refused', () => js(`return !!document.querySelector('[data-secure-error]')`));
    if (!(await securePrompt())) throw new Error('closed after a wrong passphrase');
    await js(`const i = document.querySelector('[data-secure-passphrase]'); i.value = ''; i.dispatchEvent(new Event('input', { bubbles: true }));`);
    await type('[data-secure-passphrase]', SECURE_PASSPHRASE);
    await click('[data-secure-save]');
    await click('[data-secure-decrypt]');
    await until('the pop-up closed', async () => !(await securePrompt()));
    if (!(await decrypted())) throw new Error('WeeChat did not decrypt');
    const id = lockedProfile().id;
    await until('has_secure_passphrase saved', () => lockedProfile()?.has_secure_passphrase === true);
    if (secrets()[`${id}:weechat-passphrase`] !== SECURE_PASSPHRASE) throw new Error(`secrets ${JSON.stringify(Object.keys(secrets()))}`);
  });

  await step('a restarted WeeChat is decrypted with the saved passphrase, without asking; Forget removes it', async () => {
    await L.ctl('restart');
    await until('decrypted again', decrypted, 30000);
    await sleep(1000);
    if (await securePrompt()) throw new Error('asked although the passphrase is saved');
    await click('.sidebar .profile');
    await until('edit', () =>
      js(
        `const li = [...document.querySelectorAll('.profiles li')].find(l => l.querySelector('strong').textContent === arguments[0]);
         const b = li && [...li.querySelectorAll('button')].find(b => b.textContent.trim() === 'Edit' || b.title === 'Edit');
         if (!b) return false; b.click(); return true;`,
        lockedName,
      ),
    );
    await until('saved passphrase shown', () => js(`return !!document.querySelector('[data-secure-saved]')`));
    await click('[data-secure-forget]');
    await until('forgotten', () => !lockedProfile().has_secure_passphrase && !secrets()[`${lockedProfile().id}:weechat-passphrase`]);
    if (await js(`return !!document.querySelector('[data-secure-saved]')`)) throw new Error('still shown as saved');
  });


  const Q1 = await serveWeechat(['--script', 'lines.py']);
  const Q2 = await serveWeechat();
  servers.push(Q1, Q2);
  await Q1.ctl('command /buffer add one');
  await Q2.ctl('command /buffer add two');
  const host1 = new URL(Q1.url).host;
  const host2 = new URL(Q2.url).host;
  const idOf = (name) => settings().profiles.find((p) => p.name === name)?.id;
  const connHead = (name) => `.sidebar .conn-head[data-connection=${JSON.stringify(name)}]`;
  /** Whether a buffer is listed in a connection's section of the sidebar. */
  const listedIn = (name, buffer) =>
    js(`return !!document.querySelector(arguments[0])`, `.sidebar section[data-group^=${JSON.stringify(`${idOf(name)}:`)}] .item[title=${JSON.stringify(buffer)}]`);
  const bothConnected = () => js(`return document.querySelectorAll('.sidebar .conn-head .dot.connected').length === 2`);

  await step('two WeeChats at once: each in its own section, by name; the header counts them', async () => {
    await openNewConnection();
    await type('input[placeholder="https://chat.example.org:9001"]', Q1.url);
    await type(passwordInput, Q1.password);
    await click('.form button.primary');
    await connectedTo(host1);
    await openNewConnection({ keep: true });
    await type('input[placeholder="https://chat.example.org:9001"]', Q2.url);
    await type(passwordInput, Q2.password);
    await click('.form button.primary');
    await until('both connected', bothConnected, 20000);
    const header = (await text('.sidebar .meta strong'))[0];
    if (header !== '2 connections') throw new Error(`header: ${header}`);
    await until('core.one under the first', () => listedIn(host1, 'core.one'));
    await until('core.two under the second', () => listedIn(host2, 'core.two'));
    if (await listedIn(host1, 'core.two')) throw new Error("the second WeeChat's buffer is listed under the first");
    // Each WeeChat has a core buffer: both are listed, one per section.
    const cores = await js(`return document.querySelectorAll('.sidebar .item[title="core.weechat"]').length`);
    if (cores !== 2) throw new Error(`core.weechat listed ${cores} times`);
    if (JSON.stringify(settings().open_profiles) !== JSON.stringify([idOf(host1), idOf(host2)])) throw new Error(`open: ${settings().open_profiles}`);
    await shot('40-two-connections');
  });

  await step('a message goes to the WeeChat of its buffer; unread lines count in their own section', async () => {
    await selectBuffer('core.two');
    await until('two selected', async () => (await bufferTitle()) === 'two');
    // /print runs in the buffer it is typed in: the line shows which WeeChat got it.
    await send('/print hello from the second');
    await until('in the second WeeChat', async () => (await Q2.get('/api/buffers/core.two/lines?lines=-5')).some((l) => l.message?.includes('hello from the second')));
    if ((await Q1.get('/api/buffers/core.weechat/lines?lines=-20')).some((l) => l.message?.includes('hello from the second'))) throw new Error('sent to the first');
    await Q1.ctl('command /tk_print core.one notify_highlight,nick_carol carol blether: news from the first');
    await until('unread badge on core.one', async () => (await badgeOf('core.one')) === '1');
    // The bars show the connection of the buffer shown.
    await selectBuffer('core.one');
    await until('one selected', async () => (await bufferTitle()) === 'one');
    await until('read', async () => (await badgeOf('core.one')) === null);
  });

  await step("a channel link in the pane beside opens that pane's WeeChat's channel, not the other's", async () => {
    const ERGO = await serveErgo();
    if (!ERGO) throw new Error('no IRC server (podman and the ergo image are needed)');
    servers.push(ERGO);
    // Both WeeChats on the same network, in the same channels.
    for (const [Q, nick] of [[Q1, 'one'], [Q2, 'two']]) {
      await Q.ctl(`command /server add ergo 127.0.0.1/${ERGO.port} -notls -nicks=${nick} -autojoin=#shared,#common`);
      await Q.ctl('command /connect ergo');
    }
    await until('#common in both', async () => (await listedIn(host1, 'irc.ergo.#common')) && (await listedIn(host2, 'irc.ergo.#common')), 30000);
    await until("#shared in the second's", () => listedIn(host2, 'irc.ergo.#shared'));
    const [w, h] = await js('return [outerWidth, outerHeight]');
    await windowSize(1500, 900);
    // The first WeeChat's buffer typed in, the second's #shared beside it.
    await selectBuffer('core.one');
    await until('one selected', async () => (await bufferTitle()) === 'one');
    const item = (name, buffer) => `.sidebar section[data-group^=${JSON.stringify(`${idOf(name)}:`)}] .item[title=${JSON.stringify(buffer)}]`;
    await js(`document.querySelector(arguments[0]).dispatchEvent(new MouseEvent('click', { bubbles: true, cancelable: true, ctrlKey: true }))`, item(host2, 'irc.ergo.#shared'));
    await until('#shared beside', () => js(`return document.querySelector('[data-split] [data-pane="beside"]')?.dataset.buffer === 'irc.ergo.#shared'`));
    await Q2.ctl('command /print -buffer irc.ergo.#shared over in #common');
    const link = `[data-split] [data-pane="beside"] .timeline a.channel[href="##common"]`;
    await until('the channel link', () => js(`return !!document.querySelector(arguments[0])`, link));
    // A click alone (a mouse press would first make the pane the one typed in): the link
    // goes by the connection of its own buffer, not of the pane typed in.
    await js(`document.querySelector(arguments[0]).dispatchEvent(new MouseEvent('click', { bubbles: true, cancelable: true }))`, link);
    await until("the second's #common shown", () => js(`return !!document.querySelector(arguments[0] + '.active')`, item(host2, 'irc.ergo.#common')));
    if (await js(`return !!document.querySelector(arguments[0] + '.active')`, item(host1, 'irc.ergo.#common'))) throw new Error("the first WeeChat's #common opened");
    for (const Q of [Q1, Q2]) await Q.ctl('command /disconnect ergo');
    await windowSize(w, h);
  });

  await step('disconnecting one keeps the other; launch connects again the ones left open', async () => {
    await click(`${connHead(host1)} .conn-name`);
    await click('[data-menu-item="disconnect"]');
    await until('one connection left', async () => (await text('.sidebar .meta strong'))[0] === host2);
    if (await js(`return !!document.querySelector('.sidebar .conn-head')`)) throw new Error('sections shown for one connection');
    if (await isListed('core.one')) throw new Error("the closed connection's buffers are still listed");
    if (!(await isListed('core.two'))) throw new Error("the other connection's buffers went");
    if (JSON.stringify(settings().open_profiles) !== JSON.stringify([idOf(host2)])) throw new Error(`open: ${settings().open_profiles}`);
    await restartApp();
    await connectedTo(host2);
    if (await isListed('core.one')) throw new Error('connected again to the one closed');
    // Connected again beside it from the connection screen; both come back on launch.
    await click('.sidebar .profile');
    await until('row Connect', () =>
      js(
        `const li = [...document.querySelectorAll('.profiles li')].find(l => l.querySelector('strong').textContent === arguments[0]);
         const b = li?.querySelector('[data-connect]'); if (!b) return false; b.click(); return true;`,
        host1,
      ),
    );
    await until('both connected', bothConnected, 20000);
    await restartApp();
    await until('both connected on launch', bothConnected, 20000);
    await until('both sections listed', async () => (await listedIn(host1, 'core.one')) && (await listedIn(host2, 'core.two')));
  });

  await step('a connection that fails is shown in its section without hiding the other', async () => {
    await Q1.ctl('restart');
    await until('the first reconnecting', () => js(`return !!document.querySelector(arguments[0])`, `${connHead(host1)} .dot.reconnecting, ${connHead(host1)} .dot.connecting`), 20000);
    if (!(await isListed('core.two'))) throw new Error("the other connection's buffers went");
    await until('the first back', bothConnected, 30000);
  });

  console.log(`\n${passedSummary()}`);
  await stopApp();
} catch (e) {
  reportFailure(e);
  console.log(`\n${passedSummary()}, 1 failed`);
  await stopApp();
  process.exitCode = 1;
} finally {
  for (const m of monitors) m.kill();
  await Promise.all(servers.map((s) => s.stop()));
}
