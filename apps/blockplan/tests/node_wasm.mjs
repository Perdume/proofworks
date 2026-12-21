// The engine inside dist/blockplan.html, run in Node, against the native CLI: the page's own
// inflater and DecompressionStream give the same WASM as zlib; three registrations in the
// three shapes (the page's example school as CSV, the same students as a pasted range with
// course names in the cells, and as a row per choice) read into the same projects; then for
// the example school the same counts before solving, the same plan (deterministic poll
// budget), the same check of it and byte-identical workbooks; WCNF, errors, and a 2 s time
// limit that ends on time.
// usage: node node_wasm.mjs DIST_DIR CLI_BIN
import fs from 'node:fs';
import path from 'node:path';
import os from 'node:os';
import zlib from 'node:zlib';
import { execFileSync } from 'node:child_process';

const [dist, bin] = process.argv.slice(2);
const html = fs.readFileSync(path.join(dist, 'blockplan.html'), 'utf8');
const part = (from, to) => html.slice(html.indexOf(from), html.indexOf(to));
const gz = Buffer.from(html.match(/const WASM_GZ_B64 = '([A-Za-z0-9+/=]+)'/)[1], 'base64');
const bpCall = new Function(part('/*GLUE*/', '/*END GLUE*/') + '\nreturn bpCall;')();
const gunzip = new Function(part('/*INFLATE*/', '/*END INFLATE*/') + '\nreturn gunzip;')();
const exampleCsv = new Function(part('function exampleCsv()', 'async function example()') + '\nreturn exampleCsv;')();

let fails = 0;
const fail = (msg) => { console.error('FAIL ' + msg); fails++; };
const same = (a, b) => JSON.stringify(a) === JSON.stringify(b);

// the engine: three ways to inflate it
const wasm = zlib.gunzipSync(gz);
let t0 = performance.now();
const mine = gunzip(new Uint8Array(gz));
const inflateMs = performance.now() - t0;
if (!Buffer.from(mine).equals(wasm)) fail('the page inflater gives other bytes than zlib');
if (typeof DecompressionStream === 'function') {
  const s = new Blob([gz]).stream().pipeThrough(new DecompressionStream('gzip'));
  if (!Buffer.from(await new Response(s).arrayBuffer()).equals(wasm)) fail('DecompressionStream gives other bytes than zlib');
}
for (const bad of [gz.subarray(0, gz.length - 9), Buffer.concat([gz.subarray(0, 40), Buffer.alloc(40, 0xff), gz.subarray(80)])]) {
  let threw = false;
  try { gunzip(new Uint8Array(bad)); } catch { threw = true; }
  if (!threw) fail('the page inflater accepted a broken stream');
}
console.log(`blockplan app: engine ${wasm.length.toLocaleString()} B stored as gzip ${gz.length.toLocaleString()} B; the page inflater = zlib = DecompressionStream (${inflateMs.toFixed(0)} ms)`);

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
const call = (op, input, opts) => bpCall(ex, op, typeof input === 'string' ? new TextEncoder().encode(input) : input, opts);
const tmp = fs.mkdtempSync(path.join(os.tmpdir(), 'blockplan-'));
const cli = (...args) => {
  try { return execFileSync(bin, args, { encoding: 'utf8', stdio: ['ignore', 'pipe', 'pipe'] }); }
  catch (e) { return e.stdout; } // exit 1 when choices are left out
};
const strip = (o) => { const { input, inputs, ok, findings, elapsed_ms, ...rest } = o; return rest; };

// registrations in three shapes, the same 192 students
const csv = exampleCsv();
const rows = csv.trim().split('\r\n').map((l) => l.split(','));
const courses = rows[0].slice(4);
const kids = rows.slice(1).map((r) => ({ id: `${r[0]}${r[1].padStart(2, '0')}${r[2].padStart(2, '0')}`, name: r[3], picks: courses.filter((_, i) => r[4 + i] === 'O') }));
const names = ['학번\t이름\t선택1\t선택2\t선택3\t선택4', ...kids.map((k) => [k.id, k.name, ...k.picks].join('\t'))].join('\n');
const perChoice = ['학번,이름,과목', ...kids.flatMap((k) => k.picks.map((c) => `${k.id},${k.name},${c}`))].join('\n');
const regs = [['example.csv', csv, 'marks'], ['pasted.tsv', names, 'names'], ['rows.csv', perChoice, 'rows']];
const TITLE = '예시 고등학교 2학년 선택과목';
const projects = [];
for (const [file, text, layout] of regs) {
  const f = path.join(tmp, file);
  fs.writeFileSync(f, text);
  const w = call('import', text, { rooms: 8, title: TITLE }).meta;
  const n = JSON.parse(cli('import', f, '--rooms', '8', '--title', TITLE, '--json'));
  if (w.error) { fail(`${file}: ${w.error}`); continue; }
  if (!same(w, strip(n))) fail(`${file}: import differs from the CLI`);
  if (w.registration.layout !== layout) fail(`${file}: read as ${w.registration.layout}, not ${layout}`);
  if (w.registration.students !== 192 || w.registration.choices !== 768) fail(`${file}: ${w.registration.students} students, ${w.registration.choices} choices`);
  projects.push(w.project);
}
// the three shapes are the same students with the same choices
const key = (p) => JSON.stringify(p.students.map((s) => [s.id, s.name ?? '', [...s.courses].sort()]).sort());
if (projects.length === 3 && !(key(projects[0]) === key(projects[1]) && key(projects[1]) === key(projects[2]))) fail('the three shapes give different students');
console.log(`blockplan app: example school read in three shapes (marks CSV, pasted names, a row per choice) = CLI import, 192 students, 768 choices`);

