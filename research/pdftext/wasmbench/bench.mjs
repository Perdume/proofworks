// Time pdftext compiled to wasm32 on dumps, and check its text against the native CLI.
// usage: node bench.mjs pdftext.wasm <min glyphs/s> <native pdftext binary> <file.dump>...
import { readFileSync } from 'node:fs';
import { execFileSync } from 'node:child_process';

const [wasmPath, minArg, nativeBin, ...files] = process.argv.slice(2);
const min = Number(minArg);
const { instance } = await WebAssembly.instantiate(readFileSync(wasmPath), {});
const ex = instance.exports;
const text = () => new TextDecoder().decode(new Uint8Array(ex.memory.buffer, ex.result_ptr(), ex.result_len()));
let glyphs = 0, ms = 0, same = 0;
for (const f of files) {
  const bytes = readFileSync(f);
  const p = ex.alloc(bytes.length);
  new Uint8Array(ex.memory.buffer, p, bytes.length).set(bytes);
  if (ex.load(p, bytes.length) < 0) { console.error(`${f}: not a dump`); process.exit(1); }
  ex.read_pages(1); // warm up
  let reps = 1, n = 0, t = 0;
  for (;;) {
    const t0 = performance.now();
    n = ex.read_pages(reps);
    t = performance.now() - t0;
    if (t > 40 || reps >= 4096) break;
    reps *= 4;
  }
  glyphs += n * reps; ms += t;
  const native = execFileSync(nativeBin, ['text', f], { maxBuffer: 1 << 28 }).toString();
  if (native !== text()) { console.error(`${f}: wasm text differs from the native CLI`); process.exit(1); }
  same++;
}
const rate = glyphs / (ms / 1000);
console.log(`wasm: ${files.length} dumps, ${(rate / 1e6).toFixed(2)} M glyphs/s (gate ${(min / 1e3).toFixed(0)} k), text identical to the native CLI on ${same}/${files.length}`);
if (!(rate >= min)) process.exit(1);
