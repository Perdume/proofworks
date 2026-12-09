// Runs the WASM engine and the glue exactly as they sit inside dist/sheetform.html (and
// checks the artifact edition carries the same engine), then compares with the sheetform
// CLI built from the same sources:
//   - op_convert on every fixture pair: byte-identical files, the same report as
//     `sheetform convert --json`
//   - op_open / op_form: the same reports as `inspect --json` / `form --json`
//   - op_suggest: the same recipe as `sheetform suggest`
//   - op_check: every recipe file comes back in its own canonical text
//   - garbage in: a JSON error, not a trap
// usage: node node_wasm.mjs <dist dir> <sheetform binary> <fixtures dir>
import fs from 'node:fs';
import path from 'node:path';
import os from 'node:os';
import { execFileSync } from 'node:child_process';

const [dist, cli, fixtures] = process.argv.slice(2);
const html = fs.readFileSync(path.join(dist, 'sheetform.html'), 'utf8');
const art = fs.readFileSync(path.join(dist, 'sheetform.artifact.html'), 'utf8');
const b64 = html.match(/const WASM_B64 = '([A-Za-z0-9+/=]+)'/)[1];
if (art.match(/const WASM_B64 = '([A-Za-z0-9+/=]+)'/)[1] !== b64) throw new Error('editions carry different engines');
const glue = html.slice(html.indexOf('/*GLUE*/'), html.indexOf('/*END GLUE*/'));
const { sheetformCall } = new Function(glue + '\nreturn { sheetformCall };')();
const ex = (await WebAssembly.instantiate(Buffer.from(b64, 'base64'), {})).instance.exports;
const call = (op, bytes, opts) => sheetformCall(ex, op, new Uint8Array(bytes || []), opts);
const run = (args) => {
  try { return execFileSync(cli, args, { stdio: ['ignore', 'pipe', 'pipe'] }).toString(); }
  catch (e) { throw new Error(`${cli} ${args.join(' ')}: ${e.stderr}`); }
};
const same = (a, b, what) => { if (JSON.stringify(a) !== JSON.stringify(b)) throw new Error(`${what}: WASM and CLI differ\n${JSON.stringify(a).slice(0, 400)}\n${JSON.stringify(b).slice(0, 400)}`); };

// The command line puts input, ok and findings (CLI.md) before the report the page gets.
function report(line, input) {
  const { input: got, ok, findings, ...rest } = JSON.parse(line);
  if (got !== input || ok !== true || !Array.isArray(findings)) throw new Error(`${input}: CLI line without input, ok, findings`);
  return rest;
}
const tmp = fs.mkdtempSync(path.join(os.tmpdir(), 'sheetform-node-'));
const pairs = [['a-mall.xlsx', 'a-invoice'], ['a-mall.xlsx', 'a-upload'], ['b-legacy.csv', 'b-invoice'], ['b-legacy.csv', 'b-upload'], ['c-merged.xlsx', 'c-invoice'], ['c-merged.xlsx', 'c-upload']];
let files = 0;
for (const [src, name] of pairs) {
  const srcPath = path.join(fixtures, 'sources', src), recipePath = path.join(fixtures, 'recipes', name + '.json');
  const text = fs.readFileSync(recipePath, 'utf8');
  const checked = call('check', null, { text }).meta;
  if (checked.error) throw new Error(`${name}: ${checked.error}`);
  if (checked.text !== text.trimEnd()) throw new Error(`${name}: recipe does not round-trip through the WASM`);
  const { meta, data } = call('convert', fs.readFileSync(srcPath), { plan: checked.plan, write: true });
  if (meta.error) throw new Error(`${name}: ${meta.error}`);
  const out = path.join(tmp, `${name}.${meta.ext}`);
  const cliMeta = report(run(['convert', srcPath, recipePath, '-o', out, '--json']), srcPath);
  if (Buffer.compare(Buffer.from(data), fs.readFileSync(out)) !== 0) throw new Error(`${name}: WASM file differs from the CLI`);
  same(meta, cliMeta, `${name} report`);
  const preview = call('convert', fs.readFileSync(srcPath), { plan: checked.plan, write: false });
  if (preview.data.length !== 0 || preview.meta.ext !== null || preview.meta.rows !== meta.rows) throw new Error(`${name}: preview mode`);
  files++;
}
for (const src of ['a-mall.xlsx', 'a-mall-next.xlsx', 'b-legacy.csv', 'c-merged.xlsx']) {
  const p = path.join(fixtures, 'sources', src);
  same(call('open', fs.readFileSync(p), {}).meta, report(run(['inspect', p, '--json']), p), `${src} open`);
}
for (const f of ['invoice-form.xlsx', 'upload-form.csv']) {
  const p = path.join(fixtures, 'forms', f);
  const form = call('form', fs.readFileSync(p), {}).meta;
  same(form, report(run(['form', p, '--json']), p), `${f} form`);
  for (const src of ['a-mall.xlsx', 'b-legacy.csv', 'c-merged.xlsx']) {
    const sp = path.join(fixtures, 'sources', src);
    const headers = call('open', fs.readFileSync(sp), {}).meta.headers;
    const s = call('suggest', null, { source: headers, target: form.headers, sheet: form.sheet }).meta;
    same(s.plan, JSON.parse(run(['suggest', sp, p])), `${src} x ${f} suggest`);
  }
}
const ex1 = call('example', null, {}).meta;
if (!ex1.plan || !ex1.explain.includes('받는분')) throw new Error('example recipe');
for (const bad of [[], Buffer.from('PK\x03\x04garbage'), Buffer.from([0xd0, 0xcf, 0x11, 0xe0, 1, 2])]) {
  if (!call('open', bad, {}).meta.error) throw new Error('garbage accepted');
  if (!call('convert', bad, { plan: ex1.plan }).meta.error) throw new Error('garbage converted');
}
if (!call('check', null, { text: '{"sheetform":2}' }).meta.error) throw new Error('unknown version accepted');
if (!call('convert', fs.readFileSync(path.join(fixtures, 'sources', 'c-merged.xlsx')), { plan: ex1.plan }).meta.error.includes('없어요')) throw new Error('missing columns not reported');
fs.rmSync(tmp, { recursive: true });
console.log(`app engine (dist/sheetform.html WASM + glue in Node ${process.version}): ${files} files byte-identical to the CLI with identical reports; open, form, suggest, recipe round trip identical; garbage refused`);
