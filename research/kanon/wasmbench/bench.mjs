// Time kanon compiled to wasm32 on gen.py's records, next to the native CLI.
// usage: node bench.mjs kanon_wasmbench.wasm records.csv [k] [l] [budget-seconds]
import { readFileSync } from 'node:fs';

const [wasmPath, csvPath, kArg, lArg, budgetArg] = process.argv.slice(2);
const k = Number(kArg ?? 5), l = Number(lArg ?? 0), budget = Number(budgetArg ?? 30);
const { instance } = await WebAssembly.instantiate(readFileSync(wasmPath), {});
const ex = instance.exports;
const csv = readFileSync(csvPath);
const t0 = performance.now();
const p = ex.alloc(csv.length);
new Uint8Array(ex.memory.buffer, p, csv.length).set(csv);
const rc = ex.run(p, csv.length, k, l);
const secs = (performance.now() - t0) / 1000;
if (rc !== 0) { console.error('wasm: run failed'); process.exit(1); }
const [rows, nodes, evaluated, minimal] = new TextDecoder()
  .decode(new Uint8Array(ex.memory.buffer, ex.result_ptr(), ex.result_len())).split(' ');
console.log(`wasm: ${rows} people, k=${k}${l ? ` l=${l}` : ''}: ${nodes} nodes, ${evaluated} counted, ${minimal} minimal in ` +
  `${secs.toFixed(2)} s (CSV reading included; budget ${budget} s), memory ${(ex.memory.buffer.byteLength / 1048576).toFixed(0)} MB`);
if (secs > budget) process.exit(1);
