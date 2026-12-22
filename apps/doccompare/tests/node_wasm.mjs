// Runs the WASM engine and the glue exactly as they sit inside dist/doccompare.html
// (and checks the artifact edition carries the same engine), then compares with the
// doccompare CLI built from the same sources:
//   - op_compare on every old x new fixture pair (DOCX, HWP, HWPX, ODT, PDF, TXT mixed):
//     the same JSON as `doccompare --json` after its input, ok and findings
//   - every option (spacing, number format, line breaks, moves, tracked changes rejected)
//     on a few pairs: the same JSON
//   - op_report and op_csv: byte-identical to `doccompare report --date` and `doccompare csv`
//   - pasted text gives the same changes as the same text in a file; a scanned PDF, a
//     locked PDF and a broken input are JSON errors that name the side, not traps
// usage: node node_wasm.mjs <dist dir> <doccompare binary> <fixtures dir>
import fs from 'node:fs';
import path from 'node:path';
import os from 'node:os';
import { execFileSync } from 'node:child_process';

const [dist, cli, fixtures] = process.argv.slice(2);
const html = fs.readFileSync(path.join(dist, 'doccompare.html'), 'utf8');
const art = fs.readFileSync(path.join(dist, 'doccompare.artifact.html'), 'utf8');
const b64 = html.match(/const WASM_B64 = '([A-Za-z0-9+/=]+)'/)[1];
if (art.match(/const WASM_B64 = '([A-Za-z0-9+/=]+)'/)[1] !== b64) throw new Error('editions carry different engines');
const glue = html.slice(html.indexOf('/*GLUE*/'), html.indexOf('/*END GLUE*/'));
if (art.slice(art.indexOf('/*GLUE*/'), art.indexOf('/*END GLUE*/')) !== glue) throw new Error('editions carry different glue');
const { dcCall, dcPack } = new Function(glue + '\nreturn { dcCall, dcPack };')();
const ex = (await WebAssembly.instantiate(Buffer.from(b64, 'base64'), {})).instance.exports;

const OLD = ['contract-v1.txt', 'contract-v1.docx', 'contract-v1-numbered.docx', 'contract-v1.hwpx', 'contract-v1.odt', 'contract-v1.hwp',
  'contract-v1.pdf'];
const NEW = ['contract-v2.txt', 'contract-v2.docx', 'contract-v2-lo.docx', 'contract-v2.hwpx', 'contract-v2.odt', 'contract-v2.hwp',
  'contract-v2.pdf', 'contract-v2-paged.pdf', 'contract-tracked.docx', 'contract-tracked.odt'];
const OPTIONS = [
  [{}, []],
  [{ ignore_space: false }, ['--exact']],
  [{ ignore_number_format: true }, ['--numbers']],
  [{ ignore_line_breaks: true }, ['--ignore-line-breaks']],
  [{ moves: false }, ['--no-moves']],
  [{ tracked: 'reject' }, ['--reject']],
];
const file = (f) => ({ name: f, data: new Uint8Array(fs.readFileSync(path.join(fixtures, f))) });
const run = (args) => {
  try { return execFileSync(cli, args, { stdio: 'pipe', maxBuffer: 1 << 28 }); }
  catch (e) { if (e.status === 1) return e.stdout; throw new Error(`${args.join(' ')}: exit ${e.status}: ${e.stderr}`); }
};
const tmp = fs.mkdtempSync(path.join(os.tmpdir(), 'doccompare-node-'));

function same(a, b, opts, flags) {
  const { meta } = dcCall(ex, 'compare', dcPack(file(a), file(b)), opts);
  if (meta.error) throw new Error(`${a} ${b}: ${meta.error}`);
  const pa = path.join(fixtures, a), pb = path.join(fixtures, b);
  const { input, ok, findings, ...report } = JSON.parse(run(['--json', ...flags, pa, pb]).toString());
  if (JSON.stringify(input) !== JSON.stringify([pa, pb]) || ok !== meta.same || !Array.isArray(findings)) throw new Error(`${a} ${b}: CLI line without input, ok, findings`);
  if (findings.reduce((s, f) => s + f.count, 0) !== meta.changes.length) throw new Error(`${a} ${b}: findings do not count the changes`);
  if (JSON.stringify(meta) !== JSON.stringify(report)) throw new Error(`${a} ${b} ${JSON.stringify(opts)}: WASM comparison differs from the CLI`);
  return meta;
}

