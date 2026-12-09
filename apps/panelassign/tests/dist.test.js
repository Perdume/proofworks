// Runs the WebAssembly engine and the JS glue embedded in the committed pages
// (apps/panelassign/dist/panelassign.html and panelassign.artifact.html) on the cases of
// golden.json (written by the native engine, crates/panelassign/tests/golden.rs): every
// answer and file must hash the same. Then the P35 and P31 numbers through the page's
// engine, the certificate check, the pages' promises (no external address, the CSP, size
// budget) and the time of the 1,000-applicant case.
//
//   node apps/panelassign/tests/dist.test.js [--wasm path/to/panelassign.wasm]
//
// No dependencies: Node 18+ built-ins only.
'use strict';
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');

const APP = path.join(__dirname, '..');
const DATA = path.join(APP, '..', '..', 'crates', 'panelassign', 'tests', 'data');
const args = process.argv.slice(2);
const wasmArg = args.indexOf('--wasm') >= 0 ? args[args.indexOf('--wasm') + 1] : null;

function load(file) {
  const html = fs.readFileSync(path.join(APP, 'dist', file), 'utf8');
  const b64 = /const WASM_B64 = '([A-Za-z0-9+/=]*)'/.exec(html);
  const glue = /function panelassignCall\(ex, op, bytes, opts\) \{[\s\S]*?\n\}\n/.exec(html);
  assert.ok(b64 && glue, file + ': engine or glue not found');
  return { html, wasm: Buffer.from(b64[1], 'base64'), glue: glue[0] };
}

function fnv(bytes) {
  let h = 0xcbf29ce484222325n;
  for (const b of bytes) { h ^= BigInt(b); h = (h * 0x100000001b3n) & 0xffffffffffffffffn; }
  return h.toString(16).padStart(16, '0');
}

let failures = 0, passed = 0;
async function test(name, f) {
  try { await f(); passed++; } catch (e) {
    failures++;
    console.log('FAIL ' + name + '\n  ' + String(e.stack || e).split('\n').slice(0, 8).join('\n  '));
  }
}

