// node run.mjs <inkmask_wasmcheck.wasm> <dir with cases.tsv>
// Runs every case through the WebAssembly build and compares its digest with
// the native one written by `INKMASK_WASM_DIR=<dir> cargo test -p inkmask --test determinism`.
import { readFileSync } from 'node:fs';
import { join } from 'node:path';

const [wasmPath, dir] = process.argv.slice(2);
const { instance } = await WebAssembly.instantiate(readFileSync(wasmPath), {});
const ex = instance.exports;
const lines = readFileSync(join(dir, 'cases.tsv'), 'utf8').trim().split('\n');
let same = 0;
const bad = [];
for (const line of lines) {
  const [file, w, h, ink, threshold, softness, flatten, minSpeck, recolor, want] = line.split('\t');
  const data = readFileSync(join(dir, file));
  // the bump allocator never frees and memory only grows: take a fresh view each time
  const ptr = ex.mem_alloc(data.length);
  new Uint8Array(ex.memory.buffer, ptr, data.length).set(data);
  const kinds = { auto: 0, red: 1, blue: 2, black: 3 };
  const inkKind = ink in kinds ? kinds[ink] : 4;
  const inkRgb = ink in kinds ? 0 : parseInt(ink, 16);
  const opt = (v) => (v === '-' ? -1 : parseInt(v, 10));
  const got = ex.run(
    ptr, data.length, +w, +h, inkKind, inkRgb, opt(threshold), +softness, +flatten, opt(minSpeck),
    recolor === '-' ? -1 : parseInt(recolor, 16),
  );
  const hex = BigInt.asUintN(64, got).toString(16).padStart(16, '0');
  if (hex === want) same++;
  else bad.push(`${file}: wasm ${hex}, native ${want}`);
}
console.log(`wasm: ${same} of ${lines.length} cases give the same bytes as the native build`);
if (bad.length) {
  console.log(bad.slice(0, 10).join('\n'));
  process.exit(1);
}
