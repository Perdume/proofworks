// Runs the WebAssembly engine and JS glue embedded in the committed pages
// (apps/surveyreport/dist/surveyreport.html and surveyreport.artifact.html) on
// the fixtures of crates/surveyreport/tests/data and compares with the native
// CLI: the columns the questions step shows, the analysis the preview shows,
// and the .hwpx, .docx and .xlsx bytes the page downloads.
//
//   node apps/surveyreport/tests/node_wasm.js SURVEYREPORT_BINARY [GATEDIR]
//
// With GATEDIR (research/surveyreport/gen.py output), the three 300-person
// surveys in their three shapes are compared too.
// No dependencies: Node 18+ built-ins only.
'use strict';
const assert = require('node:assert/strict');
const fs = require('node:fs');
const os = require('node:os');
const path = require('node:path');
const { execFileSync } = require('node:child_process');

const APP = path.join(__dirname, '..');
const DATA = path.join(APP, '..', '..', 'crates', 'surveyreport', 'tests', 'data');
const BIN = process.argv[2];
const GATE = process.argv[3];
assert.ok(BIN, 'usage: node_wasm.js SURVEYREPORT_BINARY [GATEDIR]');
const ANALYSIS = ['respondents', 'title', 'period', 'masked', 'excluded', 'questions', 'items', 'cross'];

function load(file) {
  const html = fs.readFileSync(path.join(APP, 'dist', file), 'utf8');
  const b64 = /const SURVEYREPORT_WASM_B64 = "([A-Za-z0-9+/=]*)";/.exec(html);
  const glue = /<script id="glue">([\s\S]*?)<\/script>/.exec(html);
  assert.ok(b64 && glue, file + ': engine or glue not found');
  return { html, wasm: Buffer.from(b64[1], 'base64'), glue: glue[1] };
}

async function engine(page) {
  const surveyreportGlue = new Function(page.glue + '\nreturn surveyreportGlue;')();
  const { instance } = await WebAssembly.instantiate(page.wasm, {});
  return surveyreportGlue(instance);
}

function cli(file, args) {
  try {
    return execFileSync(BIN, [file, ...args], { encoding: 'utf8', maxBuffer: 1 << 26 });
  } catch (e) {
    if (e.status === 1) return e.stdout;
    throw e;
  }
}

function check(call, label, file, by, tmp) {
  const bytes = new Uint8Array(fs.readFileSync(file));
  const args = ['--title', '시험 보고서', '--org', '가나초등학교', '--date', '2026-12-09'];
  if (by) args.push('--by', by);
  const out = ['hwpx', 'docx', 'xlsx'].map((x) => path.join(tmp, 'r.' + x));
  const want = JSON.parse(cli(file, ['--json', ...args, ...out.flatMap((o) => ['-o', o])]));
  const t0 = Date.now();
  const ins = call('inspect', bytes, {}).meta;
  assert.ok(!ins.error, label + ': ' + JSON.stringify(ins));
  assert.deepEqual(ins.questions, want.columns, label + ': columns = CLI');
  assert.equal(ins.respondents, want.respondents, label + ': respondents = CLI');
  const opts = { title: '시험 보고서', org: '가나초등학교', date: '2026-12-09' };
  if (by) opts.group = want.cross.group;
  const got = call('analyze', bytes, opts).meta;
  assert.ok(!got.error, label + ': ' + JSON.stringify(got));
  for (const k of ANALYSIS) assert.deepEqual(got[k], want[k], label + ': ' + k + ' = CLI');
  ['hwpx', 'docx', 'xlsx'].forEach((format, i) => {
    const r = call('report', bytes, Object.assign({ format }, opts));
    assert.ok(!r.meta.error, label + ': ' + JSON.stringify(r.meta));
    assert.ok(Buffer.from(r.data).equals(fs.readFileSync(out[i])), label + ': .' + format + ' = CLI');
    assert.equal(r.meta.masked, want.masked, label + ': masked count');
  });
  return { ms: Date.now() - t0, respondents: want.respondents, masked: want.masked };
}

(async () => {
  const tmp = fs.mkdtempSync(path.join(os.tmpdir(), 'surveyreport-'));
  try {
    for (const file of ['surveyreport.html', 'surveyreport.artifact.html']) {
      const page = load(file);
      assert.equal(page.html.includes('Content-Security-Policy'), file === 'surveyreport.html', file + ': CSP only in the standalone page');
      const call = await engine(page);
      const done = [];
      for (const f of ['survey_utf8.csv', 'survey_cp949.csv', 'survey.xlsx', 'survey_title_row.xlsx']) {
        check(call, file + ' ' + f, path.join(DATA, f), f === 'survey.xlsx' ? null : '학년', tmp);
        done.push(f);
      }
      // a broken file is a problem in words, not a crash
      const bad = call('inspect', new Uint8Array(fs.readFileSync(path.join(DATA, 'survey.xlsx')).subarray(0, 2000)), {}).meta;
      assert.ok(bad.error && /[가-힣]/.test(bad.message), file + ': broken .xlsx refused in words: ' + JSON.stringify(bad));
      let ms = 0;
      if (GATE) {
        for (const k of [1, 2, 3]) {
          for (const s of ['_utf8.csv', '_cp949.csv', '.xlsx']) {
            ms += check(call, file + ' survey' + k + s, path.join(GATE, 'survey' + k + s), '학년', tmp).ms;
            done.push('survey' + k + s);
          }
        }
      }
      console.log(`surveyreport app: ${file} engine = CLI (columns, analysis, .hwpx/.docx/.xlsx bytes) on ${done.length} files` +
        (GATE ? ` (3 surveys × 3 shapes, 300 respondents: ${(ms / 9).toFixed(0)} ms per file for inspect + analyze + 3 reports)` : ''));
    }
  } finally {
    fs.rmSync(tmp, { recursive: true, force: true });
  }
})().catch((e) => { console.error(e); process.exit(1); });