// the example school through every operation
const project = JSON.stringify(projects[0]);
const pf = path.join(tmp, 'project.json');
fs.writeFileSync(pf, project);
const b = call('bound', project).meta;
if (!same(b, strip(JSON.parse(cli('bound', pf, '--json'))))) fail('bound differs from the CLI');
const POLLS = 3000;
t0 = performance.now();
const w = call('solve', project, { polls: POLLS }).meta;
const ms = performance.now() - t0;
const n = JSON.parse(cli('solve', pf, '--polls', String(POLLS), '--json'));
if (w.error) fail(`solve: ${w.error}`);
else {
  if (!same(strip(w), strip(n))) fail(`solve differs from the CLI: wasm ${w.status}/${w.cost} native ${n.status}/${n.cost}`);
  const plan = { sections: w.result.plan.sections, dropped: w.result.plan.dropped };
  const planFile = path.join(tmp, 'plan.json');
  fs.writeFileSync(planFile, JSON.stringify(plan));
  const c = call('check', project, plan).meta;
  if (!same(c, strip(JSON.parse(cli('check', pf, planFile, '--json'))))) fail('check differs from the CLI');
  if (!same(c, w.result)) fail('check of the plan differs from the solve report');
  if (c.dropped.length !== w.cost) fail(`${c.dropped.length} choices explained for a cost of ${w.cost}`);
  // the workbook, with the title and notes the page adds
  const withNotes = { ...plan, title: TITLE, notes: [w.words, '두 번째 줄'] };
  const x = call('xlsx', project, withNotes);
  const nf = path.join(tmp, 'plan-notes.json');
  fs.writeFileSync(nf, JSON.stringify(withNotes));
  const out = path.join(tmp, 'cli.xlsx');
  cli('xlsx', pf, nf, '-o', out);
  if (!Buffer.from(x.data).equals(fs.readFileSync(out))) fail('workbook bytes differ from the CLI');
  if (x.meta.filename !== `${TITLE}.xlsx`) fail(`workbook named ${x.meta.filename}`);
  console.log(`blockplan app: example school: bound, solve (${w.status}, ${w.cost} left out, lower bound ${w.lower_bound}, ${w.result.plan.sections.length} sections; ${POLLS} polls in ${(ms / 1000).toFixed(1)} s), check and .xlsx = CLI`);
  // solving again from that plan (what the page does after pinning a course): never worse
  const again = call('solve', project, { polls: 1000, start: plan }).meta;
  const againCli = JSON.parse(cli('solve', pf, '--polls', '1000', '--start', planFile, '--json'));
  if (again.error) fail(`solve from a plan: ${again.error}`);
  else {
    if (!same(strip(again), strip(againCli))) fail(`solve from a plan differs from the CLI: wasm ${again.started}/${again.cost} native ${againCli.started}/${againCli.cost}`);
    if (again.started !== w.cost) fail(`began from ${again.started}, the plan leaves out ${w.cost}`);
    if (!(again.cost <= w.cost)) fail(`ended at ${again.cost}, worse than the start plan's ${w.cost}`);
    const fresh = call('solve', project, { polls: 1000, start: { sections: [{ course: '없는 과목', block: 'A', students: [] }] } }).meta;
    if (fresh.error || fresh.started !== null) fail(`a start plan that does not fit should be dropped: ${fresh.error || fresh.started}`);
    console.log(`blockplan app: solving again from that plan (1000 polls): began at ${again.started}, ended at ${again.cost} = CLI --start; a plan that does not fit is dropped`);
  }
}

// wcnf and errors
const wc = call('wcnf', project, {});
const wtext = new TextDecoder().decode(wc.data);
if (!wtext.startsWith('c ') || !wtext.includes(`${wc.meta.vars}`)) fail('wcnf header: ' + wtext.slice(0, 80));
if (wtext.split('\n').filter((l) => /^(h|\d)/.test(l)).length !== wc.meta.hard + wc.meta.soft) fail('wcnf clause count');
for (const [op, input, opts] of [['import', '', {}], ['import', 'PK\u0003\u0004broken', {}], ['bound', '{', {}], ['solve', '{"blocks": []}', {}], ['check', project, { sections: [{ course: '없는 과목', block: 'A' }] }], ['xlsx', 'null', {}]]) {
  const r = call(op, input, opts).meta;
  if (!r.error) fail(`${op} on bad input should answer {"error"}`);
  else if (!/[가-힣]/.test(r.error)) fail(`${op}: the error is not in Korean: ${r.error}`);
}
if (progressCalls === 0) fail('no progress reports reached the host');

// time limit: a clock-bounded solve ends on time
if (process.env.BLOCKPLAN_TIMING !== '0') {
  const t = performance.now();
  const r = call('solve', project, { seconds: 2 }).meta;
  const el = performance.now() - t;
  if (el > 3500) fail(`a 2 s limit took ${el.toFixed(0)} ms`);
  console.log(`blockplan app: example school with a 2 s limit: ${r.status}, ${r.cost} left out, ended after ${(el / 1000).toFixed(2)} s, wasm memory ${ex.memory.buffer.byteLength >> 20} MB`);
}
fs.rmSync(tmp, { recursive: true, force: true });
if (fails) { console.error(`blockplan app: ${fails} failures`); process.exit(1); }
console.log('blockplan app: the engine in dist/blockplan.html matches the CLI');
