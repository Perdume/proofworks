// Runs the WASM engine and the glue exactly as they sit inside dist/mailmerge.html (and checks
// the artifact edition carries the same engine), then compares with the mailmerge CLI built
// from the same sources, on every fixture scenario:
//   - op_load: the same JSON as `mailmerge columns --json` (but the list's name)
//   - op_merge: the same report as `mailmerge check --json --opts` (but `input` and the
//     list's name), and its messages equal to the generator's expect.tsv
//   - op_merge with a target, for both targets and two option sets: byte-identical to
//     `mailmerge make --opts`
//   - op_merge with the file sent again (no op_load): the same bytes
//   - op_load with no input after a load: the kept list, another header row
// usage: node node_wasm.mjs <dist dir> <mailmerge binary> <fixtures dir>
import fs from 'node:fs';
import path from 'node:path';
import os from 'node:os';
import { execFileSync } from 'node:child_process';

const [dist, cliArg, fixtures] = process.argv.slice(2);
const cli = path.resolve(cliArg);
const html = fs.readFileSync(path.join(dist, 'mailmerge.html'), 'utf8');
const art = fs.readFileSync(path.join(dist, 'mailmerge.artifact.html'), 'utf8');
const b64 = html.match(/const WASM_B64 = '([A-Za-z0-9+/=]+)'/)[1];
if (art.match(/const WASM_B64 = '([A-Za-z0-9+/=]+)'/)[1] !== b64) throw new Error('editions carry different engines');
if (!html.includes("default-src 'none'") || art.includes('Content-Security-Policy')) throw new Error('CSP must be in the stand-alone edition only');
const glue = html.slice(html.indexOf('/*GLUE*/'), html.indexOf('/*END GLUE*/'));
const { mmCall } = new Function(glue + '\nreturn { mmCall };')();
const ex = (await WebAssembly.instantiate(Buffer.from(b64, 'base64'), {})).instance.exports;

const run = (args) => {
  try { return execFileSync(cli, args, { stdio: 'pipe', maxBuffer: 1 << 28 }); }
  catch (e) { if (e.status === 1) return e.stdout; throw new Error(`${args.join(' ')}: ${e.stderr}`); }
};
const unescape = (s) => s.replace(/\\(.)/g, (_, c) => (c === 'n' ? '\n' : c === 't' ? '\t' : c));
const same = (a, b) => JSON.stringify(a) === JSON.stringify(b);
const tmp = fs.mkdtempSync(path.join(os.tmpdir(), 'mailmerge-node-'));
const scenarios = fs.readdirSync(fixtures).filter((d) => fs.existsSync(path.join(fixtures, d, 'expect.tsv'))).sort();
let outputs = 0, messages = 0;
for (const s of scenarios) {
  const dir = path.join(fixtures, s);
  const name = fs.readdirSync(path.join(dir, 'in'))[0];
  const file = path.join(dir, 'in', name);
  const bytes = new Uint8Array(fs.readFileSync(file));
  const base = JSON.parse(fs.readFileSync(path.join(dir, 'opts.json'), 'utf8'));
  const load = mmCall(ex, 'load', bytes, { name });
  if (load.meta.error) throw new Error(`${s}: ${load.meta.error}`);
  const cliCols = JSON.parse(run(['columns', '--json', file]).toString());
  for (const k of ['ok', 'findings', 'input']) delete cliCols[k];
  cliCols.list.name = load.meta.list.name;
  if (!same(load.meta, cliCols)) throw new Error(`${s}: op_load differs from the CLI columns`);

  const report = mmCall(ex, 'merge', new Uint8Array(0), base).meta;
  if (report.error) throw new Error(`${s}: ${report.error}`);
  const cliReport = JSON.parse(run(['check', '--json', '--opts', JSON.stringify(base), file]).toString());
  if (cliReport.input !== file) throw new Error(`${s}: input`);
  delete cliReport.input;
  cliReport.list.name = report.list.name;
  if (!same(report, cliReport)) throw new Error(`${s}: op_merge report differs from the CLI check --json`);
  const want = fs.readFileSync(path.join(dir, 'expect.tsv'), 'utf8').trimEnd().split('\n').slice(1).map((l) => l.split('\t'));
  if (want.length !== report.messages.length) throw new Error(`${s}: ${report.messages.length} messages, want ${want.length}`);
  report.messages.forEach((m, i) => {
    const [line, to, kind, bytesN, , text] = want[i];
    if (m.line !== Number(line) || m.to !== unescape(to) || (m.kind || '') !== kind || m.bytes !== Number(bytesN) || m.text !== unescape(text)) {
      throw new Error(`${s} line ${line}: ${JSON.stringify(m)} differs from expect.tsv`);
    }
    messages++;
  });

  for (const extra of [{}, { fix_josa: !base.fix_josa, to: '' }]) {
    for (const target of ['xlsx', 'csv']) {
      const opts = { ...base, ...extra, target };
      const { meta, data } = mmCall(ex, 'merge', new Uint8Array(0), opts);
      if (meta.error) throw new Error(`${s} ${target}: ${meta.error}`);
      const out = path.join(tmp, 'out.' + target);
      run(['make', '--opts', JSON.stringify(opts), '-o', out, file]);
      if (Buffer.compare(Buffer.from(data), fs.readFileSync(out)) !== 0) throw new Error(`${s} ${target} ${JSON.stringify(extra)}: WASM output differs from the CLI`);
      if (meta.output.filename !== name.replace(/\.[^.]+$/, '') + ' 문구.' + target || meta.output.bytes !== data.length) throw new Error(`${s}: output description ${JSON.stringify(meta.output)}`);
      if (Object.keys(extra).length === 0) {
        const again = mmCall(ex, 'merge', bytes, { ...opts, name });
        if (Buffer.compare(Buffer.from(again.data), Buffer.from(data)) !== 0) throw new Error(`${s}: stateless call differs`);
      }
      outputs++;
    }
  }
  // the kept list, described again with another header row
  const relist = mmCall(ex, 'load', new Uint8Array(0), { header_row: 1 });
  if (relist.meta.error || relist.meta.list.header_row !== 1) throw new Error(`${s}: op_load without input`);
}
// a pasted table; an unreadable file is an error, not a trap
const pasted = mmCall(ex, 'load', new TextEncoder().encode('이름\t휴대폰\n김민수\t010-1234-5678\n'), { pasted: true });
if (pasted.meta.list.rows !== 1 || pasted.meta.phone_column !== '휴대폰') throw new Error('pasted table');
const bad = mmCall(ex, 'load', new TextEncoder().encode('PK\x03\x04 broken'), { name: 'x.xlsx' });
if (!bad.meta.error) throw new Error('a broken workbook should fail');
fs.rmSync(tmp, { recursive: true, force: true });
console.log(`mailmerge app: dist WASM = CLI on ${scenarios.length} reports, ${outputs} outputs (${scenarios.length} scenarios × 2 targets × 2 option sets); ${messages} messages = expect.tsv`);
