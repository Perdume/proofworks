// Runs the WASM engine and the glue exactly as they sit inside dist/apidata.html (and checks
// the artifact edition carries the same engine), then compares with the apidata CLI built
// from the same sources, on every fixture scenario:
//   - op_load: the same summary as `apidata convert --json --opts` with dry
//   - op_load once, then op_convert for both targets and two option sets: byte-identical to
//     `apidata convert --opts`, the same summary as its --json line, and (first set) the
//     table shown (preview of all rows) equal to the generator's expect.tsv
//   - op_convert with the files sent again (no op_load): the same bytes
//   - op_convert with dry: the same summary without a file
// usage: node node_wasm.mjs <dist dir> <apidata binary> <fixtures dir>
import fs from 'node:fs';
import path from 'node:path';
import os from 'node:os';
import { execFileSync } from 'node:child_process';

const [dist, cliArg, fixtures] = process.argv.slice(2);
const cli = path.resolve(cliArg);
const html = fs.readFileSync(path.join(dist, 'apidata.html'), 'utf8');
const art = fs.readFileSync(path.join(dist, 'apidata.artifact.html'), 'utf8');
const b64 = html.match(/const WASM_B64 = '([A-Za-z0-9+/=]+)'/)[1];
if (art.match(/const WASM_B64 = '([A-Za-z0-9+/=]+)'/)[1] !== b64) throw new Error('editions carry different engines');
if (!html.includes("default-src 'none'") || art.includes('Content-Security-Policy')) throw new Error('CSP must be in the stand-alone edition only');
const glue = html.slice(html.indexOf('/*GLUE*/'), html.indexOf('/*END GLUE*/'));
const { smCall, smPack } = new Function(glue + '\nreturn { smCall, smPack };')();
const wasm = Buffer.from(b64, 'base64');
const ex = (await WebAssembly.instantiate(wasm, {})).instance.exports;

// the CLI in the scenario's in/ folder, so file names match the page's
const run = (cwd, args) => {
  try { return execFileSync(cli, args, { cwd, stdio: 'pipe', maxBuffer: 1 << 28 }); }
  catch (e) { if (e.status === 1) return e.stdout; throw new Error(`${args.join(' ')}: ${e.stderr}`); }
};
const esc = (s) => s.replace(/\\/g, '\\\\').replace(/\t/g, '\\t').replace(/\r/g, '\\r').replace(/\n/g, '\\n');
const tmp = fs.mkdtempSync(path.join(os.tmpdir(), 'apidata-node-'));
const scenarios = fs.readdirSync(fixtures).filter((d) => fs.existsSync(path.join(fixtures, d, 'expect.tsv'))).sort();
const byName = (a, b) => (a < b ? -1 : a > b ? 1 : 0);
let outputs = 0, summaries = 0;
for (const s of scenarios) {
  const dir = path.join(fixtures, s);
  const cwd = path.join(dir, 'in');
  const names = fs.readdirSync(cwd).sort(byName);
  const files = names.map((n) => ({ name: n, data: new Uint8Array(fs.readFileSync(path.join(cwd, n))) }));
  const base = JSON.parse(fs.readFileSync(path.join(dir, 'opts.json'), 'utf8'));
  const load = smCall(ex, 'load', smPack(files), { ...base, preview_rows: 50 });
  if (load.meta.error) throw new Error(`${s}: ${load.meta.error}`);
  if (load.data.length) throw new Error(`${s}: op_load wrote a file`);
  const cliLoad = run(cwd, ['convert', '--json', '--opts', JSON.stringify({ ...base, preview_rows: 50, dry: true }), ...names]).toString();
  if (JSON.stringify(load.meta) !== JSON.stringify(JSON.parse(cliLoad))) throw new Error(`${s}: op_load differs from the CLI\n${JSON.stringify(load.meta)}\n${cliLoad}`);
  summaries++;
  const expect = fs.readFileSync(path.join(dir, 'expect.tsv'), 'utf8');
  const cols = load.meta.columns;
  const numberCol = cols.find((c) => c.kind === 'number');
  const variants = [{}, {
    arrays: base.arrays === 'explode' ? 'index' : 'explode',
    drops: cols.length > 1 ? [cols[cols.length - 1].name] : [],
    as_text: numberCol ? [numberCol.name] : [],
  }];
  for (const extra of variants) {
    for (const target of ['xlsx', 'csv']) {
      const opts = { ...base, ...extra, target, preview_rows: 1000 };
      const { meta, data } = smCall(ex, 'convert', new Uint8Array(0), opts);
      if (meta.error) throw new Error(`${s} ${target}: ${meta.error}`);
      const out = path.join(tmp, 'out');
      fs.rmSync(out, { force: true });
      const line = run(cwd, ['convert', '--json', '--opts', JSON.stringify(opts), '-o', out, ...names]).toString();
      if (JSON.stringify(meta) !== JSON.stringify(JSON.parse(line))) throw new Error(`${s} ${target} ${JSON.stringify(extra)}: summary differs from the CLI`);
      const cliBytes = fs.existsSync(out) ? fs.readFileSync(out) : Buffer.alloc(0);
      if (Buffer.compare(Buffer.from(data), cliBytes) !== 0) throw new Error(`${s} ${target} ${JSON.stringify(extra)}: WASM output differs from the CLI`);
      if (!data.length) throw new Error(`${s} ${target}: no file`);
      if (Object.keys(extra).length === 0) {
        const tsv = [meta.columns.map((c) => c.name), ...meta.preview].map((r) => r.map(esc).join('\t') + '\n').join('');
        if (tsv !== expect) throw new Error(`${s}: table differs from expect.tsv\n${tsv}`);
        const again = smCall(ex, 'convert', smPack(files), opts);
        if (Buffer.compare(Buffer.from(again.data), Buffer.from(data)) !== 0) throw new Error(`${s}: stateless call differs`);
        const dry = smCall(ex, 'convert', new Uint8Array(0), { ...opts, dry: true });
        if (dry.data.length !== 0 || dry.meta.rows !== meta.rows || dry.meta.filename !== meta.filename
          || JSON.stringify(dry.meta.columns) !== JSON.stringify(meta.columns)) throw new Error(`${s}: dry run differs`);
      }
      outputs++;
    }
  }
}
// an empty load, broken packing and a convert before any load are errors, not traps
const bad = smCall(ex, 'load', new Uint8Array(0), {});
if (!bad.meta.error) throw new Error('empty load should fail');
const broken = smCall(ex, 'convert', new Uint8Array([9, 0, 0, 0, 65]), {});
if (!broken.meta.error) throw new Error('broken packing should fail');
const fresh = (await WebAssembly.instantiate(wasm, {})).instance.exports;
const early = smCall(fresh, 'convert', new Uint8Array(0), {});
if (!early.meta.error) throw new Error('convert before load should fail');
fs.rmSync(tmp, { recursive: true, force: true });
console.log(`apidata app: dist WASM = CLI on ${outputs} outputs (${scenarios.length} scenarios × 2 targets × 2 option sets) and ${summaries} load summaries, tables = expect.tsv`);
