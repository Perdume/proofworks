// Runs the WASM engine and the glue exactly as they sit inside dist/zipfix.html
// (and checks the artifact edition carries the same engine), then compares
// with the zipfix CLI built from the same sources:
//   - op_fix on every fixture, both targets: byte-identical archives
//   - op_analyze: the same report JSON as `zipfix check --json`
//   - op_make on a folder with NFD names, junk and a collision: byte-identical
//     to `zipfix make`
// usage: node node_wasm.mjs <dist dir> <zipfix binary> <fixtures dir>
import fs from 'node:fs';
import path from 'node:path';
import os from 'node:os';
import { execFileSync } from 'node:child_process';

const [dist, cli, fixtures] = process.argv.slice(2);
const html = fs.readFileSync(path.join(dist, 'zipfix.html'), 'utf8');
const art = fs.readFileSync(path.join(dist, 'zipfix.artifact.html'), 'utf8');
const b64 = html.match(/const WASM_B64 = '([A-Za-z0-9+/=]+)'/)[1];
if (art.match(/const WASM_B64 = '([A-Za-z0-9+/=]+)'/)[1] !== b64) throw new Error('editions carry different engines');
const glue = html.slice(html.indexOf('/*GLUE*/'), html.indexOf('/*END GLUE*/'));
const { zipfixCall, zipfixPack } = new Function(glue + '\nreturn { zipfixCall, zipfixPack };')();
const ex = (await WebAssembly.instantiate(Buffer.from(b64, 'base64'), {})).instance.exports;

const tmp = fs.mkdtempSync(path.join(os.tmpdir(), 'zipfix-node-'));
let n = 0;
for (const f of fs.readdirSync(fixtures).filter((f) => f.endsWith('.zip')).sort()) {
  const src = fs.readFileSync(path.join(fixtures, f));
  for (const target of ['utf8', 'cp949']) {
    const { meta, data } = zipfixCall(ex, 'fix', new Uint8Array(src), { target });
    if (meta.error) throw new Error(`${f}: ${meta.error}`);
    const out = path.join(tmp, `${target}-${f}`);
    execFileSync(cli, ['fix', path.join(fixtures, f), '-o', out, ...(target === 'cp949' ? ['--cp949'] : [])], { stdio: 'pipe' });
    if (Buffer.compare(Buffer.from(data), fs.readFileSync(out)) !== 0) throw new Error(`${f} ${target}: WASM output differs from the CLI`);
    n++;
  }
  const { meta } = zipfixCall(ex, 'analyze', new Uint8Array(src), {});
  let cliJson;
  try { cliJson = execFileSync(cli, ['check', '--json', path.join(fixtures, f)], { stdio: 'pipe' }).toString(); }
  catch (e) { cliJson = e.stdout.toString(); }
  // The command line puts input, ok and findings (CLI.md) before the report.
  const { input, ok, findings, ...report } = JSON.parse(cliJson);
  if (input !== path.join(fixtures, f) || ok !== meta.clean || !Array.isArray(findings)) throw new Error(`${f}: CLI line without input, ok, findings`);
  if (JSON.stringify(meta) !== JSON.stringify(report)) throw new Error(`${f}: WASM report differs from the CLI`);
}
// make: a folder as a browser drop gives it
const dir = path.join(tmp, 'make', '보낼 자료');
const files = [['보낼 자료/1분기: 매출.xlsx', 'xlsx'], ['보낼 자료/.DS_Store', 'ds'], ['보낼 자료/사진/가족.jpg', 'jpg'], ['보낼 자료/사진/설명.txt', '설명 '.repeat(50)]];
for (const [p, d] of files) {
  const full = path.join(tmp, 'make', p.normalize('NFD'));
  fs.mkdirSync(path.dirname(full), { recursive: true });
  fs.writeFileSync(full, d);
  fs.utimesSync(full, 1767225600, 1767225600);
}
for (const d of [path.join(dir.normalize('NFD'), '사진'.normalize('NFD')), dir.normalize('NFD')]) fs.utimesSync(d, 1767225600, 1767225600);
const walk = (p, rel, out) => {
  const st = fs.statSync(p);
  if (st.isDirectory()) {
    out.push({ path: rel + '/', mtime: st.mtimeMs / 1000, data: new Uint8Array(0) });
    const kids = fs.readdirSync(p).sort((a, b) => Buffer.compare(Buffer.from(a), Buffer.from(b)));
    for (const k of kids) walk(path.join(p, k), rel + '/' + k, out);
  } else out.push({ path: rel, mtime: st.mtimeMs / 1000, data: new Uint8Array(fs.readFileSync(p)) });
};
const list = [];
walk(dir.normalize('NFD'), path.basename(dir).normalize('NFD'), list);
const made = zipfixCall(ex, 'make', zipfixPack(list), {});
if (made.meta.error) throw new Error(made.meta.error);
const outMake = path.join(tmp, 'made.zip');
execFileSync(cli, ['make', outMake, dir.normalize('NFD')], { stdio: 'pipe' });
if (Buffer.compare(Buffer.from(made.data), fs.readFileSync(outMake)) !== 0) throw new Error('make: WASM output differs from the CLI');
const names = made.meta.items.filter((i) => i.action !== 'drop').map((i) => i.name);
const want = ['보낼 자료/', '보낼 자료/1분기： 매출.xlsx', '보낼 자료/사진/', '보낼 자료/사진/가족.jpg', '보낼 자료/사진/설명.txt'];
if (JSON.stringify(names) !== JSON.stringify(want)) throw new Error('make names: ' + JSON.stringify(names));
// a broken input is a JSON error, not a trap
const bad = zipfixCall(ex, 'fix', new Uint8Array([1, 2, 3]), {});
if (!bad.meta.error) throw new Error('garbage accepted');
fs.rmSync(tmp, { recursive: true });
console.log(`app engine (dist/zipfix.html WASM + glue in Node ${process.version}): ${n} fixes byte-identical to the CLI, reports identical, make identical, garbage refused`);
