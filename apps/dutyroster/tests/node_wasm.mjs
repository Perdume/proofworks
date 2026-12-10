// The engine inside dist/dutyroster.html, run in Node, against the native CLI: the same
// roster (deterministic poll budget), the same check report and byte-identical workbooks for
// every fixture ward; then the solve time with a clock budget, recorded for the README.
// usage: node node_wasm.mjs DIST_DIR CLI_BIN FIXTURE_DIR
import fs from 'node:fs';
import path from 'node:path';
import os from 'node:os';
import { execFileSync } from 'node:child_process';

const [dist, bin, fixtures] = process.argv.slice(2);
const html = fs.readFileSync(path.join(dist, 'dutyroster.html'), 'utf8');
const b64 = html.match(/const WASM_B64 = '([A-Za-z0-9+/=]+)'/)[1];
const glue = html.slice(html.indexOf('/*GLUE*/'), html.indexOf('/*END GLUE*/'));
const drCall = new Function(glue + '\nreturn drCall;')();
const wasm = Buffer.from(b64, 'base64');

let progressCalls = 0;
let ex;
const { instance } = await WebAssembly.instantiate(wasm, {
  env: {
    now_ms: () => performance.now(),
    progress: (p, l) => {
      JSON.parse(new TextDecoder().decode(new Uint8Array(ex.memory.buffer, p >>> 0, l)));
      progressCalls++;
    },
  },
});
ex = instance.exports;
const call = (op, text, opts) => drCall(ex, op, new TextEncoder().encode(text), opts);
const tmp = fs.mkdtempSync(path.join(os.tmpdir(), 'dutyroster-'));
const cli = (...args) => execFileSync(bin, args, { encoding: 'utf8', stdio: ['ignore', 'pipe', 'pipe'] });
let fails = 0;
const fail = (msg) => { console.error('FAIL ' + msg); fails++; };
const strip = (o) => { const { input, ok, findings, ...rest } = o; return rest; };
const same = (a, b) => JSON.stringify(a) === JSON.stringify(b);

const POLLS = 2000;
const wards = fs.readdirSync(fixtures).filter((f) => /^ward-.*\.json$/.test(f)).sort();
for (const f of wards) {
  const file = path.join(fixtures, f);
  const model = fs.readFileSync(file, 'utf8');
  const t0 = performance.now();
  const w = call('solve', model, { polls: POLLS }).meta;
  const ms = performance.now() - t0;
  let native;
  try { native = JSON.parse(cli('solve', file, '--polls', String(POLLS), '--json')); }
  catch (e) { native = JSON.parse(e.stdout); } // exit 1 when a hard rule breaks
  if (w.error) { fail(`${f}: ${w.error}`); continue; }
  if (w.status !== native.status || w.cost !== native.cost) fail(`${f}: status/cost wasm ${w.status}/${w.cost} native ${native.status}/${native.cost}`);
  if (!same(w.result, native.result)) fail(`${f}: roster or report differs from the CLI`);
  if (!same(w.size, native.size) || !same(w.capacity, native.capacity)) fail(`${f}: size or capacity differs`);
  // check: the page's report for the roster = the CLI's
  const rosterFile = path.join(tmp, f.replace('.json', '.roster.json'));
  fs.writeFileSync(rosterFile, JSON.stringify({ rows: w.result.rows }));
  const c = call('check', model, { rows: w.result.rows }).meta;
  let nc;
  try { nc = JSON.parse(cli('check', file, rosterFile, '--json')); } catch (e) { nc = JSON.parse(e.stdout); }
  if (!same(c, strip(nc))) fail(`${f}: check report differs from the CLI`);
  // the CLI's JSON Lines head (CLI.md): ok = every hard rule holds, one finding per violation
  for (const j of [native, nc]) {
    const rep = j.result || j;
    if (j.ok !== rep.valid || j.findings.length !== rep.violations.length) fail(`${f}: CLI --json head (input, ok, findings) does not match the report`);
  }
  if (!same(c, w.result)) fail(`${f}: check report differs from the solve report`);
  // workbook bytes
  const title = '2027년 1월 근무표';
  const x = call('xlsx', model, { rows: w.result.rows, title });
  const out = path.join(tmp, f.replace('.json', '.xlsx'));
  cli('xlsx', file, rosterFile, '--title', title, '-o', out);
  if (!Buffer.from(x.data).equals(fs.readFileSync(out))) fail(`${f}: workbook bytes differ from the CLI`);
  if (x.meta.filename !== `${title}.xlsx`) fail(`${f}: workbook name ${x.meta.filename}`);
  const short = w.result.violations.filter((v) => v.rule === 'cover_min').reduce((a, v) => a + v.how_much, 0);
  console.log(`dutyroster app: ${f}: wasm = CLI (${w.status}, cost ${w.cost}, hard ${w.result.hard_units}, short ${short}, ${w.improvements} improvements), check and .xlsx identical; ${POLLS} polls in ${(ms / 1000).toFixed(1)} s`);
}

// wcnf and errors
const first = fs.readFileSync(path.join(fixtures, wards[0]), 'utf8');
const wc = call('wcnf', first, {});
const wtext = new TextDecoder().decode(wc.data);
if (!wtext.startsWith(`c satkit wcnf: ${wc.meta.vars} variables, ${wc.meta.hard} hard, ${wc.meta.soft} soft`)) fail('wcnf header: ' + wtext.slice(0, 80));
if (wtext.split('\n').filter((l) => /^(h|\d)/.test(l)).length !== wc.meta.hard + wc.meta.soft) fail('wcnf clause count');
for (const [op, input, opts] of [['solve', '{', {}], ['check', first, { rows: [] }], ['xlsx', 'null', {}], ['solve', '{"start":"2027-01-01"}', {}]]) {
  const r = call(op, input, opts).meta;
  if (!r.error) fail(`${op} on bad input should answer {"error"}`);
}
if (progressCalls === 0) fail('no progress reports reached the host');

// time limit: a clock-bounded solve of the tight ward ends on time
if (process.env.DUTYROSTER_TIMING !== '0') {
  const tight = fs.readFileSync(path.join(fixtures, 'ward-tight.json'), 'utf8');
  for (const seconds of [2]) {
    const t0 = performance.now();
    const r = call('solve', tight, { seconds }).meta;
    const ms = performance.now() - t0;
    if (ms > seconds * 1000 + 1500) fail(`a ${seconds} s limit took ${ms.toFixed(0)} ms`);
    console.log(`dutyroster app: ward-tight with a ${seconds} s limit: ${r.status}, cost ${r.cost}, ended after ${(ms / 1000).toFixed(2)} s, wasm memory ${ex.memory.buffer.byteLength >> 20} MB`);
  }
}
fs.rmSync(tmp, { recursive: true, force: true });
if (fails) { console.error(`dutyroster app: ${fails} failures`); process.exit(1); }
console.log(`dutyroster app: the engine in dist/dutyroster.html matches the CLI on ${wards.length} wards`);
