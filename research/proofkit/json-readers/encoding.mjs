// What Node makes of bytes that are not plain UTF-8 text, by the way the
// bytes become the string that JSON.parse takes.
//
//   node research/proofkit/json-readers/encoding.mjs
import { mkdtempSync, writeFileSync } from 'node:fs';
import { createRequire } from 'node:module';
import { tmpdir } from 'node:os';
import { join } from 'node:path';

const cases = [
  ['a wrong byte inside a string', Buffer.from([0x5b, 0x22, 0x61, 0xff, 0x62, 0x22, 0x5d])],
  ['a truncated sequence inside a string', Buffer.from([0x5b, 0x22, 0x61, 0xe2, 0x82, 0x22, 0x5d])],
  ['a wrong byte outside a string', Buffer.from([0x5b, 0x31, 0x2c, 0xff, 0x32, 0x5d])],
  ['a byte order mark', Buffer.from([0xef, 0xbb, 0xbf, 0x7b, 0x22, 0x61, 0x22, 0x3a, 0x31, 0x7d])],
];
const directory = mkdtempSync(join(tmpdir(), 'json-readers-'));
const require = createRequire(import.meta.url);
const ways = [
  ['JSON.parse(buffer.toString())', (bytes) => JSON.parse(bytes.toString('utf8'))],
  ['new Response(bytes).json()', (bytes) => new Response(bytes).json()],
  ['JSON.parse(new TextDecoder("utf-8", {fatal: true}).decode(bytes))', (bytes) => JSON.parse(new TextDecoder('utf-8', { fatal: true }).decode(bytes))],
  ['require() of a .json file', (bytes, i) => { const file = join(directory, `case${i}.json`); writeFileSync(file, bytes); return require(file); }],
];
for (const [way, read] of ways) {
  for (const [i, [name, bytes]] of cases.entries()) {
    try {
      console.log(`node ${process.version} ${way}: ${name}: reads ${JSON.stringify(await read(bytes, i))}`);
    } catch (error) {
      console.log(`node ${process.version} ${way}: ${name}: refuses (${error.constructor.name})`);
    }
  }
}
