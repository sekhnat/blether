// Opt-in (BLETHER_NET_TESTS=1): one real link per media-preview provider, shown in the app,
// over a real IRC channel (scripts/dev-relay.sh). Contacts the third-party sites, so it is
// not part of the default suites; run it before releases and look at the screenshots.
//
//   scripts/dev-relay.sh start && cargo tauri build --no-bundle --features test-hooks
//   BLETHER_NET_TESTS=1 node ui/e2e/net.e2e.mjs [screenshot-dir]
import { execFileSync } from 'node:child_process';
import { mkdtempSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { ROOT, click, clickText, closeSettings, js, openSettings, setShotsDir, shot, sidebarItem, sleep, startApp, stopApp, type, until } from './lib.mjs';

if (process.env.BLETHER_NET_TESTS !== '1') {
  console.log('net e2e: set BLETHER_NET_TESTS=1 to run (contacts third-party sites)');
  process.exit(0);
}

const SHOTS = resolve(process.argv[2] ?? join(tmpdir(), 'blether-e2e-net'));
setShotsDir(SHOTS);
const config = mkdtempSync(join(tmpdir(), 'blether-e2e-net-'));
const dev = (...args) => execFileSync(join(ROOT, 'scripts/dev-relay.sh'), args, { stdio: 'pipe' }).toString();

const LINKS = [
  ['youtube', 'https://www.youtube.com/watch?v=jNQXAC9IVRw'],
  ['spotify', 'https://open.spotify.com/track/4uLU6hMCjMI75M1A2tKUQC'],
  ['soundcloud', 'https://soundcloud.com/forss/flickermood'],
  ['mixcloud', 'https://www.mixcloud.com/spartacus/party-time/'],
  ['streamable', 'https://streamable.com/moo'],
  ['tiktok', 'https://www.tiktok.com/@scout2015/video/6718335390845095173'],
  ['asciinema', 'https://asciinema.org/a/335480'],
  ['googlemaps', 'https://maps.google.com/maps?q=Lahore'],
  ['giphy', 'https://giphy.com/gifs/the-office-mrw-d10dMmzqCYqQ0'],
  ['yr', 'https://www.yr.no/en/forecast/daily-table/2-2643743/United%20Kingdom/England/London'],
  ['gist', 'https://gist.github.com/octocat/6cad326836d38bd3a7ae'],
];

const results = [];
try {
  await startApp({ XDG_CONFIG_HOME: config, BLETHER_SECRETS: 'file' });
  await until('connect form', () => js(`return !!document.querySelector('.kinds .kind.on')`));
  await type('input[placeholder="https://chat.example.org:9001"]', 'http://127.0.0.1:9900');
  await type('input[type="password"]', 'dev-password');
  await click('.form button.primary');
  await until('sidebar', () => js(`return !!(${sidebarItem('irc.ergo.#blether')})`), 20000);
  await js(`${sidebarItem('irc.ergo.#blether')}.click()`);
  // Automatic previews, players included (60 MB so the Giphy GIF fits).
  await openSettings();
  await clickText('.dialog.settings nav button', 'Media');
  await click('.dialog.settings [data-setting="media_previews"] button[data-value="auto"]');
  await click('.dialog.settings [data-setting="media_iframes_auto"] input');
  await js(`const i = document.querySelector('.dialog.settings [data-setting="media_max_mb"] input'); i.value = '60'; i.dispatchEvent(new Event('change', { bubbles: true }));`);
  await sleep(500);
  await closeSettings();
  await js(`window.__net = { loads: [], csp: [] };
    document.addEventListener('load', (e) => e.target.tagName === 'IFRAME' && window.__net.loads.push(e.target.src), true);
    document.addEventListener('securitypolicyviolation', (e) => window.__net.csp.push(e.blockedURI + ' ' + e.violatedDirective));`);

  for (const [provider, url] of LINKS) {
    dev('say', 'alice', '#blether', `${provider} ${url}`);
    const row = `[...document.querySelectorAll('.timeline [data-anchor]')].reverse().find(r => r.querySelector('.message')?.textContent.startsWith(${JSON.stringify(provider + ' ')}))`;
    let state = null;
    try {
      await until(`${provider} preview`, async () => {
        state = await js(`const r = (${row}); const e = r?.querySelector('.embed'); if (!e) return null;
          const f = e.querySelector('iframe'), i = e.querySelector('img'), p = e.querySelector('pre'), err = e.querySelector('[data-embed-error]');
          return { provider: e.dataset.embed, frame: f?.src ?? null, loaded: f ? window.__net.loads.includes(f.src) : null,
            img: i ? (i.complete ? i.naturalWidth : -1) : null, text: p ? p.textContent.slice(0, 40) : null, error: err?.textContent ?? null };`);
        return state && (state.error || state.img > 0 || state.text || state.loaded);
      }, 20000);
    } catch {
      /* recorded below */
    }
    await js(`(${row})?.querySelector('.embed')?.scrollIntoView({ block: 'center' })`);
    await sleep(state?.frame ? 5000 : 500);
    await shot(`net-${provider}`);
    results.push({ provider, url, ...state });
    console.log(JSON.stringify({ provider, ...state }));
  }
  console.log('CSP violations:', JSON.stringify(await js('return window.__net.csp')));
  await stopApp();
} catch (e) {
  console.log('net e2e failed:', e);
  await stopApp();
  process.exit(1);
}
console.log(`\nscreenshots in ${SHOTS}`);