(async () => {
  const main = load('panelassign.html');
  const art = load('panelassign.artifact.html');
  const golden = JSON.parse(fs.readFileSync(path.join(__dirname, 'golden.json'), 'utf8'));
  const expected = JSON.parse(fs.readFileSync(path.join(DATA, 'expected.json'), 'utf8'));
  const wasm = wasmArg ? fs.readFileSync(wasmArg) : main.wasm;
  const call = new Function(main.glue + '\nreturn panelassignCall;')();
  const ex = (await WebAssembly.instantiate(wasm, {})).instance.exports;
  const run = (op, input) => {
    const bytes = input instanceof Uint8Array ? input : new TextEncoder().encode(typeof input === 'string' ? input : JSON.stringify(input));
    const r = call(ex, op, bytes, {});
    assert.ok(!r.meta.error, `${op}: ${r.meta.error}`);
    return r;
  };
  const table = (p) => run('read', new Uint8Array(fs.readFileSync(path.join(DATA, p)))).meta.rows;
  const panel400 = {
    applicants: table('p35-400/지원자.xlsx'), reviewers: table('p35-400/위원.xlsx'), conflicts: table('p35-400/제척.xlsx'), neighbors: table('p35-400/이웃분야.xlsx'),
    per: 3, same_org: true, policy: 'fit-first', title: '위원 배정 결과',
  };
  const unsolvable = {
    applicants: table('unsolvable/지원자.csv'), reviewers: table('unsolvable/위원.csv'), conflicts: table('unsolvable/제척.csv'), neighbors: [],
    per: 3, same_org: true, policy: 'fit-first', title: '위원 배정 결과',
  };
  const checkbox = {
    requests: table('slots-checkbox/신청.csv'), slots: table('slots-checkbox/시간.xlsx'), default_cap: 1, format: 'auto', policy: 'min-unassigned',
    title: '시간 배정 결과', notice: '{이름} 학부모님, 상담 시간은 {시간}입니다.',
  };
  const ranked = {
    requests: table('slots-ranked/신청.xlsx'), slots: table('slots-ranked/시간.csv'), default_cap: 1, format: 'auto', policy: 'rank-maximal',
    title: '시간 배정 결과', notice: '{이름}님, 면접 시간은 {시간}입니다.',
  };
  const cases = [
    ['p35-400', 'panel', panel400], ['p35-400.xlsx', 'panel_xlsx', panel400], ['p35-400.hwpx', 'panel_hwpx', panel400],
    ['unsolvable', 'panel', unsolvable], ['slots-checkbox', 'slots', checkbox], ['slots-checkbox.xlsx', 'slots_xlsx', checkbox], ['slots-ranked', 'slots', ranked],
  ];

  await test('golden: the page engine answers as the native one', () => {
    for (const [name, op, input] of cases) {
      const r = run(op, input);
      const h = r.data.length ? fnv(r.data) : fnv(new TextEncoder().encode(r.raw));
      assert.equal(h, golden[name], name);
    }
  });

  await test('P35 400 x 40 x 3 through the page engine: no empty seat, no score 0, score total = P35 flow', () => {
    const m = run('panel', panel400).meta;
    const e = expected.p35['400'];
    assert.equal(m.stats.missing, e.optimum.missing);
    assert.equal(m.stats.zero, e.optimum.zero);
    assert.equal(m.stats.score_sum, e.optimum.score_sum);
    assert.equal(m.greedy.score_sum, e.greedy.score_sum);
    assert.equal(m.greedy.missing, e.greedy.missing);
    assert.equal(m.load_min, e.cap);
    assert.equal(m.load_max, e.cap);
    for (const a of m.applicants) assert.equal(new Set(a.panel.map((x) => x[0])).size, 3, a.id);
  });

  await test('certificate: accepted as given, refused when a potential moves or a seat is dropped', () => {
    const m = run('panel', panel400).meta;
    const claim = { problem: panel400, assign: m.applicants.map((a) => a.panel.map((x) => x[0])), missing: m.applicants.map((a) => a.missing), potentials: m.cert.potentials };
    assert.equal(run('panel_verify', claim).meta.ok, true);
    let refused = false;
    for (let k = 0; k < m.cert.potentials.length && !refused; k++) {
      const pot = m.cert.potentials.slice();
      pot[k] = String(BigInt(pot[k]) - 1n);
      refused = !run('panel_verify', Object.assign({}, claim, { potentials: pot })).meta.ok;
    }
    assert.ok(refused, 'a moved potential is refused');
    const assign = claim.assign.map((a) => a.slice());
    assign[0].pop();
    assert.equal(run('panel_verify', Object.assign({}, claim, { assign })).meta.ok, false);
  });

  await test('unsolvable: B03 and why', () => {
    const m = run('panel', unsolvable).meta;
    assert.equal(m.unfilled.length, 1);
    assert.equal(m.applicants[m.unfilled[0].i].id, 'B03');
    assert.match(m.unfilled[0].reason, /2명뿐/);
  });

  await test('slots: checkbox answers and 1~3지망 = P31 flow', () => {
    const c = run('slots', checkbox).meta;
    assert.equal(c.format, 'checkbox');
    assert.equal(c.result.unassigned, expected.slots_checkbox.unassigned);
    assert.equal(c.first_come.unassigned, expected.slots_checkbox.first_come_unassigned);
    const r = run('slots', ranked).meta;
    assert.deepEqual(r.result.by_rank, expected.slots_ranked['rank-maximal'].by_rank);
    assert.equal(r.result.unassigned, expected.slots_ranked['rank-maximal'].unassigned);
    const v = run('slots_verify', { problem: checkbox, assign: c.people.map((p) => (p.slot === null ? [] : [p.slot])), missing: c.people.map((p) => (p.slot === null ? 1 : 0)), potentials: c.cert.potentials }).meta;
    assert.equal(v.ok, true);
  });

  await test('pages: CSP, no external address, budget, same engine in both editions', () => {
    assert.match(main.html, /<meta http-equiv="Content-Security-Policy" content="default-src 'none'/);
    assert.doesNotMatch(art.html, /Content-Security-Policy/);
    assert.doesNotMatch(main.html.replace('http-equiv', ''), /https?:\/\//);
    for (const p of [main, art]) assert.ok(Buffer.byteLength(p.html) <= 1_500_000, 'size budget');
    assert.ok(main.wasm.equals(art.wasm));
  });

  await test('time: 1,000 applicants x 60 reviewers x 2 in the page engine', () => {
    const p = {
      applicants: table('p35-1000/지원자.xlsx'), reviewers: table('p35-1000/위원.xlsx'), conflicts: table('p35-1000/제척.xlsx'), neighbors: table('p35-1000/이웃분야.xlsx'),
      per: 2, same_org: true, policy: 'fit-first',
    };
    const t0 = process.hrtime.bigint();
    const m = run('panel', p).meta;
    const ms = Number(process.hrtime.bigint() - t0) / 1e6;
    assert.equal(m.stats.score_sum, expected.p35['1000'].optimum.score_sum);
    assert.ok(ms < 5000, `${ms} ms`);
    console.log(`panelassign (node): 1,000 applicants in ${ms.toFixed(0)} ms (wasm ${(wasm.length / 1024).toFixed(0)} KiB${wasmArg ? ', fresh build' : ', committed page'})`);
  });

  console.log(`panelassign (node${wasmArg ? ', fresh wasm' : ''}): ${passed} passed, ${failures} failed`);
  process.exit(failures ? 1 : 0);
})();
