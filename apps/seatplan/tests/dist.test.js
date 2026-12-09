// Runs the WebAssembly engine and the JS glue embedded in the committed pages
// (apps/seatplan/dist/seatplan.html and seatplan.artifact.html) on the inputs recorded in
// golden.json by the native engine (crates/seatplan/tests/golden.rs): every answer, clash,
// Excel file and record file must be the same, byte for byte. Then the pages' promises:
// no external address, the CSP, size budget; and the time of a 40-student class.
//
//   node apps/seatplan/tests/dist.test.js [--wasm path/to/seatplan.wasm]
//
// No dependencies: Node 18+ built-ins only.
'use strict';
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');

const APP = path.join(__dirname, '..');
const args = process.argv.slice(2);
const wasmArg = args.indexOf('--wasm') >= 0 ? args[args.indexOf('--wasm') + 1] : null;

function load(file) {
  const html = fs.readFileSync(path.join(APP, 'dist', file), 'utf8');
  const b64 = /const WASM_B64 = '([A-Za-z0-9+/=]*)'/.exec(html);
  const glue = /function seatplanCall\(ex, op, bytes, opts\) \{[\s\S]*?\n\}\n/.exec(html);
  assert.ok(b64 && glue, file + ': engine or glue not found');
  return { html, wasm: Buffer.from(b64[1], 'base64'), glue: glue[0] };
}

let failures = 0, passed = 0;
async function test(name, f) {
  try { await f(); passed++; } catch (e) {
    failures++;
    console.log('FAIL ' + name + '\n  ' + String(e.stack || e).split('\n').slice(0, 8).join('\n  '));
  }
}

(async () => {
  const main = load('seatplan.html');
  const art = load('seatplan.artifact.html');
  const golden = JSON.parse(fs.readFileSync(path.join(__dirname, 'golden.json'), 'utf8'));
  const wasm = wasmArg ? fs.readFileSync(wasmArg) : main.wasm;
  const seatplanCall = new Function(main.glue + '\nreturn seatplanCall;')();
  const { instance } = await WebAssembly.instantiate(wasm, {});
  const ex = instance.exports;
  const call = (op, bytes, opts) => seatplanCall(ex, op, bytes, opts);

  await test('both pages embed the same engine and glue; the glue is src/glue.js', () => {
    assert.ok(main.wasm.equals(art.wasm));
    assert.equal(main.glue, art.glue);
    assert.ok(fs.readFileSync(path.join(APP, 'src', 'glue.js'), 'utf8').includes(main.glue.trim()));
    assert.ok(main.html.includes('http-equiv="Content-Security-Policy"'));
    assert.ok(!art.html.includes('http-equiv="Content-Security-Policy"'));
  });

  await test('the stand-alone page names no external address and fits the budget', () => {
    const text = main.html.replace(/const WASM_B64 = '[^']*'/, '');
    assert.ok(!/https?:\/\//.test(text.replace('http-equiv', '')), 'an http(s) address in the page');
    assert.ok(!/\b(fetch|XMLHttpRequest|WebSocket|sendBeacon|EventSource)\b/.test(text), 'a network API in the page');
    for (const f of ['seatplan.html', 'seatplan.artifact.html']) assert.ok(fs.statSync(path.join(APP, 'dist', f)).size <= 1_500_000, f);
  });

  await test(`golden.json: ${golden.length} native answers, the same through WebAssembly`, () => {
    for (const [k, c] of golden.entries()) {
      const input = Buffer.from(c.input, 'base64');
      const r = call(c.op, new Uint8Array(input), {});
      const meta = JSON.stringify(r.meta);
      assert.deepEqual(r.meta, JSON.parse(c.meta), `case ${k} (${c.op}) metadata differs`);
      assert.equal(Buffer.from(r.data).toString('base64'), c.data, `case ${k} (${c.op}) bytes differ`);
      assert.ok(meta.length > 2);
    }
  });

  await test('reshuffles keep every rule and differ', () => {
    const students = Array.from({ length: 28 }, (_, i) => ({ name: `학생${i}`, gender: i % 2 ? '여' : '남', level: ['상', '중', '하'][i % 3] }));
    const seen = new Set();
    for (let seed = 1; seed <= 12; seed++) {
      const p = { mode: 'seats', students, layout: { rows: 5, cols: 6, pair: 2 }, rules: [{ type: 'apart', a: 0, b: 1 }, { type: 'front', student: 2, rows: 1 }], balance: { gender: true }, seed };
      const { meta } = call('solve', new TextEncoder().encode(JSON.stringify(p)), {});
      assert.equal(meta.status, 'placed');
      assert.ok(meta.hard_ok && meta.checks.every((c) => c.ok));
      seen.add(JSON.stringify(meta.seats));
    }
    assert.ok(seen.size >= 11, `${seen.size} different arrangements in 12 shuffles`);
  });

  await test('40 students, 20 rules, partners mixed: time in WebAssembly', () => {
    const students = Array.from({ length: 40 }, (_, i) => ({ name: `학생${i}`, gender: (i * 7) % 3 ? '남' : '여', level: ['상', '중', '하'][(i * 5) % 3] }));
    const rules = [];
    for (let k = 0; k < 20; k++) rules.push(k % 4 === 3 ? { type: 'front', student: (k * 11) % 40, rows: 2 } : { type: 'apart', a: (k * 7) % 40, b: (k * 13 + 5) % 40 });
    const p = { mode: 'seats', students, layout: { rows: 7, cols: 6, pair: 2 }, rules, balance: { gender: true, level: true }, seed: 3 };
    const t = performance.now();
    const { meta } = call('solve', new TextEncoder().encode(JSON.stringify(p)), {});
    const ms = performance.now() - t;
    assert.equal(meta.status, 'placed');
    console.log(`  40 students: ${meta.status} in ${ms.toFixed(0)} ms (wasm), ${meta.stats.vars} variables, ${meta.stats.clauses} clauses`);
    assert.ok(ms < 8000, `${ms} ms`);
  });

  await test('memory is returned: 300 calls leave the heap where it was', () => {
    const before = ex.memory.buffer.byteLength;
    const p = new TextEncoder().encode(JSON.stringify({ mode: 'groups', students: Array.from({ length: 30 }, (_, i) => `학생${i}`), groups: { count: 6 }, seed: 1 }));
    for (let i = 0; i < 300; i++) call('solve', p, {});
    assert.ok(ex.memory.buffer.byteLength <= before + (4 << 20), `${before} -> ${ex.memory.buffer.byteLength}`);
  });

  console.log(`seatplan dist${wasmArg ? ' (fresh wasm)' : ''}: ${passed} passed, ${failures} failed`);
  process.exit(failures ? 1 : 0);
})();
