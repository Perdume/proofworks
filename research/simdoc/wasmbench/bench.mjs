// Time simdoc compiled to wasm32 on the browser target: 200 essays of 5,000 characters with
// copied passages, the assignment excluded, JSON included. Fails above the bound.
// usage: node bench.mjs simdoc_wasmbench.wasm [docs] [chars] [bound-ms]
import { readFileSync } from 'node:fs';

const [wasmPath, nArg, charsArg, boundArg] = process.argv.slice(2);
const N = Number(nArg ?? 200), CHARS = Number(charsArg ?? 5000), BOUND = Number(boundArg ?? 2000);
const { instance } = await WebAssembly.instantiate(readFileSync(wasmPath), {});
const ex = instance.exports;

// xorshift32: the same corpus on every run.
let s = 0x9e3779b9;
const rnd = (n) => { s ^= s << 13; s >>>= 0; s ^= s >>> 17; s ^= s << 5; s >>>= 0; return s % n; };
const syl = Array.from({ length: 900 }, () => String.fromCharCode(0xac00 + rnd(11172)));
const words = Array.from({ length: 3000 }, () => Array.from({ length: 1 + rnd(4) }, () => syl[rnd(900)]).join(''));
const prompt = '다음 글을 읽고 자신의 생각을 논리적으로 서술하시오. 근거를 두 가지 이상 제시할 것.';
const docs = [];
for (let i = 0; i < N; i++) {
  let d = prompt;
  while (d.length < CHARS) {
    const n = 5 + rnd(10);
    d += ' ' + Array.from({ length: n }, () => words[rnd(3000)]).join(' ') + '.!?.'[rnd(4)];
  }
  docs.push(d);
}
let planted = 0;
for (let p = 0; p < Math.floor(N * 0.75); p++) {
  const a = rnd(N), b = rnd(N);
  if (a === b) continue;
  const len = [20, 30, 60, 120, 300][rnd(5)];
  const st = rnd(docs[a].length - len);
  const at = prompt.length + 1 + rnd(docs[b].length - prompt.length - 1);
  docs[b] = docs[b].slice(0, at) + ' ' + docs[a].slice(st, st + len) + ' ' + docs[b].slice(at);
  planted++;
}
const input = new TextEncoder().encode([prompt, ...docs].join('\0'));
const totalChars = docs.reduce((n, d) => n + d.length, 0);

const runs = [];
let pairs = 0, json = null;
for (let rep = 0; rep < 3; rep++) {
  const t0 = performance.now();
  const p = ex.alloc(input.length);
  new Uint8Array(ex.memory.buffer, p, input.length).set(input);
  pairs = ex.run(p, input.length, 2);
  json = JSON.parse(new TextDecoder().decode(new Uint8Array(ex.memory.buffer, ex.result_ptr(), ex.result_len())));
  runs.push(performance.now() - t0);
}
if (pairs < 0 || json.pairs.length !== pairs || json.docs.length !== N) { console.error('wasm: bad result'); process.exit(1); }
const worst = Math.max(...runs);
console.log(`wasm: ${N} essays, ${totalChars.toLocaleString('en')} characters, ${planted} copies, assignment excluded: ${pairs} pairs in ${runs.map((x) => x.toFixed(0)).join(' / ')} ms (worst ${worst.toFixed(0)}, bound ${BOUND}; input copy, JSON.parse included)`);
if (worst > BOUND) { console.error(`wasm: ${worst.toFixed(0)} ms is over the ${BOUND} ms bound`); process.exit(1); }
