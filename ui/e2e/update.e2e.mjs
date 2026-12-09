// Self-update of a Blether installed by scripts/install.sh: an old build, installed into a
// temporary prefix, checks a local server (Settings → About → Check now), refuses a tampered
// archive, follows the Main channel, installs the new build and restarts into it.
//
// Both builds are signed with a throwaway key (never ~/.tauri/blether.key) and built into
// target/update-e2e, so target/release is left alone; they are reused while the key stays.
//
//   node ui/e2e/update.e2e.mjs [screenshot-dir]
//   BLETHER_UPDATE_APPIMAGE=1 node ui/e2e/update.e2e.mjs     # also bundles and updates an AppImage
import { execFileSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { cpSync, existsSync, mkdirSync, mkdtempSync, readFileSync, readlinkSync, readdirSync, rmSync, writeFileSync } from 'node:fs';
import { createServer } from 'node:http';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';

process.env.BLETHER_E2E_BUS = 'private';
const ROOT = resolve(import.meta.dirname, '../..');
const CACHE = join(ROOT, 'target/update-e2e');
const OLD = '0.0.1';
const NEW = '0.0.2';
const run = (cmd, args, opts = {}) => String(execFileSync(cmd, args, { stdio: ['ignore', 'pipe', 'inherit'], cwd: ROOT, ...opts }) ?? '');
const hash = (path) => createHash('sha256').update(readFileSync(path)).digest('hex');

// The throwaway signing key and the two builds.
mkdirSync(CACHE, { recursive: true });
const KEY = join(CACHE, 'key');
if (!existsSync(KEY)) run('cargo', ['tauri', 'signer', 'generate', '--ci', '-p', '', '-w', KEY]);
const PUB = readFileSync(`${KEY}.pub`, 'utf8').trim();
// BLETHER_UPDATE_APPIMAGE=1: also bundle each as a signed AppImage (slower) and update that.
const WITH_APPIMAGE = !!process.env.BLETHER_UPDATE_APPIMAGE;
function build(version) {
  const dir = join(CACHE, version);
  const config = JSON.stringify({
    version,
    bundle: { createUpdaterArtifacts: WITH_APPIMAGE },
    plugins: { updater: { pubkey: PUB, dangerousInsecureTransportProtocol: true, endpoints: ['http://127.0.0.1:9/unused'] } },
  });
  if (existsSync(join(dir, 'blether')) && readFileSync(join(dir, 'config.json'), 'utf8') === config) return dir;
  console.log(`building ${version} (target/update-e2e) …`);
  const env = { ...process.env, CARGO_TARGET_DIR: join(CACHE, 'target') };
  if (WITH_APPIMAGE) {
    // NO_STRIP: linuxdeploy's strip cannot read newer ELF sections on some distributions.
    Object.assign(env, { NO_STRIP: 'true', TAURI_SIGNING_PRIVATE_KEY: readFileSync(KEY, 'utf8').trim(), TAURI_SIGNING_PRIVATE_KEY_PASSWORD: '' });
    run('cargo', ['tauri', 'build', '--bundles', 'appimage', '--config', config], { env, stdio: 'inherit' });
  } else {
    run('cargo', ['tauri', 'build', '--no-bundle', '--config', config], { env, stdio: 'inherit' });
  }
  mkdirSync(dir, { recursive: true });
  cpSync(join(CACHE, 'target/release/blether'), join(dir, 'blether'));
  if (WITH_APPIMAGE) {
    const out = join(CACHE, 'target/release/bundle/appimage');
    const image = readdirSync(out).find((f) => f.endsWith(`_${version}_amd64.AppImage`));
    cpSync(join(out, image), join(dir, 'Blether.AppImage'));
    cpSync(join(out, `${image}.sig`), join(dir, 'Blether.AppImage.sig'));
  }
  writeFileSync(join(dir, 'config.json'), config);
  return dir;
}
const oldBuild = build(OLD);
const newBuild = build(NEW);
const oldBinary = join(oldBuild, 'blether');
const newBinary = join(newBuild, 'blether');

const work = mkdtempSync(join(tmpdir(), 'blether-update-'));
const tarball = (binary, version, dir) => {
  mkdirSync(dir, { recursive: true });
  run(join(ROOT, 'scripts/make-tarball.sh'), [binary, dir], { env: { ...process.env, BLETHER_VERSION: version } });
  return join(dir, 'blether-x86_64.tar.gz');
};
const oldTar = tarball(oldBinary, OLD, join(work, 'old'));
const newTar = tarball(newBinary, NEW, join(work, 'new'));
run('cargo', ['tauri', 'signer', 'sign', '-f', KEY, '-p', '', newTar]);
const signature = readFileSync(`${newTar}.sig`, 'utf8');
const good = readFileSync(newTar);
const tampered = Buffer.from(good);
tampered[tampered.length - 100] ^= 0xff;

// The update server: latest.json per channel, and the archive (good or tampered).
const requests = [];
let served = good;
const server = createServer((req, res) => {
  requests.push(req.url);
  const port = server.address().port;
  if (/^\/(releases|main)\/latest\.json$/.test(req.url)) {
    res.setHeader('content-type', 'application/json');
    const platforms = { 'linux-x86_64-tarball': { url: `http://127.0.0.1:${port}/blether-x86_64.tar.gz`, signature } };
    if (WITH_APPIMAGE)
      platforms['linux-x86_64'] = { url: `http://127.0.0.1:${port}/Blether.AppImage`, signature: readFileSync(join(newBuild, 'Blether.AppImage.sig'), 'utf8') };
    res.end(JSON.stringify({ version: NEW, platforms }));
  } else if (req.url === '/blether-x86_64.tar.gz') {
    res.end(served);
  } else if (WITH_APPIMAGE && req.url === '/Blether.AppImage') {
    res.end(readFileSync(join(newBuild, 'Blether.AppImage')));
  } else {
    res.statusCode = 404;
    res.end();
  }
});
await new Promise((r) => server.listen(0, '127.0.0.1', r));
const PORT = server.address().port;

// The old build, installed as a user would (but into a temporary prefix).
const PREFIX = join(work, 'prefix');
const LIB = join(PREFIX, 'lib/blether');
run('sh', [join(ROOT, 'scripts/install.sh'), '--file', oldTar, '--prefix', PREFIX, '--channel', 'releases']);
process.env.BLETHER_APP = join(LIB, 'blether');
const CONFIG = join(work, 'config');
mkdirSync(join(CONFIG, 'blether'), { recursive: true });
// No background check meanwhile: "Check now" decides when.
writeFileSync(join(CONFIG, 'blether/settings.json'), JSON.stringify({ version: 1, prefs: { update_automatically: false } }));
const settings = () => JSON.parse(readFileSync(join(CONFIG, 'blether/settings.json'), 'utf8'));

const { click, clickText, js, passedCount, reportFailure, setApp, setShotsDir, shot, startApp, step, stopApp, text, until } = await import('./lib.mjs');
setShotsDir(process.argv[2] ?? join(tmpdir(), 'blether-e2e-update'));
const ENV = { XDG_CONFIG_HOME: CONFIG, BLETHER_SECRETS: 'file', BLETHER_UPDATE_URL: `http://127.0.0.1:${PORT}/{channel}/latest.json` };

async function about() {
  if (!(await js(`return !!document.querySelector('.dialog.settings')`)))
    await js(`window.dispatchEvent(new KeyboardEvent('keydown', { key: ',', ctrlKey: true, bubbles: true }))`);
  await until('settings', () => js(`return !!document.querySelector('.dialog.settings')`));
  await click('.dialog.settings nav [data-section-link="About"]');
  await until('About', () => js(`return !!document.querySelector('.dialog.settings [data-about-version]')`));
}
const result = () => js(`return document.querySelector('[data-update-result]')?.textContent.trim() ?? null`);
async function checkNow() {
  await click('.dialog.settings [data-update-check]');
  await until('check done', async () => (await js(`return document.querySelector('[data-update-check]').disabled`)) === false && (await result()) !== null, 60000);
  return result();
}

try {
  await startApp(ENV);

  await step('About shows the version, the install script and its channel', async () => {
    await about();
    const [version] = await text('.dialog.settings [data-about-version]');
    if (!version.includes(`Blether ${OLD}`) || !version.includes(`Installed in ${PREFIX} by the install script`)) throw new Error(`About reads ${version}`);
    const on = await js(`return document.querySelector('[data-setting="update_channel"] button.on')?.dataset.value`);
    if (on !== 'releases') throw new Error(`channel ${on}, installed with releases`);
    if (!(await js(`return !!document.querySelector('[data-setting="update_automatically"] input')`))) throw new Error('no update toggle');
    await shot('u1-about');
  });

  await step('a tampered archive is refused and the installed copy stays', async () => {
    served = tampered;
    const before = hash(join(LIB, 'blether'));
    const r = await checkNow();
    if (!/signature/i.test(r)) throw new Error(`check said: ${r}`);
    if (!requests.includes('/releases/latest.json')) throw new Error(`Releases not asked: ${requests}`);
    if (readFileSync(join(LIB, 'VERSION'), 'utf8').trim() !== OLD || hash(join(LIB, 'blether')) !== before) throw new Error('the install changed');
    if (existsSync(join(LIB, '.update'))) throw new Error('unpacked copy left behind');
  });

  await step('following Main, the update installs over the script install', async () => {
    served = good;
    requests.length = 0;
    await click('.dialog.settings [data-setting="update_channel"] button[data-value="main"]');
    await until('channel saved', () => settings().prefs.update_channel === 'main');
    const r = await checkNow();
    if (!r.includes(`Blether ${NEW} is installed`)) throw new Error(`check said: ${r}`);
    if (!requests.includes('/main/latest.json')) throw new Error(`Main not asked: ${requests}`);
    if (readFileSync(join(LIB, 'VERSION'), 'utf8').trim() !== NEW) throw new Error('VERSION not updated');
    if (hash(join(LIB, 'blether')) !== hash(newBinary)) throw new Error('program not replaced');
    if (readlinkSync(join(PREFIX, 'bin/blether')) !== join(LIB, 'blether')) throw new Error('command link changed');
    if (existsSync(join(LIB, '.update'))) throw new Error('unpacked copy left behind');
    await js(`document.querySelector('.dialog.settings header .icon-btn').click()`);
    await until('restart offered', () => js(`return document.querySelector('[data-update-ready]')?.textContent.includes(arguments[0])`, NEW));
    await shot('u2-installed');
  });

  await step('Restart now starts the new version from the install', async () => {
    const running = () =>
      readdirSync('/proc')
        .filter((p) => /^\d+$/.test(p))
        .filter((p) => {
          try {
            return readlinkSync(`/proc/${p}/exe`) === join(LIB, 'blether');
          } catch {
            return false;
          }
        });
    // The old process runs a replaced file: /proc shows it as "(deleted)".
    if (running().length) throw new Error('the old process should run the replaced file');
    await clickText('[data-update-ready] button', 'Restart now').catch(() => {});
    await until('the new version runs', () => running().length === 1, 20000);
    for (const pid of running()) process.kill(+pid, 'SIGTERM');
    await until('it quit', () => running().length === 0);
    await stopApp();
    await startApp(ENV);
    await about();
    const [version] = await text('.dialog.settings [data-about-version]');
    if (!version.includes(`Blether ${NEW}`)) throw new Error(`About reads ${version}`);
    if ((await js(`return document.querySelector('[data-setting="update_channel"] button.on')?.dataset.value`)) !== 'main') throw new Error('channel lost');
  });

  await step('uninstall.sh removes it all', async () => {
    await stopApp();
    run(join(LIB, 'uninstall.sh'), []);
    const left = run('find', [PREFIX, '-type', 'f', '-o', '-type', 'l']).split('\n').filter((f) => f && !f.endsWith('.cache'));
    if (left.length) throw new Error(`left behind: ${left.join(', ')}`);
    if (!existsSync(join(CONFIG, 'blether/settings.json'))) throw new Error('settings removed without --purge');
  });

  if (WITH_APPIMAGE)
    await step('the AppImage updates itself too', async () => {
      const image = join(work, 'Blether.AppImage');
      cpSync(join(oldBuild, 'Blether.AppImage'), image);
      execFileSync('chmod', ['+x', image]);
      setApp(image);
      await startApp(ENV);
      await about();
      const [version] = await text('.dialog.settings [data-about-version]');
      if (!version.includes(`Blether ${OLD}`) || !version.includes(`AppImage: ${image}`)) throw new Error(`About reads ${version}`);
      const r = await checkNow();
      if (!r.includes(`Blether ${NEW} is installed`)) throw new Error(`check said: ${r}`);
      if (hash(image) !== hash(join(newBuild, 'Blether.AppImage'))) throw new Error('AppImage not replaced');
      await stopApp();
      await startApp(ENV);
      await about();
      const [after] = await text('.dialog.settings [data-about-version]');
      if (!after.includes(`Blether ${NEW}`)) throw new Error(`after restart: ${after}`);
    });

  console.log(`\n${passedCount()} passed`);
} catch (e) {
  reportFailure(e);
  console.log(`\n${passedCount()} passed, 1 failed`);
  process.exitCode = 1;
} finally {
  await stopApp();
  server.close();
  rmSync(work, { recursive: true, force: true });
}
