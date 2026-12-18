// Runs the WASM engine and the glue exactly as they sit inside dist/depositmatch.html (and
// checks the artifact edition carries the same engine), then compares with the depositmatch
// CLI built from the same sources:
//   - op_match on every statement x roster fixture: the same report as `--json`
//   - op_inspect: the same reports as `--inspect --json`
//   - op_xlsx / op_roster with decisions: byte-identical files to `-o` / `--roster-out`
//   - options (amount, fuzzy off, columns by hand): the same as `--opts`
//   - garbage in: a JSON error, not a trap
// usage: node node_wasm.mjs <dist dir> <depositmatch binary> <fixtures dir>
import fs from 'node:fs';
import path from 'node:path';
import os from 'node:os';
import { spawnSync } from 'node:child_process';

const [dist, cli, fixtures] = process.argv.slice(2);
const html = fs.readFileSync(path.join(dist, 'depositmatch.html'), 'utf8');
const art = fs.readFileSync(path.join(dist, 'depositmatch.artifact.html'), 'utf8');
const b64 = html.match(/const WASM_B64 = '([A-Za-z0-9+/=]+)'/)[1];
if (art.match(/const WASM_B64 = '([A-Za-z0-9+/=]+)'/)[1] !== b64) throw new Error('editions carry different engines');
const glue = html.slice(html.indexOf('/*GLUE*/'), html.indexOf('/*END GLUE*/'));
const { depositmatchCall } = new Function(glue + '\nreturn { depositmatchCall };')();
const ex = (await WebAssembly.instantiate(Buffer.from(b64, 'base64'), {})).instance.exports;
const pack = (a, b) => {
  const out = new Uint8Array(4 + a.length + b.length);
  new DataView(out.buffer).setUint32(0, a.length, true);
  out.set(a, 4);
  out.set(b, 4 + a.length);
  return out;
};
const call = (op, st, ro, opts) => depositmatchCall(ex, op, pack(st || [], ro || []), opts || {});
const F = (p) => path.join(fixtures, p);
const read = (p) => new Uint8Array(fs.readFileSync(F(p)));
const run = (args) => {
  const r = spawnSync(cli, args, { encoding: 'utf8' });
  if (r.status !== 0 && r.status !== 1) throw new Error(`${cli} ${args.join(' ')}: exit ${r.status}: ${r.stderr}`);
  return r.stdout;
};
const same = (a, b, what) => { if (JSON.stringify(a) !== JSON.stringify(b)) throw new Error(`${what}: WASM and CLI differ\n${JSON.stringify(a).slice(0, 600)}\n${JSON.stringify(b).slice(0, 600)}`); };

// The command line puts input, ok and findings (CLI.md) before the report the page gets.
function report(line, inputs) {
  const { input, ok, findings, ...rest } = JSON.parse(line);
  if (JSON.stringify(input) !== JSON.stringify(inputs) || typeof ok !== 'boolean' || !Array.isArray(findings)) throw new Error(`${inputs}: CLI line without input, ok, findings`);
  return rest;
}
const statements = ['statement.xlsx', 'statement-biff.xls', 'statement-html.xls', 'statement-2003.xls', 'statement-cp949.csv', 'statement-signed.csv', 'statement-utf16.txt'];
const rosters = ['roster.xlsx', 'roster-cp949.csv', 'roster-paste.txt'];
let reports = 0, files = 0;
for (const s of statements) {
  for (const r of rosters) {
    const { meta } = call('match', read(s), read(r));
    if (meta.error) throw new Error(`${s} + ${r}: ${meta.message}`);
    same(meta, report(run(['--json', F(s), F(r)]), [F(s), F(r)]), `${s} + ${r} match`);
    reports++;
  }
  same(call('inspect', read(s), null).meta, report(run(['--inspect', '--json', F(s)]), [F(s)]), `${s} inspect`);
  reports++;
}
for (const r of rosters.concat(['roster-names.txt'])) {
  const st = F('statement.xlsx');
  same(call('inspect', read('statement.xlsx'), read(r)).meta, report(run(['--inspect', '--json', st, F(r)]), [st, F(r)]), `${r} inspect`);
  reports++;
}
// decisions: files byte for byte
const tmp = fs.mkdtempSync(path.join(os.tmpdir(), 'depositmatch-node-'));
const decide = [[12, [10]], [13, [11]], [14, [12]], [16, [13]], [17, [14, 15]], [19, [17]], [21, [20]], [22, []]];
const opts = { decide: decide.map(([row, to]) => ({ row, to })) };
const flag = decide.map(([row, to]) => `${row}=${to.length ? to.join('+') : 0}`).join(',');
for (const s of ['statement-html.xls', 'statement.xlsx']) {
  const o1 = path.join(tmp, 'out.xlsx'), o2 = path.join(tmp, 'roster.xlsx');
  const line = run(['--json', '--decide', flag, '-o', o1, '--roster-out', o2, F(s), F('roster.xlsx')]);
  same(call('match', read(s), read('roster.xlsx'), opts).meta, report(line, [F(s), F('roster.xlsx')]), `${s} decided`);
  const x = call('xlsx', read(s), read('roster.xlsx'), opts);
  if (x.meta.name !== '입금 대조 결과.xlsx' || x.meta.bytes !== x.data.length) throw new Error('xlsx meta ' + JSON.stringify(x.meta));
  if (Buffer.compare(Buffer.from(x.data), fs.readFileSync(o1)) !== 0) throw new Error(`${s}: result workbook differs from the CLI`);
  const ro = call('roster', read(s), read('roster.xlsx'), opts);
  if (ro.meta.added !== 4 || ro.meta.name !== '명단(입금자명 추가).xlsx') throw new Error('roster meta ' + JSON.stringify(ro.meta));
  if (Buffer.compare(Buffer.from(ro.data), fs.readFileSync(o2)) !== 0) throw new Error(`${s}: roster copy differs from the CLI`);
  files += 2;
}
// options
for (const o of [{ amount: 50000 }, { fuzzy: false }, { statement: { header: 5, columns: { date: 0, in: 5, out: 4, who: 3, memo: -1 } } }]) {
  const roster = o.amount ? 'roster-names.txt' : 'roster.xlsx';
  const line = run(['--json', '--opts', JSON.stringify(o), F('statement.xlsx'), F(roster)]);
  same(call('match', read('statement.xlsx'), read(roster), o).meta, report(line, [F('statement.xlsx'), F(roster)]), `options ${JSON.stringify(o)}`);
  reports++;
}
// garbage
for (const bad of [[], Buffer.from('PK\x03\x04garbage'), Buffer.from([0xd0, 0xcf, 0x11, 0xe0, 1, 2]), Buffer.from('\x00\x01\x02')]) {
  const m = call('match', new Uint8Array(bad), read('roster.xlsx')).meta;
  if (!m.error || !m.message) throw new Error('garbage matched: ' + JSON.stringify(m).slice(0, 200));
  if (!call('inspect', new Uint8Array(bad), null).meta.statement?.error && bad.length) throw new Error('garbage inspected');
  if (!call('xlsx', new Uint8Array(bad), read('roster.xlsx')).meta.error) throw new Error('garbage workbook');
}
if (call('match', read('statement.xlsx'), read('roster.xlsx'), { decide: [{ row: 7, to: [4] }] }).meta.error !== 'input') throw new Error('bad decision accepted');
fs.rmSync(tmp, { recursive: true });
console.log(`app engine (dist/depositmatch.html WASM + glue in Node ${process.version}): ${reports} reports identical to the CLI, ${files} files byte-identical; garbage refused`);
