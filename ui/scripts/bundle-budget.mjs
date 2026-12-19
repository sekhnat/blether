// Fail when the built page (ui/dist) grows past its budget: its total, and the code and style
// read before anything shows (index-*.js, index-*.css).
//
//   pnpm -C ui build && node ui/scripts/bundle-budget.mjs [dist dir]
import { readdirSync, statSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const KB = 1024;
const BUDGET = { total: 2800 * KB, js: 360 * KB, css: 140 * KB };

const dist = resolve(process.argv[2] ?? join(dirname(fileURLToPath(import.meta.url)), '../dist'));
const files = readdirSync(dist, { recursive: true })
  .map((f) => join(dist, f))
  .filter((f) => statSync(f).isFile());
const size = (f) => statSync(f).size;
const sum = (list) => list.reduce((s, f) => s + size(f), 0);
const entry = (ext) => sum(files.filter((f) => /[/\\]index-[^/\\]+$/.test(f) && f.endsWith(ext)));

const sizes = { total: sum(files), js: entry('.js'), css: entry('.css') };
let over = false;
for (const [what, bytes] of Object.entries(sizes)) {
  const ok = bytes <= BUDGET[what];
  over ||= !ok;
  console.log(`${ok ? 'ok  ' : 'OVER'} ${what.padEnd(5)} ${(bytes / KB).toFixed(0).padStart(5)} KB of ${BUDGET[what] / KB} KB`);
}
if (over) {
  console.error('The page is over its budget: load the new part when first used, or raise the budget in ui/scripts/bundle-budget.mjs if it must be read at start.');
  process.exit(1);
}
