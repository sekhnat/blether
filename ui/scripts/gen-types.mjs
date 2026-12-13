// Turns the schema of the types Blether sends to the page (src-tauri/examples/ui_contract.rs,
// on stdin) into src/lib/generated.ts:
//
//   cargo run -q -p blether --example ui_contract | node ui/scripts/gen-types.mjs
//
// Each definition becomes an exported type of the same name; types.ts re-exports them.
import { writeFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { compile } from 'json-schema-to-typescript';

const chunks = [];
for await (const chunk of process.stdin) chunks.push(chunk);
const schema = JSON.parse(Buffer.concat(chunks).toString('utf8'));

// One type per definition, referred to by name: a schema that is only a reference to it.
const definitions = schema.definitions ?? {};
const root = { ...schema, properties: Object.fromEntries(Object.keys(definitions).sort().map((name) => [name, { $ref: `#/definitions/${name}` }])) };
let ts = await compile(root, 'Contract', {
  bannerComment: '',
  additionalProperties: false,
  declareExternallyReferenced: true,
  enableConstEnums: false,
  strictIndexSignatures: false,
  unreachableDefinitions: true,
  format: true,
  style: { singleQuote: true, printWidth: 160 },
});
// json-schema-to-typescript notes where each type came from: the generator is named above.
ts = ts.replace(/\n \*\n \* This interface was referenced by `Contract`'s JSON-Schema\n \* via the `definition` "[^"]+"\./g, '');
ts = ts.replace(/\/\*\*\n \* This interface was referenced by `Contract`'s JSON-Schema\n \* via the `definition` "[^"]+"\.\n \*\/\n/g, '');
// The root only gathers the definitions.
ts = ts.replace(/export interface Contract \{[\s\S]*?\n\}\n\n?/, '');
const out = join(dirname(fileURLToPath(import.meta.url)), '../src/lib/generated.ts');
writeFileSync(
  out,
  `// Generated from the Rust types Blether sends to the page; do not edit. To regenerate:\n` +
    `//   cargo run -q -p blether --example ui_contract | node ui/scripts/gen-types.mjs\n\n` +
    ts,
);
console.error(`wrote ${out}`);
