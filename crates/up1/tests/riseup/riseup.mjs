// Runs share.riseup.net's own client crypto (encryption.js, a Web Worker, with its SJCL) in
// node, for the interop tests in ../interop.rs. The plaintext is built exactly as
// loadencryption.js does it (str2ab of the JSON header, two zero bytes, the file).
//
//   node riseup.mjs encrypt <file> <mime> <name> <seed-base64url> <out>   → prints {seed, ident}
//   node riseup.mjs decrypt <file> <seed-base64url> <out>                 → prints {header, ident}
import { readFileSync, writeFileSync } from 'node:fs';
import { basename, dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import vm from 'node:vm';

const DIR = dirname(fileURLToPath(import.meta.url));

let reply = null;
const worker = {
  Blob,
  Uint8Array,
  Uint32Array,
  DataView,
  ArrayBuffer,
  postMessage: (m) => (reply = m),
  importScripts: (path) => vm.runInContext(readFileSync(join(DIR, basename(path)), 'utf8'), worker, { filename: basename(path) }),
};
worker.self = worker;
vm.createContext(worker);
vm.runInContext(readFileSync(join(DIR, 'encryption.js'), 'utf8'), worker, { filename: 'encryption.js' });

// From loadencryption.js.
function str2ab(str) {
  const buf = new ArrayBuffer(str.length * 2);
  const view = new DataView(buf);
  for (let i = 0; i < str.length; i++) view.setUint16(i * 2, str.charCodeAt(i), false);
  return buf;
}

const fromB64url = (s) => Uint8Array.from(Buffer.from(s.replace(/-/g, '+').replace(/_/g, '/'), 'base64'));

const [action, ...args] = process.argv.slice(2);
if (action === 'encrypt') {
  const [file, mime, name, seed, out] = args;
  const header = JSON.stringify({ mime, name });
  const blob = new Blob([str2ab(header), new Uint8Array([0, 0]), readFileSync(file)]);
  const data = await blob.arrayBuffer();
  const entropy = new Uint32Array(256);
  crypto.getRandomValues(entropy);
  worker.onmessage({ data: { data, entropy, seed: fromB64url(seed), id: 0 } });
  writeFileSync(out, Buffer.from(await reply.encrypted.arrayBuffer()));
  console.log(JSON.stringify({ seed: reply.seed, ident: reply.ident }));
} else if (action === 'decrypt') {
  const [file, seed, out] = args;
  const bytes = readFileSync(file);
  const data = bytes.buffer.slice(bytes.byteOffset, bytes.byteOffset + bytes.byteLength);
  worker.onmessage({ data: { action: 'decrypt', data, seed, id: 0 } });
  writeFileSync(out, Buffer.from(await reply.decrypted.arrayBuffer()));
  console.log(JSON.stringify({ header: reply.header, ident: reply.ident }));
} else {
  console.error('usage: riseup.mjs encrypt|decrypt …');
  process.exit(2);
}
