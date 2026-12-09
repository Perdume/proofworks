// Runs the WebAssembly engine and the JS glue embedded in the committed pages
// (apps/fairdraw/dist/fairdraw.html and fairdraw.artifact.html):
//  - golden.json (written by the native gate, crates/fairdraw/tests/gate.rs): every answer
//    the same through WebAssembly;
//  - drawproof SPEC.md's examples typed as the page sends them, through announce → draw:
//    the same records, byte for byte; each verified against its fingerprint;
//  - tampered records (a roster line, a seed digit, the order of the result, the published
//    fingerprint) refused, each by the check that should catch it;
//  - the pages' promises: no external address or network API, the CSP, the size budget;
//    memory comes back after many calls; a 100,000-entry draw timed.
//
//   node apps/fairdraw/tests/dist.test.js [--wasm path/to/fairdraw.wasm]
//
// No dependencies: Node 18+ built-ins only.
'use strict';
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');

const APP = path.join(__dirname, '..');
const ROOT = path.join(APP, '..', '..');
const args = process.argv.slice(2);
const wasmArg = args.indexOf('--wasm') >= 0 ? args[args.indexOf('--wasm') + 1] : null;

function load(file) {
  const html = fs.readFileSync(path.join(APP, 'dist', file), 'utf8');
  const b64 = /const WASM_B64 = '([A-Za-z0-9+/=]*)'/.exec(html);
  const glue = /function fairdrawCall\(ex, op, bytes, opts\) \{[\s\S]*?\n\}\n/.exec(html);
  assert.ok(b64 && glue, file + ': engine or glue not found');
  return { html, wasm: Buffer.from(b64[1], 'base64'), glue: glue[0] };
}

let failures = 0, passed = 0;
async function test(name, f) {
  try { await f(); passed++; console.log('ok   ' + name); } catch (e) {
    failures++;
    console.log('FAIL ' + name + '\n  ' + String(e.stack || e).split('\n').slice(0, 8).join('\n  '));
  }
}

