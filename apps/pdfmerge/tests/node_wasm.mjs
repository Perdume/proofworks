// Runs the WASM engine and the glue exactly as they sit inside dist/pdfmerge.html
// (and checks the artifact edition carries the same engine), then compares
// with the pdfmerge CLI built from the same sources:
//   - op_info on every fixture: the same JSON as `pdfmerge info --json`
//   - op_merge: every page of six files, and a card list with turns and
//     repeats: byte-identical PDFs
//   - op_split, three ways: byte-identical ZIPs (same time stamp given)
//   - op_plan / op_select: the parts and positions the CLI makes
//   - an encrypted file and garbage come back as JSON errors, not traps
// usage: node node_wasm.mjs <dist dir> <pdfmerge binary> <fixtures dir>
import fs from 'node:fs';
import path from 'node:path';
import os from 'node:os';
import { execFileSync } from 'node:child_process';

const [dist, cli, fixtures] = process.argv.slice(2);
const html = fs.readFileSync(path.join(dist, 'pdfmerge.html'), 'utf8');
const art = fs.readFileSync(path.join(dist, 'pdfmerge.artifact.html'), 'utf8');
const b64 = html.match(/const WASM_B64 = '([A-Za-z0-9+/=]+)'/)[1];
if (art.match(/const WASM_B64 = '([A-Za-z0-9+/=]+)'/)[1] !== b64) throw new Error('editions carry different engines');
const glue = html.slice(html.indexOf('/*GLUE*/'), html.indexOf('/*END GLUE*/'));
const { pdfmergeCall, pdfmergePack } = new Function(glue + '\nreturn { pdfmergeCall, pdfmergePack };')();
const ex = (await WebAssembly.instantiate(Buffer.from(b64, 'base64'), {})).instance.exports;
const run = (args) => {
  try { return execFileSync(cli, args, { stdio: 'pipe' }).toString(); } catch (e) { return e.stdout.toString(); }
};
const same = (a, b, what) => { if (Buffer.compare(Buffer.from(a), Buffer.from(b)) !== 0) throw new Error(what + ': WASM output differs from the CLI'); };
const tmp = fs.mkdtempSync(path.join(os.tmpdir(), 'pdfmerge-node-'));

let infos = 0;
for (const f of fs.readdirSync(fixtures).filter((f) => f.endsWith('.pdf')).sort()) {
  const { meta } = pdfmergeCall(ex, 'info', new Uint8Array(fs.readFileSync(path.join(fixtures, f))), {});
  // The CLI line adds "input" and "ok" (CLI.md); the report itself is the engine's.
  const { input, ok, ...want } = JSON.parse(run(['info', '--json', path.join(fixtures, f)]));
  if (ok !== !meta.error || input !== path.join(fixtures, f)) throw new Error(`${f}: CLI line ${input} ${ok}`);
  if (JSON.stringify(meta) !== JSON.stringify(want)) throw new Error(`${f}: info differs: ${JSON.stringify(meta)} vs ${JSON.stringify(want)}`);
  infos++;
}

const names = ['lo-portrait.pdf', 'lo-landscape.pdf', 'pypdf-mixed.pdf', 'xref-stream.pdf', 'incremental.pdf', 'bad-offsets.pdf'];
const paths = names.map((n) => path.join(fixtures, n));
const bytes = paths.map((p) => new Uint8Array(fs.readFileSync(p)));
const all = pdfmergeCall(ex, 'merge', pdfmergePack(bytes), { names });
if (all.meta.error) throw new Error(all.meta.error);
execFileSync(cli, ['merge', '-o', path.join(tmp, 'all.pdf'), ...paths]);
same(all.data, fs.readFileSync(path.join(tmp, 'all.pdf')), 'merge all');
if (all.meta.pages !== 18 || all.meta.name !== 'lo-portrait 외 5개 (합침).pdf') throw new Error('merge meta ' + JSON.stringify(all.meta));

