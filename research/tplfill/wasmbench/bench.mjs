// Time tplfill compiled to wasm32 on the corpus templates, the way the page runs it.
// usage: node bench.mjs tplfill.wasm PEOPLE TEMPLATE...
// Fails when filling and zipping PEOPLE .docx files takes 1 s or more.
import { readFileSync } from 'node:fs';
import { basename } from 'node:path';

const [wasmPath, peopleArg, ...templates] = process.argv.slice(2);
const people = Number(peopleArg ?? 300);
const { instance } = await WebAssembly.instantiate(readFileSync(wasmPath), {
  env: { now_ms: () => performance.now() },
});
const ex = instance.exports;
const text = () => new TextDecoder().decode(new Uint8Array(ex.memory.buffer, ex.result_ptr(), ex.result_len()));
function load(bytes) {
  const p = ex.alloc(bytes.length);
  new Uint8Array(ex.memory.buffer, p, bytes.length).set(bytes);
  return p;
}
let worst = 0;
let bad = false;
for (const t of templates) {
  const bytes = readFileSync(t);
  const t0 = performance.now();
  const n = ex.run(load(bytes), bytes.length, people);
  const total = performance.now() - t0;
  if (n !== people) { console.error(`wasm: ${basename(t)}: template not read (${n})`); bad = true; continue; }
  const [open, fill, fillzip, comb, filesBytes, combBytes] = text().split(' ');
  console.log(`wasm: ${basename(t)}: open ${open} ms, ${people} fills ${fill} ms, ${people} fills zipped ${fillzip} ms (${(filesBytes / 1e6).toFixed(1)} MB), combined + zip ${comb} ms (${(combBytes / 1e6).toFixed(1)} MB)`);
  if (t.endsWith('.docx')) {
    const end = Number(open) + Number(fillzip);
    worst = Math.max(worst, end);
    if (end >= 1000) { console.error(`wasm: ${basename(t)}: ${people} .docx files took ${end.toFixed(0)} ms (limit 1000)`); bad = true; }
  }
}
console.log(`wasm: slowest .docx template: open + ${people} files filled and zipped in ${worst.toFixed(0)} ms (limit 1000)`);
if (bad) process.exit(1);