(async () => {
  const main = load('fairdraw.html');
  const art = load('fairdraw.artifact.html');
  const golden = JSON.parse(fs.readFileSync(path.join(__dirname, 'golden.json'), 'utf8'));
  const cases = JSON.parse(fs.readFileSync(path.join(ROOT, 'crates', 'fairdraw', 'tests', 'data', 'spec-cases.json'), 'utf8'));
  const wasm = wasmArg ? fs.readFileSync(wasmArg) : main.wasm;
  const fairdrawCall = new Function(main.glue + '\nreturn fairdrawCall;')();
  const { instance } = await WebAssembly.instantiate(wasm, {});
  const ex = instance.exports;
  const enc = new TextEncoder(), dec = new TextDecoder();
  const call = (op, input, opts) => fairdrawCall(ex, op, typeof input === 'string' ? enc.encode(input) : input, opts || {});
  const label = wasmArg ? 'fresh wasm32 build' : 'engine in dist/fairdraw.html';

  await test('both pages embed the same engine and glue; the glue is src/glue.js', () => {
    assert.ok(main.wasm.equals(art.wasm));
    assert.equal(main.glue, art.glue);
    assert.ok(fs.readFileSync(path.join(APP, 'src', 'glue.js'), 'utf8').includes(main.glue.trim()));
    assert.ok(main.html.includes('http-equiv="Content-Security-Policy"'));
    assert.ok(!art.html.includes('http-equiv="Content-Security-Policy"'));
  });

  await test('the stand-alone page names no external address, uses no network API and fits the budget', () => {
    const text = main.html.replace(/const WASM_B64 = '[^']*'/, '');
    assert.ok(!/https?:\/\//.test(text.replace('http-equiv', '')), 'an http(s) address in the page');
    assert.ok(!/\b(fetch|XMLHttpRequest|WebSocket|sendBeacon|EventSource|importScripts)\b/.test(text), 'a network API in the page');
    for (const f of ['fairdraw.html', 'fairdraw.artifact.html']) assert.ok(fs.statSync(path.join(APP, 'dist', f)).size <= 1_500_000, f);
  });

  await test(`golden.json: ${golden.length} native answers, the same through WebAssembly (${label})`, () => {
    for (const g of golden) {
      const r = call(g.op, Buffer.from(g.input, 'base64'), JSON.parse(g.opts));
      assert.equal(JSON.stringify(r.meta), JSON.stringify(JSON.parse(g.meta)), `${g.op} ${g.opts}`);
      assert.ok(Buffer.from(r.data).equals(Buffer.from(g.data, 'base64')), `${g.op}: bytes`);
    }
  });

  const made = [];
  await test(`SPEC.md: ${cases.length} examples typed as the page sends them make the same records through WebAssembly`, () => {
    for (const c of cases) {
      const a = call('announce', JSON.stringify(c.plan));
      assert.equal(a.meta.error, undefined, c.name);
      const d = call('draw', JSON.stringify({ keep: a.meta.keep, beacon_value: c.beacon_value }));
      assert.equal(d.meta.error, undefined, c.name);
      const rec = dec.decode(d.data);
      assert.equal(rec, c.record, c.name);
      const fp = a.meta.announcement.sha256;
      const v = call('verify', rec, { published: fp.slice(0, 16) });
      assert.ok(v.meta.ok, c.name);
      made.push({ name: c.name, rec, fp });
    }
  });

  await test('tampered records are refused, each by the check that should catch it', () => {
    let n = 0;
    const refuse = (name, text, published, id) => {
      const v = call('verify', text, { published });
      assert.equal(v.meta.ok, false, name);
      const failed = v.meta.checks.filter((c) => !c.ok).map((c) => c.id);
      assert.ok(failed.includes(id), `${name}: failed ${failed}, want ${id}`);
      n++;
    };
    for (const m of made) {
      const lines = m.rec.split('\n');
      const r = lines.indexOf('== roster ==') + 1;
      const roster = [...lines]; roster[r] = roster[r].slice(0, -1) + (roster[r].endsWith('훈') ? '헌' : '훈');
      refuse(m.name + ': roster line', roster.join('\n'), m.fp, 'roster-hash');
      const s = lines.findIndex((l) => l.startsWith('seed: '));
      const seed = [...lines]; const last = seed[s].slice(-1); seed[s] = seed[s].slice(0, -1) + (last === '0' ? '1' : '0');
      refuse(m.name + ': seed digit', seed.join('\n'), m.fp, 'seed');
      const res = lines.indexOf('== result ==') + 1;
      const idx = lines.map((l, i) => (i >= res && l.includes('#') ? i : -1)).filter((i) => i >= 0);
      const order = [...lines]; [order[idx[0]], order[idx[1]]] = [order[idx[1]], order[idx[0]]];
      refuse(m.name + ': result order', order.join('\n'), m.fp, 'result');
      refuse(m.name + ': another fingerprint', m.rec, '0000000000000000', 'published');
    }
    assert.equal(n, made.length * 4);
  });

  await test('memory comes back: 300 draws and verifies leave the heap where it was', () => {
    const c = cases[0];
    const a = call('announce', JSON.stringify(c.plan));
    const input = JSON.stringify({ keep: a.meta.keep, beacon_value: c.beacon_value });
    for (let i = 0; i < 20; i++) call('verify', dec.decode(call('draw', input).data));
    const before = ex.memory.buffer.byteLength;
    for (let i = 0; i < 300; i++) call('verify', dec.decode(call('draw', input).data));
    assert.equal(ex.memory.buffer.byteLength, before);
  });

  await test('a 100,000-entry roster: announce, full order and verify through WebAssembly', () => {
    const roster = Array.from({ length: 100000 }, (_, i) => `${100 + (i % 50)}동 ${101 + Math.floor(i / 50)}호 참가자${i}`).join('\n') + '\n';
    const t0 = Date.now();
    const a = call('announce', JSON.stringify({ title: '큰 추첨', kind: { name: 'order' }, beacon_format: 'numbers', beacon: '로또', roster, secret: '5f0c2a7e9b4d1386e2a0c7f4b9d3e518' }));
    const t1 = Date.now();
    const d = call('draw', JSON.stringify({ keep: a.meta.keep, beacon_value: '1 2 3 4 5 6 7' }));
    const t2 = Date.now();
    const v = call('verify', d.data, {});
    const t3 = Date.now();
    assert.ok(v.meta.ok);
    assert.ok(t3 - t0 < 30000);
    console.log(`     100,000 entries: announce ${t1 - t0} ms, draw ${t2 - t1} ms, verify ${t3 - t2} ms`);
  });

  console.log(`fairdraw node (${label}): ${passed} passed, ${failures} failed`);
  process.exit(failures ? 1 : 0);
})();
