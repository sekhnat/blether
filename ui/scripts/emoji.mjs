// Writes src/lib/emoji.json from emojibase-data (MIT): each emoji with its name, group,
// GitHub-style shortcodes and a few keywords, in Unicode's order. Run it after updating
// emojibase-data:
//
//   node ui/scripts/emoji.mjs
import { createRequire } from 'node:module';
import { writeFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const require = createRequire(import.meta.url);
const data = require('emojibase-data/en/compact.json');
const messages = require('emojibase-data/en/messages.json');
const github = require('emojibase-data/en/shortcodes/github.json');

// Skin-tone and hair components are not emoji to pick.
const groups = messages.groups.filter((g) => g.key !== 'component').sort((a, b) => a.order - b.order);
const index = new Map(groups.map((g, i) => [g.order, i]));
const emoji = data
  .filter((e) => index.has(e.group))
  .sort((a, b) => a.order - b.order)
  .map((e) => {
    const codes = [github[e.hexcode] ?? []].flat();
    return [e.unicode, e.label, index.get(e.group), codes.join(' '), (e.tags ?? []).slice(0, 6).join(' ')];
  });
const label = (s) => s.charAt(0).toUpperCase() + s.slice(1);
const out = join(dirname(fileURLToPath(import.meta.url)), '../src/lib/emoji.json');
writeFileSync(out, JSON.stringify({ groups: groups.map((g) => label(g.message)), emoji }) + '\n');
console.error(`wrote ${emoji.length} emoji to ${out}`);
