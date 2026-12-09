// Runs the WebAssembly engine and the JS glue embedded in the committed pages
// (apps/clubassign/dist/clubassign.html and clubassign.artifact.html) on the cases of
// golden.json (written by the native engine, crates/clubassign/tests/golden.rs): every
// answer and file must hash the same. Then the P31 numbers in three survey formats through
// the page's engine, the certificate sheet handed back, the pages' promises (no external
// address, the CSP, size budget) and the time of a 5,000-student survey.
//
//   node apps/clubassign/tests/dist.test.js [--wasm path/to/clubassign.wasm]
//
// No dependencies: Node 18+ built-ins only.
'use strict';
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');

const APP = path.join(__dirname, '..');
const DATA = path.join(APP, '..', '..', 'crates', 'clubassign', 'tests', 'data');
const args = process.argv.slice(2);
const wasmArg = args.indexOf('--wasm') >= 0 ? args[args.indexOf('--wasm') + 1] : null;
const SEED = '2026-03-05 담당 1234';

function load(file) {
  const html = fs.readFileSync(path.join(APP, 'dist', file), 'utf8');
  const b64 = /const WASM_B64 = '([A-Za-z0-9+/=]*)'/.exec(html);
  const glue = /function clubassignCall\(ex, op, bytes, opts\) \{[\s\S]*?\n\}\n/.exec(html);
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
  const main = load('clubassign.html');
  const art = load('clubassign.artifact.html');
  const golden = JSON.parse(fs.readFileSync(path.join(__dirname, 'golden.json'), 'utf8'));
  const expected = JSON.parse(fs.readFileSync(path.join(DATA, 'expected.json'), 'utf8'));
  const wasm = wasmArg ? fs.readFileSync(wasmArg) : main.wasm;
  const call = new Function(main.glue + '\nreturn clubassignCall;')();
  const ex = (await WebAssembly.instantiate(wasm, {})).instance.exports;
  const enc = (x) => (x instanceof Uint8Array ? x : new TextEncoder().encode(typeof x === 'string' ? x : JSON.stringify(x)));
  const run = (op, input) => {
    const r = call(ex, op, enc(input), {});
    assert.ok(!r.meta.error, `${op}: ${r.meta.error}`);
    return r;
  };
  const table = (p) => run('read', new Uint8Array(fs.readFileSync(path.join(DATA, p)))).meta.rows;
  const p31 = (file, policy) => ({ survey: table('p31-600/' + file), caps: table('p31-600/정원.csv'), policy, seed: SEED, title: '2026 동아리 배정' });
  const google = p31('희망-구글.csv', 'min-unassigned');
  const cp949 = p31('희망-cp949.csv', 'rank-maximal');
  const cond = {
    survey: table('cond-120/희망.xlsx'), caps: table('cond-120/정원.xlsx'), fixed: table('cond-120/고정.csv'), forbid: table('cond-120/작년.xlsx'),
    priority: '3,2,1', policy: 'min-unassigned', seed: SEED, title: '방과후 배정',
  };
  const cases = [
    ['p31-google.inspect', 'inspect', google], ['p31-google', 'solve', google], ['p31-google.xlsx', 'xlsx', google],
    ['p31-google.hwpx', 'hwpx', google], ['p31-google.csv', 'csv', google], ['p31-cp949', 'solve', cp949], ['p31-cp949.xlsx', 'xlsx', cp949],
    ['cond-120', 'solve', cond], ['cond-120.xlsx', 'xlsx', cond],
  ];

  await test('golden: the page engine answers as the native one', () => {
    for (const [name, op, input] of cases) {
      const r = run(op, input);
      const h = r.data.length ? fnv(r.data) : fnv(new TextEncoder().encode(r.raw));
      assert.equal(h, golden[name], name);
      if (op === 'xlsx') {
        const v = run('verify', r.data);
        assert.equal(v.meta.verdict, 'best', name + ': ' + v.meta.message);
        assert.equal(fnv(new TextEncoder().encode(v.raw)), golden[name + '.verify'], name + '.verify');
      }
    }
  });

  await test('P31 600 x 25 through the page engine: three formats, both policies = P31 flow', () => {
    const e = expected['p31-600'];
    for (const policy of ['min-unassigned', 'rank-maximal']) {
      const files = [];
      for (const f of ['희망-구글.csv', '희망.xlsx', '희망-cp949.csv']) {
        const m = run('solve', p31(f, policy)).meta;
        assert.equal(m.students, 600, f);
        assert.equal(m.clubs, 25, f + ': spelling slips merged');
        const mine = m.methods.find((x) => x.id === policy);
        assert.deepEqual(mine.by_rank, e[policy].by_rank, `${f} ${policy}`);
        assert.equal(mine.unassigned, e[policy].unassigned, `${f} ${policy}`);
        assert.equal(m.unassigned.length, e[policy].unassigned);
        for (const pl of m.places) assert.ok(pl.load <= pl.cap, pl.name + ' over capacity');
        for (const r of m.rows) if (r.club !== null && r.club !== '') assert.ok(r.choices.includes(r.club), `${r.id} outside their choices`);
        assert.equal(m.verified, true);
        files.push(run('xlsx', p31(f, policy)).data);
      }
      assert.ok(Buffer.from(files[0]).equals(Buffer.from(files[1])) && Buffer.from(files[1]).equals(Buffer.from(files[2])), policy + ': formats differ');
    }
  });

  await test('certificate sheet: the downloaded workbook is "best"; the same seed gives the same bytes', () => {
    const a = run('xlsx', google).data, b = run('xlsx', google).data;
    assert.ok(Buffer.from(a).equals(Buffer.from(b)));
    const v = run('verify', a).meta;
    assert.equal(v.verdict, 'best');
    assert.equal(v.students, 600);
    const other = run('xlsx', Object.assign({}, google, { seed: '다른 씨앗' })).data;
    assert.ok(!Buffer.from(a).equals(Buffer.from(other)), 'another seed, another draw');
    const bad = call(ex, 'verify', enc('not a workbook'), {}).meta;
    assert.match(bad.error, /엑셀/);
  });

  await test('conditions: fixed, last year, grade priority through the page engine', () => {
    const e = expected['cond-120'];
    for (const policy of ['min-unassigned', 'rank-maximal']) {
      const m = run('solve', Object.assign({}, cond, { policy })).meta;
      const mine = m.methods.find((x) => x.id === policy);
      assert.deepEqual(mine.by_rank, e[policy].by_rank, policy);
      assert.equal(mine.unassigned, e[policy].unassigned, policy);
      assert.equal(mine.fixed, e[policy].fixed, policy);
      assert.equal(m.forbid, e.forbid);
    }
  });

  await test('pages: CSP, no external address, budget, same engine in both editions', () => {
    assert.match(main.html, /<meta http-equiv="Content-Security-Policy" content="default-src 'none';[^"]*connect-src 'none'/);
    assert.doesNotMatch(art.html, /Content-Security-Policy/);
    assert.doesNotMatch(main.html.replace('http-equiv', ''), /https?:\/\//);
    for (const p of [main, art]) assert.ok(Buffer.byteLength(p.html) <= 1_500_000, 'size budget');
    assert.ok(main.wasm.equals(art.wasm));
  });

  await test('time: 5,000 students x 100 clubs in the page engine', () => {
    // a deterministic survey: popular clubs first, three choices each
    let x = 12345;
    const rnd = (n) => { x = (x * 1103515245 + 12345) % 2147483648; return x % n; };
    const clubs = Array.from({ length: 100 }, (_, j) => `동아리${String(j + 1).padStart(3, '0')}`);
    const survey = [['학번', '이름', '1지망', '2지망', '3지망']];
    for (let i = 0; i < 5000; i++) {
      const pick = new Set();
      while (pick.size < 3) pick.add(clubs[Math.min(rnd(100), rnd(100))]);
      survey.push([String(10000 + i), '학생' + i, ...pick]);
    }
    const caps = [['동아리', '정원'], ...clubs.map((c) => [c, '50'])];
    const t0 = process.hrtime.bigint();
    const m = run('solve', { survey, caps, policy: 'min-unassigned', seed: SEED }).meta;
    const ms = Number(process.hrtime.bigint() - t0) / 1e6;
    assert.equal(m.students, 5000);
    assert.equal(m.verified, true);
    assert.ok(ms < 5000, `${ms} ms`);
    console.log(`clubassign (node): 5,000 students x 100 clubs in ${ms.toFixed(0)} ms (wasm ${(wasm.length / 1024).toFixed(0)} KiB${wasmArg ? ', fresh build' : ', committed page'})`);
  });

  console.log(`clubassign (node${wasmArg ? ', fresh wasm' : ''}): ${passed} passed, ${failures} failed`);
  process.exit(failures ? 1 : 0);
})();
