// Runs the WebAssembly engine and JS glue embedded in the committed pages
// (apps/pseudocheck/dist/pseudocheck.html and pseudocheck.artifact.html) on the
// fixtures of crates/pseudocheck/tests/data and compares with the native CLI:
// the risk and search JSON the page shows, and the .xlsx, .hwpx and .docx
// bytes it downloads.
//
//   node apps/pseudocheck/tests/node_wasm.js PSEUDOCHECK_BINARY [GATEDIR]
//
// With GATEDIR (gen.py output), the 10,000-person files are compared too.
// No dependencies: Node 18+ built-ins only.
'use strict';
const assert = require('node:assert/strict');
const fs = require('node:fs');
const os = require('node:os');
const path = require('node:path');
const { execFileSync } = require('node:child_process');

const APP = path.join(__dirname, '..');
const DATA = path.join(APP, '..', '..', 'crates', 'pseudocheck', 'tests', 'data');
const BIN = process.argv[2];
const GATE = process.argv[3];
assert.ok(BIN, 'usage: node_wasm.js PSEUDOCHECK_BINARY [GATEDIR]');

function load(file) {
  const html = fs.readFileSync(path.join(APP, 'dist', file), 'utf8');
  const b64 = /const PSEUDOCHECK_WASM_B64 = "([A-Za-z0-9+/=]*)";/.exec(html);
  const glue = /<script id="glue">([\s\S]*?)<\/script>/.exec(html);
  assert.ok(b64 && glue, file + ': engine or glue not found');
  return { html, wasm: Buffer.from(b64[1], 'base64'), glue: glue[1] };
}

async function engine(page) {
  const pseudocheckGlue = new Function(page.glue + '\nreturn pseudocheckGlue;')();
  const { instance } = await WebAssembly.instantiate(page.wasm, {});
  return pseudocheckGlue(instance);
}

function cli(file, args) {
  try {
    return JSON.parse(execFileSync(BIN, [file, '--json', ...args], { encoding: 'utf8', maxBuffer: 1 << 26 }));
  } catch (e) {
    if (e.status === 1) return JSON.parse(e.stdout);
    throw e;
  }
}

function cliFile(file, args, out) {
  try {
    execFileSync(BIN, [file, ...args, ...out], { stdio: 'ignore' });
  } catch (e) {
    if (e.status !== 1) throw e;
  }
}

async function check(call, label, file, opts, args, tmp) {
  const bytes = new Uint8Array(fs.readFileSync(file));
  const want = cli(file, args);
  const t0 = Date.now();
  const risk = call('risk', bytes, opts).meta;
  const search = call('search', bytes, opts).meta;
  const ms = Date.now() - t0;
  assert.ok(!risk.error && !search.error, JSON.stringify(risk.error ? risk : search));
  assert.deepEqual(search, want.search, label + ': search = CLI');
  assert.deepEqual(risk.risk, want.risk_report.risk, label + ': risk = CLI');
  assert.deepEqual(risk.risky, want.risk_report.risky, label + ': riskiest groups = CLI');
  assert.deepEqual(risk.unknown, want.risk_report.unknown, label + ': unread values = CLI');
  // choose candidate 2 (or 1) as the page does, download all three files
  const n = search.candidates.length >= 2 ? 2 : 1;
  const node = search.candidates[n - 1].node;
  const x = path.join(tmp, 'a.xlsx');
  const h = path.join(tmp, 'a.hwpx');
  const d = path.join(tmp, 'a.docx');
  cliFile(file, args, ['--apply', String(n), '-o', x, '--report', h]);
  cliFile(file, args, ['--apply', String(n), '--report', d]);
  const px = call('xlsx', bytes, Object.assign({}, opts, { node }));
  const ph = call('report', bytes, Object.assign({}, opts, { node, format: 'hwpx' }));
  const pd = call('report', bytes, Object.assign({}, opts, { node, format: 'docx' }));
  assert.deepEqual(Buffer.from(px.data), fs.readFileSync(x), label + ': .xlsx = CLI');
  assert.deepEqual(Buffer.from(ph.data), fs.readFileSync(h), label + ': .hwpx = CLI');
  assert.deepEqual(Buffer.from(pd.data), fs.readFileSync(d), label + ': .docx = CLI');
  const pv = call('preview', bytes, Object.assign({}, opts, { node })).meta;
  assert.equal(pv.removed, search.candidates[n - 1].suppressed, label + ': preview removed = candidate');
  return { cands: search.candidates.length, ms, rows: risk.risk.rows };
}

(async () => {
  const tmp = fs.mkdtempSync(path.join(os.tmpdir(), 'pseudocheck-'));
  const opts = { ref_date: '2026-12-01', k: 5, l: 2, suppress: 0.05 };
  const args = ['--ref-date', '2026-12-01', '--k', '5', '--l', '2', '--suppress', '0.05'];
  const big = { ref_date: '2026-12-01', k: 5, l: 2, suppress: 0.01 };
  const bigArgs = ['--ref-date', '2026-12-01', '--k', '5', '--l', '2', '--suppress', '0.01'];
  for (const file of ['pseudocheck.html', 'pseudocheck.artifact.html']) {
    const page = load(file);
    assert.equal(page.html.includes('Content-Security-Policy'), file === 'pseudocheck.html', file + ': CSP only in the standalone page');
    const call = await engine(page);
    const out = [];
    for (const f of ['records.xlsx', 'records_cp949.csv']) {
      const r = await check(call, file + ' ' + f, path.join(DATA, f), opts, args, tmp);
      out.push(`${f} ${r.cands} candidates`);
    }
    if (GATE) {
      for (const f of ['records.xlsx', 'records_cp949.csv']) {
        const r = await check(call, file + ' ' + f, path.join(GATE, f), big, bigArgs, tmp);
        out.push(`${r.rows.toLocaleString('en')}-person ${f} ${r.cands} candidates (risk + search ${r.ms} ms)`);
      }
    }
    console.log(`pseudocheck app: ${file} engine = CLI (risk, groups, unread values, candidates, .xlsx/.hwpx/.docx bytes): ${out.join(', ')}`);
  }
  fs.rmSync(tmp, { recursive: true, force: true });
})().catch((e) => { console.error(e); process.exit(1); });
