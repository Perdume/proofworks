// Time satkit compiled to wasm32 on the roster workload, next to the native CLI.
// usage: node bench.mjs satkit.wasm roster.cnf roster.wcnf [maxsat-ms]
import { readFileSync } from 'node:fs';

const [wasmPath, cnfPath, wcnfPath, msArg] = process.argv.slice(2);
const limit = Number(msArg ?? 4000);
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
const cnf = readFileSync(cnfPath);
let t0 = performance.now();
const st = ex.solve_cnf(load(cnf), cnf.length);
const cnfMs = performance.now() - t0;
const [conflicts, ok] = text().split(' ');
if (st !== 10 || ok !== 'true') { console.error(`roster CNF: status ${st}, model ok ${ok}`); process.exit(1); }
console.log(`wasm: roster CNF SAT in ${cnfMs.toFixed(0)} ms (${conflicts} conflicts, model checked), parse included`);
const wcnf = readFileSync(wcnfPath);
t0 = performance.now();
const cost = ex.maxsat_wcnf(load(wcnf), wcnf.length, limit);
const msMs = performance.now() - t0;
console.log(`wasm: understaffed roster MaxSAT ${limit} ms limit -> ${text()} (cost ${cost}) in ${msMs.toFixed(0)} ms`);
if (cost < 0) process.exit(1);