// cards: file:page@turn (1-based), the CLI's --plan
const plan = '3:5@90,1:1,5:2@-90,4:1,4:3@180,1:1@270,6:2,2:2,3:3';
const picks = plan.split(',').map((it) => { const [fp, t] = it.split('@'); const [f, p] = fp.split(':'); return [f - 1, p - 1, +(t || 0)]; });
const m = pdfmergeCall(ex, 'merge', pdfmergePack(bytes), { picks, names });
execFileSync(cli, ['merge', '-o', path.join(tmp, 'plan.pdf'), '--plan', plan, ...paths]);
same(m.data, fs.readFileSync(path.join(tmp, 'plan.pdf')), 'merge plan');

let splits = 0;
for (const [mode, extra, opt] of [['every', ['--every', '4'], { split: 'every', n: 4 }], ['ranges', ['--ranges', '9-7, 1-3, 5, 2~4'], { split: 'ranges', ranges: '9-7, 1-3, 5, 2~4' }], ['single', ['--single'], { split: 'single' }]]) {
  const s = pdfmergeCall(ex, 'split', pdfmergePack(bytes), { picks, ...opt, base: '증빙 묶음.pdf', mtime: 1765000000 });
  if (s.meta.error) throw new Error(s.meta.error);
  const out = path.join(tmp, mode + '.zip');
  const { ok, output, ...cliJson } = JSON.parse(run(['split', '--plan', plan, ...paths, ...extra, '--base', '증빙 묶음.pdf', '--mtime', '1765000000', '-o', out, '--json']));
  if (ok !== true || output !== out) throw new Error(`split ${mode}: CLI line ${ok} ${output}`);
  same(s.data, fs.readFileSync(out), 'split ' + mode);
  if (JSON.stringify(s.meta) !== JSON.stringify(cliJson)) throw new Error('split meta ' + mode);
  const p = pdfmergeCall(ex, 'plan', new Uint8Array(0), { ...opt, count: picks.length, base: '증빙 묶음.pdf' });
  if (JSON.stringify(p.meta.parts.map((x) => [x.name, x.positions])) !== JSON.stringify(cliJson.parts.map((x) => [x.name, x.positions]))) throw new Error('plan differs ' + mode);
  splits += s.meta.parts.length;
}
const sel = pdfmergeCall(ex, 'select', new Uint8Array(0), { count: 10, ranges: '1-3, 8-, ５' }).meta;
if (JSON.stringify(sel.positions) !== '[1,2,3,8,9,10,5]') throw new Error('select ' + JSON.stringify(sel));
const past = pdfmergeCall(ex, 'select', new Uint8Array(0), { count: 4, ranges: '2-6' }).meta;
if (past.code !== 'range-past' || past.page !== 6 || past.count !== 4) throw new Error('select past ' + JSON.stringify(past));

const enc = new Uint8Array(fs.readFileSync(path.join(fixtures, 'encrypted.pdf')));
const e1 = pdfmergeCall(ex, 'merge', pdfmergePack([bytes[0], enc]), { picks: [[0, 0, 0], [1, 0, 0]] }).meta;
if (e1.code !== 'encrypted' || e1.file !== 1) throw new Error('encrypted ' + JSON.stringify(e1));
for (const junk of [new Uint8Array([1, 2, 3]), new Uint8Array(0), new TextEncoder().encode('%PDF-1.7\n' + '['.repeat(5000))]) {
  if (!pdfmergeCall(ex, 'info', junk, {}).meta.error) throw new Error('garbage accepted');
  if (!pdfmergeCall(ex, 'merge', junk, {}).meta.error) throw new Error('garbage pack accepted');
}
fs.rmSync(tmp, { recursive: true });
console.log(`app engine (dist/pdfmerge.html WASM + glue in Node ${process.version}): ${infos} info reports = CLI, 2 merges byte-identical, ${splits} split parts in 3 ZIPs byte-identical, plan/select = CLI, encrypted and garbage refused as JSON`);