let pairs = 0, optionRuns = 0, files = 0;
for (const a of OLD) for (const b of NEW) {
  const meta = same(a, b, {}, []);
  if (meta.changes.length !== 16 || meta.stats.key !== 12) throw new Error(`${a} ${b}: ${meta.changes.length} changes, ${meta.stats.key} key`);
  pairs++;
}
for (const [a, b] of [['contract-v1.docx', 'contract-v2.hwp'], ['contract-v1.txt', 'contract-v2.txt'], ['contract-v1.hwpx', 'contract-tracked.docx']]) {
  const seen = new Set();
  for (const [opts, flags] of OPTIONS.slice(1)) {
    seen.add(JSON.stringify(same(a, b, opts, flags).changes));
    optionRuns++;
  }
  if (seen.size < 3) throw new Error(`${a} ${b}: options change nothing`);
}
// tracked changes rejected = the old version
const rejected = same('contract-v1.docx', 'contract-tracked.docx', { tracked: 'reject' }, ['--reject']);
if (rejected.changes.length !== 0 || !rejected.notes.some((n) => n.includes('거부'))) throw new Error('reject: ' + JSON.stringify(rejected.notes));
optionRuns++;
// a Word file and its own PDF: equal, headers and footers left out on both sides (said)
const own = same('contract-v2-paged.docx', 'contract-v2-paged.pdf', {}, []);
if (own.changes.length !== 0 || own.notes.length !== 2) throw new Error('word vs its pdf: ' + JSON.stringify(own.notes));
pairs++;
// downloads
const date = '2026. 12. 9. 14:05';
for (const [a, b, opts, flags] of [
  ['contract-v1.docx', 'contract-v2.hwp', {}, []], ['contract-v1-numbered.docx', 'contract-v2.hwpx', {}, []],
  ['contract-v1.odt', 'contract-tracked.docx', { ignore_space: false }, ['--exact']], ['contract-v1.txt', 'contract-v2-lo.docx', { moves: false }, ['--no-moves']],
  ['contract-v1.hwp', 'contract-v1.hwpx', {}, []], ['contract-v1.pdf', 'contract-v2-paged.pdf', {}, []],
]) {
  const pa = path.join(fixtures, a), pb = path.join(fixtures, b);
  const rep = dcCall(ex, 'report', dcPack(file(a), file(b)), { ...opts, date });
  const outR = path.join(tmp, 'r.html');
  run(['report', ...flags, '--date', date, pa, pb, '-o', outR]);
  if (Buffer.compare(Buffer.from(rep.data), fs.readFileSync(outR)) !== 0) throw new Error(`${a} ${b}: report differs from the CLI`);
  const text = Buffer.from(rep.data).toString('utf8');
  if (/https?:|\/\/[a-z]|<script|src=|@import|url\(/i.test(text)) throw new Error(`${a} ${b}: report has an external address or script`);
  const csv = dcCall(ex, 'csv', dcPack(file(a), file(b)), opts);
  const outC = path.join(tmp, 'c.csv');
  run(['csv', ...flags, pa, pb, '-o', outC]);
  if (Buffer.compare(Buffer.from(csv.data), fs.readFileSync(outC)) !== 0) throw new Error(`${a} ${b}: CSV differs from the CLI`);
  if (rep.meta.changes !== csv.meta.changes) throw new Error('report and CSV count differently');
  files += 2;
}
// pasted text = the same text in a file (only the format differs)
const te = new TextEncoder();
const v1 = fs.readFileSync(path.join(fixtures, 'contract-v1.txt'), 'utf8');
const pasted = dcCall(ex, 'compare', dcPack({ name: '', pasted: true, data: te.encode(v1) }, file('contract-v2.docx')), {}).meta;
const filed = dcCall(ex, 'compare', dcPack(file('contract-v1.txt'), file('contract-v2.docx')), {}).meta;
if (pasted.a.format !== 'paste' || JSON.stringify(pasted.changes) !== JSON.stringify(filed.changes)) throw new Error('paste differs from the file');
// refusals: a scanned PDF on the new side, a locked PDF and a broken package on the old
// side, a broken call
const pdf = dcCall(ex, 'compare', dcPack(file('contract-v1.docx'), file('contract-scan.pdf')), {}).meta;
if (pdf.side !== 'b' || !pdf.error.includes('쪽이 모두 그림인 PDF')) throw new Error('pdf: ' + JSON.stringify(pdf));
const locked = dcCall(ex, 'compare', dcPack(file('contract-locked.pdf'), file('contract-v2.docx')), {}).meta;
if (locked.side !== 'a' || !locked.error.includes('암호')) throw new Error('locked pdf: ' + JSON.stringify(locked));
const zip = fs.readFileSync(path.join(fixtures, 'contract-v1.docx')).subarray(0, 2000);
const broken = dcCall(ex, 'compare', dcPack({ name: 'a.docx', data: new Uint8Array(zip) }, file('contract-v2.docx')), {}).meta;
if (broken.side !== 'a' || !broken.error) throw new Error('broken: ' + JSON.stringify(broken));
const bad = dcCall(ex, 'compare', new Uint8Array([1, 2, 3]), {}).meta;
if (!bad.error || bad.side !== null) throw new Error('garbage accepted');
fs.rmSync(tmp, { recursive: true });
console.log(`app engine (dist/doccompare.html WASM + glue in Node ${process.version}): ${pairs} fixture pairs and ${optionRuns} option runs = CLI JSON, ` +
  `${files} downloads byte-identical to the CLI, paste = file, scanned and locked PDFs and broken files refused with their side`);
