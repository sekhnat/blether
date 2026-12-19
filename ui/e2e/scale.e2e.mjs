// Blether at scale: a buffer of 4,000 lines and 2,000 members, its timeline and nick list
// drawing a bounded number of rows however far they are scrolled.
//
//   cargo build -p weechat-testkit --example serve && cargo tauri build --no-bundle --features test-hooks
//   node ui/e2e/scale.e2e.mjs [screenshot dir]
import { mkdtempSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { click, js, passedCount, reportFailure, serveWeechat, setShotsDir, selectBuffer, shot, sidebarItem, startApp, statusText, step, stopApp, type, until } from './lib.mjs';

const SHOTS = resolve(process.argv[2] ?? join(tmpdir(), 'blether-e2e'));
setShotsDir(SHOTS);
const config = mkdtempSync(join(tmpdir(), 'blether-e2e-config-'));

const LINES = 4000;
const MEMBERS = 2000;
const count = (css) => js(`return document.querySelectorAll(arguments[0]).length`, css);
/** Scroll the timeline to its top, once, and wait for what that draws. */
const scrollUp = async () => {
  await js(`const t = document.querySelector('.timeline'); t.scrollTop = 0; t.dispatchEvent(new Event('scroll'));`);
  await new Promise((r) => setTimeout(r, 150));
};
const firstLineText = () => js(`return document.querySelector('.timeline [data-line-id] .message')?.textContent ?? ''`);

let P = null;
try {
  console.log(`Blether scale e2e — screenshots in ${SHOTS}`);
  P = await serveWeechat(['--script', 'crowd.py']);
  await startApp({ XDG_CONFIG_HOME: config, BLETHER_SECRETS: 'file' });

  await step('connects to the relay', async () => {
    await until('connect form', () => js(`return !!document.querySelector('.kinds')`));
    await type('input[placeholder="https://chat.example.org:9001"]', P.url);
    await type('.form input[type="password"]', P.password);
    await click('.form button.primary');
    await until('connected', async () => (await statusText()).startsWith('Connected'), 20000);
  });

  await step(`a buffer of ${LINES} lines and ${MEMBERS} members arrives`, async () => {
    await P.ctl(`command /tk_crowd crowd ${LINES} ${MEMBERS}`);
    await until('buffer listed', () => js(`return !!${sidebarItem('python.crowd')}`), 20000);
    await selectBuffer('python.crowd');
    await until('every line', () => js(`return [...document.querySelectorAll('.timeline [data-line-id] .message')].at(-1)?.textContent.includes(arguments[0])`, `line ${LINES - 1} of`), 30000);
    await until('members', () => js(`return !!document.querySelector('.nicklist [data-nick="member0000"]')`), 20000);
    await shot('80-crowd');
  });

  await step('the nick list draws the members near its view, and the others as it scrolls', async () => {
    const drawn = await count('.nicklist li[data-row]');
    if (drawn > 200) throw new Error(`${drawn} members drawn`);
    // All are counted, and the list is as tall as all of them.
    const header = await js(`return [...document.querySelectorAll('.nicklist h4 span')].map((s) => Number(s.textContent)).reduce((a, b) => a + b, 0)`);
    if (header !== MEMBERS) throw new Error(`${header} counted`);
    await js(`const s = document.querySelector('.nicklist .scroll'); s.scrollTop = s.scrollHeight;`);
    await until('the last member', () => js(`return !!document.querySelector('.nicklist [data-nick="member1999"]')`), 5000);
    if ((await count('.nicklist li[data-row]')) > 200) throw new Error('too many drawn at the end');
    await js(`const s = document.querySelector('.nicklist .scroll'); s.scrollTop = s.scrollHeight / 2;`);
    await until('the middle', () => js(`return !!document.querySelector('.nicklist [data-nick="member1000"]')`), 5000);
    // The member drawn at the middle is where the list says it is.
    const placed = await js(`const s = document.querySelector('.nicklist .scroll').getBoundingClientRect();
      const r = document.querySelector('.nicklist [data-nick="member1000"]').getBoundingClientRect();
      return r.bottom > s.top - 2000 && r.top < s.bottom + 2000`);
    if (!placed) throw new Error('member1000 drawn away from the middle');
  });

  await step('the timeline draws at most 600 lines, read back to the oldest and down again', async () => {
    if ((await count('.timeline [data-line-id]')) > 600) throw new Error('too many at first');
    let oldest = '';
    for (let i = 0; i < 40 && !oldest.includes('line 0 of'); i++) {
      await scrollUp();
      oldest = await firstLineText();
      const drawn = await count('.timeline [data-line-id]');
      if (drawn > 600) throw new Error(`${drawn} lines drawn`);
    }
    if (!oldest.includes('line 0 of')) throw new Error(`not at the oldest: ${oldest}`);
    if (await js(`return document.querySelector('.timeline').textContent.includes('line ${LINES - 1} of')`)) {
      throw new Error('the newest still drawn at the oldest');
    }
    await until('Latest offered', () => js(`return !!document.querySelector('.jump-latest')`), 5000);
    // Back down by scrolling: the newer lines are drawn again below.
    for (let i = 0; i < 60; i++) {
      await js(`const t = document.querySelector('.timeline'); t.scrollTop = t.scrollHeight; t.dispatchEvent(new Event('scroll'));`);
      await new Promise((r) => setTimeout(r, 120));
      if (await js(`return document.querySelector('.timeline').textContent.includes('line ${LINES - 1} of')`)) break;
      if ((await count('.timeline [data-line-id]')) > 600) throw new Error('too many on the way down');
    }
    await until('the newest again', () => js(`return document.querySelector('.timeline').textContent.includes('line ${LINES - 1} of')`), 5000);
  });

  await step('a line arriving while read back is not drawn, and Latest brings it', async () => {
    for (let i = 0; i < 12; i++) await scrollUp();
    await P.ctl(`command /print -buffer python.crowd the newest of all`);
    await new Promise((r) => setTimeout(r, 500));
    if (await js(`return document.querySelector('.timeline').textContent.includes('the newest of all')`)) throw new Error('drawn while read back');
    await until('Latest offered', () => js(`return !!document.querySelector('.jump-latest')`), 5000);
    await click('.jump-latest');
    await until('the newest shown', () => js(`return document.querySelector('.timeline').textContent.includes('the newest of all')`), 5000);
    if ((await count('.timeline [data-line-id]')) > 600) throw new Error('too many after Latest');
  });

  console.log(`\n${passedCount()} passed`);
} catch (e) {
  reportFailure(e);
  console.log(`\n${passedCount()} passed, 1 failed`);
  process.exitCode = 1;
} finally {
  await stopApp();
  await P?.stop?.();
}
