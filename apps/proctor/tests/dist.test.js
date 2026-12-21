// Runs the WebAssembly engine and the JS glue embedded in the committed pages
// (apps/proctor/dist/proctor.html and proctor.artifact.html) on the inputs recorded in
// golden.json by the native engine (crates/proctor/tests/golden.rs): every answer, clash
// (with its DRAT proof), check, Excel workbook, calendar file and read table must be the
// same, byte for byte. Then the pages' promises: no external address or network API, the
// CSP only in the stand-alone page, the size budget, the sample school inside; the three
// fixture schools solved in WebAssembly (and timed), and memory given back.
//
//   node apps/proctor/tests/dist.test.js [--wasm path/to/proctor.wasm]
//
// No dependencies: Node 18+ built-ins only.
'use strict';
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const zlib = require('node:zlib');

const APP = path.join(__dirname, '..');
const FIX = path.join(APP, '..', '..', 'crates', 'proctor', 'tests', 'fixtures');
const args = process.argv.slice(2);
const wasmArg = args.indexOf('--wasm') >= 0 ? args[args.indexOf('--wasm') + 1] : null;

function load(file) {
  const html = fs.readFileSync(path.join(APP, 'dist', file), 'utf8');
  const b64 = /const WASM_DEFLATE_B64 = '([A-Za-z0-9+/=]*)'/.exec(html);
  const glue = /function proctorCall\(ex, op, bytes, opts\) \{[\s\S]*?\n\}\n/.exec(html);
  assert.ok(b64 && glue, file + ': engine or glue not found');
  // the engine is deflated (zlib) in the page, which inflates it with DecompressionStream
  return { html, wasm: zlib.inflateSync(Buffer.from(b64[1], 'base64')), glue: glue[0] };
}

let failures = 0, passed = 0;
async function test(name, f) {
  try { await f(); passed++; } catch (e) {
    failures++;
    console.log('FAIL ' + name + '\n  ' + String(e.stack || e).split('\n').slice(0, 8).join('\n  '));
  }
}

(async () => {
  const main = load('proctor.html');
  const art = load('proctor.artifact.html');
  const golden = JSON.parse(fs.readFileSync(path.join(__dirname, 'golden.json'), 'utf8'));
  const wasm = wasmArg ? fs.readFileSync(wasmArg) : main.wasm;
  const proctorCall = new Function(main.glue + '\nreturn proctorCall;')();
  const { instance } = await WebAssembly.instantiate(wasm, {});
  const ex = instance.exports;
  const call = (op, bytes, opts) => proctorCall(ex, op, bytes, opts);
  const json = (o) => new TextEncoder().encode(JSON.stringify(o));
  const fixture = (n) => JSON.parse(fs.readFileSync(path.join(FIX, n + '.json'), 'utf8'));

  await test('both pages embed the same engine and glue; the glue is src/glue.js; CSP only stand-alone', () => {
    assert.ok(main.wasm.equals(art.wasm));
    assert.equal(main.glue, art.glue);
    assert.ok(fs.readFileSync(path.join(APP, 'src', 'glue.js'), 'utf8').includes(main.glue.trim()));
    assert.ok(main.html.includes('http-equiv="Content-Security-Policy"'));
    assert.ok(!art.html.includes('http-equiv="Content-Security-Policy"'));
    assert.match(main.html, /<!-- proctor engine sources sha256 [0-9a-f]{64} -->/);
  });

  await test('the pages name no external address, use no network API, and fit the budget', () => {
    for (const page of [main, art]) {
      const text = page.html.replace(/const WASM_DEFLATE_B64 = '[^']*'/, '');
      assert.ok(!/https?:\/\//.test(text.replace('http-equiv', '')), 'an http(s) address in the page');
      assert.ok(!/\b(fetch|XMLHttpRequest|WebSocket|sendBeacon|EventSource|importScripts)\b/.test(text), 'a network API in the page');
    }
    for (const f of ['proctor.html', 'proctor.artifact.html']) assert.ok(fs.statSync(path.join(APP, 'dist', f)).size <= 1_500_000, f);
  });

  await test('the sample school in the page is the easy fixture', () => {
    const m = /const SAMPLE = (\{.*?\});\n/.exec(main.html);
    assert.ok(m, 'sample not found');
    assert.deepEqual(JSON.parse(m[1]), fixture('easy'));
  });

  await test(`golden.json: ${golden.length} native answers, the same through WebAssembly`, () => {
    for (const [k, c] of golden.entries()) {
      const r = call(c.op, new Uint8Array(Buffer.from(c.input, 'base64')), c.opts ? JSON.parse(c.opts) : {});
      assert.deepEqual(r.meta, JSON.parse(c.meta), `case ${k} (${c.op}) metadata differs`);
      assert.equal(Buffer.from(r.data).toString('base64'), c.data, `case ${k} (${c.op}) bytes differ`);
    }
    const proofs = golden.filter((c) => c.op === 'solve' && JSON.parse(c.meta).conflict?.proof?.verified === true);
    assert.ok(proofs.length >= 1, 'a clash with a checked DRAT proof among the golden cases');
  });

  await test('three schools in WebAssembly: roomy and tight assigned and checked, impossible explained', () => {
    for (const [name, want] of [['easy', 'assigned'], ['tight', 'assigned'], ['impossible', 'conflict']]) {
      const p = fixture(name);
      const t = performance.now();
      const { meta } = call('solve', json(p), {});
      const ms = performance.now() - t;
      assert.equal(meta.status, want, name);
      if (want === 'assigned') {
        assert.ok(meta.ok && meta.violations.length === 0, name + ': the checker found a broken rule');
        // the separate check op agrees
        const chk = call('check', json({ problem: p, duties: meta.duties }), {}).meta;
        assert.ok(chk.ok, name + ': check op');
      } else {
        assert.ok(meta.conflict.rules.length >= 2 && meta.conflict.reason, name + ': clash in words');
      }
      console.log(`  ${name}: ${meta.status}${meta.optimal ? ' (fairest, proven)' : ''} in ${ms.toFixed(0)} ms (wasm), ${meta.stats.vars} variables, ${meta.stats.clauses} clauses`);
      assert.ok(ms < 20000, `${name}: ${ms} ms`);
    }
  });

  await test('the same seed gives the same answer; other seeds still keep every rule', () => {
    const p = fixture('easy');
    const a = call('solve', json({ ...p, seed: 11 }), {}).meta;
    const b = call('solve', json({ ...p, seed: 11 }), {}).meta;
    assert.deepEqual(a, b);
    const seen = new Set();
    for (let seed = 1; seed <= 6; seed++) {
      const m = call('solve', json({ ...p, seed }), {}).meta;
      assert.ok(m.status === 'assigned' && m.ok);
      seen.add(JSON.stringify(m.duties));
    }
    assert.ok(seen.size >= 5, `${seen.size} different answers in 6 seeds`);
  });

  await test('memory is returned: 200 calls leave the heap where it was', () => {
    const p = json(fixture('easy'));
    call('prepare', p, {});
    const before = ex.memory.buffer.byteLength;
    for (let i = 0; i < 200; i++) call('prepare', p, {});
    const s = json({ ...fixture('easy'), polls: 200 });
    for (let i = 0; i < 20; i++) call('solve', s, {});
    assert.ok(ex.memory.buffer.byteLength <= before + (8 << 20), `${before} -> ${ex.memory.buffer.byteLength}`);
  });

  console.log(`proctor dist${wasmArg ? ' (fresh wasm)' : ''}: ${passed} passed, ${failures} failed`);
  process.exit(failures ? 1 : 0);
})();
