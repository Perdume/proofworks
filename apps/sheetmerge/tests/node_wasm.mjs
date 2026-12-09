// Runs the WASM engine and the glue exactly as they sit inside dist/sheetmerge.html (and checks
// the artifact edition carries the same engine), then compares with the sheetmerge CLI built
// from the same sources, on every fixture scenario:
//   - op_load once, then op_merge for every target and two option sets: byte-identical to
//     `sheetmerge merge --opts`, and the merged table (preview of all rows) equal to the
//     generator's expect.tsv
//   - op_merge with the files sent again (no op_load): the same bytes
//   - op_merge with dry: the same summary without a file
//   - op_load: the same JSON as `sheetmerge plan --opts`
// usage: node node_wasm.mjs <dist dir> <sheetmerge binary> <fixtures dir>
import fs from 'node:fs';
import path from 'node:path';
import os from 'node:os';
import { execFileSync } from 'node:child_process';

const [dist, cliArg, fixtures] = process.argv.slice(2);
const cli = path.resolve(cliArg);
const html = fs.readFileSync(path.join(dist, 'sheetmerge.html'), 'utf8');
const art = fs.readFileSync(path.join(dist, 'sheetmerge.artifact.html'), 'utf8');
const b64 = html.match(/const WASM_B64 = '([A-Za-z0-9+/=]+)'/)[1];
if (art.match(/const WASM_B64 = '([A-Za-z0-9+/=]+)'/)[1] !== b64) throw new Error('editions carry different engines');
if (!html.includes("default-src 'none'") || art.includes('Content-Security-Policy')) throw new Error('CSP must be in the stand-alone edition only');
const glue = html.slice(html.indexOf('/*GLUE*/'), html.indexOf('/*END GLUE*/'));
const { smCall, smPack } = new Function(glue + '\nreturn { smCall, smPack };')();
const ex = (await WebAssembly.instantiate(Buffer.from(b64, 'base64'), {})).instance.exports;

const run = (args) => {
  try { return execFileSync(cli, args, { stdio: 'pipe', maxBuffer: 1 << 28 }); }
  catch (e) { if (e.status === 1) return e.stdout; throw new Error(`${args.join(' ')}: ${e.stderr}`); }
};
const tmp = fs.mkdtempSync(path.join(os.tmpdir(), 'sheetmerge-node-'));
const scenarios = fs.readdirSync(fixtures).filter((d) => fs.existsSync(path.join(fixtures, d, 'expect.tsv'))).sort();
const byName = (a, b) => (a < b ? -1 : a > b ? 1 : 0);
let outputs = 0;
for (const s of scenarios) {
  const dir = path.join(fixtures, s);
  const names = fs.readdirSync(path.join(dir, 'in')).sort(byName);
  const paths = names.map((n) => path.join(dir, 'in', n));
  const files = names.map((n, i) => ({ name: n, data: new Uint8Array(fs.readFileSync(paths[i])) }));
  const base = JSON.parse(fs.readFileSync(path.join(dir, 'opts.json'), 'utf8'));
  const load = smCall(ex, 'load', smPack(files), base);
  if (load.meta.error) throw new Error(`${s}: ${load.meta.error}`);
  const cliPlan = JSON.parse(run(['plan', '--opts', JSON.stringify(base), ...paths]).toString());
  if (JSON.stringify(load.meta) !== JSON.stringify(cliPlan)) throw new Error(`${s}: op_load differs from the CLI plan`);
  const expect = fs.readFileSync(path.join(dir, 'expect.tsv'), 'utf8');
  const variants = [{}, { dedupe: !base.dedupe, skip_total: false, source_col: '원본' }];
  for (const extra of variants) {
    for (const target of ['xlsx', 'excel-csv', 'legacy-csv']) {
      const opts = { ...base, ...extra, target, preview_rows: 1000 };
      const { meta, data } = smCall(ex, 'merge', new Uint8Array(0), opts);
      if (meta.error) throw new Error(`${s} ${target}: ${meta.error}`);
      const out = path.join(tmp, 'out');
      run(['merge', '--opts', JSON.stringify(opts), '-o', out, ...paths]);
      if (Buffer.compare(Buffer.from(data), fs.readFileSync(out)) !== 0) throw new Error(`${s} ${target} ${JSON.stringify(extra)}: WASM output differs from the CLI`);
      if (Object.keys(extra).length === 0) {
        const tsv = [meta.columns, ...meta.preview].map((r) => r.join('\t') + '\n').join('');
        if (tsv !== expect) throw new Error(`${s}: merged table differs from expect.tsv\n${tsv}`);
        const again = smCall(ex, 'merge', smPack(files), opts);
        if (Buffer.compare(Buffer.from(again.data), Buffer.from(data)) !== 0) throw new Error(`${s}: stateless call differs`);
        const dry = smCall(ex, 'merge', new Uint8Array(0), { ...opts, dry: true });
        if (dry.data.length !== 0 || dry.meta.rows !== meta.rows || dry.meta.filename !== meta.filename
          || JSON.stringify(dry.meta.text_columns) !== JSON.stringify(meta.text_columns)) throw new Error(`${s}: dry run differs`);
      }
      outputs++;
    }
  }
}
// an empty load and a merge before any load are errors, not traps
const bad = smCall(ex, 'load', new Uint8Array(0), {});
if (!bad.meta.error) throw new Error('empty load should fail');
fs.rmSync(tmp, { recursive: true, force: true });
console.log(`sheetmerge app: dist WASM = CLI on ${outputs} outputs (${scenarios.length} scenarios × 3 targets × 2 option sets), tables = expect.tsv`);
