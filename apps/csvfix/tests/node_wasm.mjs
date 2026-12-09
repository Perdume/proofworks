// Runs the WASM engine and the glue exactly as they sit inside dist/csvfix.html (and checks
// the artifact edition carries the same engine), then compares with the csvfix CLI built
// from the same sources:
//   - op_convert on every fixture, every target (and with every option on): byte-identical
//   - op_convert of several files at once (one workbook / one ZIP): byte-identical
//   - op_analyze: the same report as `csvfix check --json`
// usage: node node_wasm.mjs <dist dir> <csvfix binary> <fixtures dir>
import fs from 'node:fs';
import path from 'node:path';
import os from 'node:os';
import { execFileSync } from 'node:child_process';

const [dist, cliArg, fixtures] = process.argv.slice(2);
const cli = path.resolve(cliArg);
const html = fs.readFileSync(path.join(dist, 'csvfix.html'), 'utf8');
const art = fs.readFileSync(path.join(dist, 'csvfix.artifact.html'), 'utf8');
const b64 = html.match(/const WASM_B64 = '([A-Za-z0-9+/=]+)'/)[1];
if (art.match(/const WASM_B64 = '([A-Za-z0-9+/=]+)'/)[1] !== b64) throw new Error('editions carry different engines');
if (!html.includes("default-src 'none'") || art.includes('Content-Security-Policy')) throw new Error('CSP must be in the stand-alone edition only');
const glue = html.slice(html.indexOf('/*GLUE*/'), html.indexOf('/*END GLUE*/'));
const { csvfixCall, csvfixPack } = new Function(glue + '\nreturn { csvfixCall, csvfixPack };')();
const ex = (await WebAssembly.instantiate(Buffer.from(b64, 'base64'), {})).instance.exports;

const run = (args) => {
  try { return execFileSync(cli, args, { stdio: 'pipe', maxBuffer: 1 << 28 }); }
  catch (e) { if (e.status === 1) return e.stdout; throw new Error(`${args.join(' ')}: ${e.stderr}`); }
};
const tmp = fs.mkdtempSync(path.join(os.tmpdir(), 'csvfix-node-'));
const names = fs.readdirSync(fixtures).filter((f) => !f.endsWith('.expect')).sort();
const variants = [
  ['xlsx', {}, []], ['excel-csv', {}, []], ['legacy-csv', {}, []], ['web-csv', {}, []],
  ['excel-csv', { formula_guard: true, trim: true, nfc: false }, ['--formula-guard', '--trim', '--no-nfc']],
  ['legacy-csv', { fallback: 'ncr' }, ['--fallback', 'ncr']],
];
let outputs = 0, reports = 0;
for (const f of names) {
  const p = path.join(fixtures, f);
  const src = new Uint8Array(fs.readFileSync(p));
  for (const [target, opts, flags] of variants) {
    const { meta, data } = csvfixCall(ex, 'convert', csvfixPack([{ name: f, data: src }]), { target, ...opts });
    if (meta.error) throw new Error(`${f}: ${meta.error}`);
    const out = path.join(tmp, 'out');
    run(['convert', '--to', target, ...flags, '-o', out, p]);
    if (Buffer.compare(Buffer.from(data), fs.readFileSync(out)) !== 0) throw new Error(`${f} ${target} ${flags}: WASM output differs from the CLI`);
    outputs++;
  }
  for (const target of ['xlsx', 'legacy-csv']) {
    const { meta } = csvfixCall(ex, 'analyze', src, { name: p, target });
    // The CLI line leads with the shared fields (CLI.md), then the report.
    const { input, ok, findings, ...cliJson } = JSON.parse(run(['check', '--json', '--to', target, p]).toString());
    if (input !== p || typeof ok !== 'boolean' || !Array.isArray(findings)) throw new Error(`${f}: CLI line lacks input/ok/findings`);
    if (JSON.stringify(meta) !== JSON.stringify(cliJson)) throw new Error(`${f}: WASM report differs from the CLI`);
    reports++;
  }
}
// several files at once
const many = ['customers-utf8.csv', 'customers-cp949.csv', 'tabs.tsv', 'semicolon.csv'];
for (const target of ['xlsx', 'excel-csv']) {
  const { meta, data } = csvfixCall(ex, 'convert', csvfixPack(many.map((n) => ({ name: n, data: new Uint8Array(fs.readFileSync(path.join(fixtures, n))) }))), { target });
  const out = path.join(tmp, 'many');
  const cwd = process.cwd();
  process.chdir(fixtures);
  try { run(['convert', '--to', target, '-o', out, ...many]); } finally { process.chdir(cwd); }
  if (Buffer.compare(Buffer.from(data), fs.readFileSync(out)) !== 0) throw new Error(`several files as ${target}: WASM output differs from the CLI`);
  if (!meta.filename.startsWith('customers-utf8 외 3개')) throw new Error(meta.filename);
  outputs++;
}
fs.rmSync(tmp, { recursive: true, force: true });
console.log(`csvfix app: dist WASM = CLI on ${outputs} outputs (${names.length} fixtures × ${variants.length} settings + 2 multi-file) and ${reports} reports`);
