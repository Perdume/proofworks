// Runs the WebAssembly engine and the JS glue embedded in the committed pages
// (apps/labelprint/dist/labelprint.html and labelprint.artifact.html) on the inputs recorded
// in golden.json by the native engine (crates/labelprint/tests/golden.rs): every reading,
// note, layout and printout must be the same (metadata equal, printout length and SHA-256
// equal). Then the pages' promises: no external address, the CSP, the size budget, list
// text escaped in the printout, memory returned, and the time of 5,000 addresses.
//
//   node apps/labelprint/tests/dist.test.js [--wasm path/to/labelprint.wasm]
//
// No dependencies: Node 18+ built-ins only.
'use strict';
const assert = require('node:assert/strict');
const crypto = require('node:crypto');
const fs = require('node:fs');
const path = require('node:path');

const APP = path.join(__dirname, '..');
const args = process.argv.slice(2);
const wasmArg = args.indexOf('--wasm') >= 0 ? args[args.indexOf('--wasm') + 1] : null;

function load(file) {
  const html = fs.readFileSync(path.join(APP, 'dist', file), 'utf8');
  const b64 = /const WASM_B64 = '([A-Za-z0-9+/=]*)'/.exec(html);
  const glue = /function labelprintCall\(ex, op, bytes, opts\) \{[\s\S]*?\n\}\n/.exec(html);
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

function input(spec) {
  const i = spec.indexOf(':');
  const kind = spec.slice(0, i), rest = spec.slice(i + 1);
  if (kind === 'fixture') return new Uint8Array(fs.readFileSync(path.join(__dirname, 'fixtures', rest)));
  if (kind === 'text') return new TextEncoder().encode(rest);
  throw new Error('input ' + spec);
}

(async () => {
  const main = load('labelprint.html');
  const art = load('labelprint.artifact.html');
  const golden = JSON.parse(fs.readFileSync(path.join(__dirname, 'golden.json'), 'utf8'));
  const wasm = wasmArg ? fs.readFileSync(wasmArg) : main.wasm;
  const labelprintCall = new Function(main.glue + '\nreturn labelprintCall;')();
  const { instance } = await WebAssembly.instantiate(wasm, {});
  const ex = instance.exports;
  const call = (op, bytes, opts) => labelprintCall(ex, op, bytes, opts);
  const text = (s) => new TextEncoder().encode(s);

  await test('both pages embed the same engine and glue; the glue is src/glue.js', () => {
    assert.ok(main.wasm.equals(art.wasm));
    assert.equal(main.glue, art.glue);
    assert.ok(fs.readFileSync(path.join(APP, 'src', 'glue.js'), 'utf8').includes(main.glue.trim()));
    assert.ok(main.html.includes('http-equiv="Content-Security-Policy"'));
    assert.ok(!art.html.includes('http-equiv="Content-Security-Policy"'));
  });

  await test('the stand-alone page names no external address and fits the budget', () => {
    const t = main.html.replace(/const WASM_B64 = '[^']*'/, '');
    assert.ok(!/https?:\/\//.test(t.replace('http-equiv', '')), 'an http(s) address in the page');
    assert.ok(!/\b(fetch|XMLHttpRequest|WebSocket|sendBeacon|EventSource)\b/.test(t), 'a network API in the page');
    for (const f of ['labelprint.html', 'labelprint.artifact.html']) assert.ok(fs.statSync(path.join(APP, 'dist', f)).size <= 1_500_000, f);
  });

  await test(`golden.json: ${golden.length} native answers, the same through WebAssembly`, () => {
    for (const c of golden) {
      const r = call(c.op, input(c.input), JSON.parse(c.opts));
      assert.deepEqual(r.meta, JSON.parse(c.meta), `${c.case}: metadata differs`);
      assert.equal(r.data.length, c.len, `${c.case}: printout length differs`);
      assert.equal(crypto.createHash('sha256').update(r.data).digest('hex'), c.sha256, `${c.case}: printout differs`);
    }
  });

  await test('list text is escaped in the printout; the markup is the engine\'s own', () => {
    const list = '받는 분\t주소\n<img src=x onerror=alert(1)>\t서울특별시 중구 세종대로 110 <script>x</script>\n"따옴표" & \'홑\'\t부산광역시 연제구 중앙대로 1001\n';
    const r = call('document', text(list), { template: 'a4-14' });
    const html = new TextDecoder().decode(r.data);
    assert.ok(!/<img|<script>x/.test(html), 'markup from the list reached the printout');
    assert.ok(html.includes('&lt;img src=x onerror=alert(1)&gt;'));
    assert.ok(html.includes('&quot;따옴표&quot; &amp; &#39;홑&#39;'));
    const tags = new Set([...html.matchAll(/<([a-z]+)/g)].map((m) => m[1]));
    assert.deepEqual([...tags].sort(), ['b', 'body', 'br', 'div', 'head', 'html', 'meta', 'style', 'title']);
  });

  await test('memory is returned: 200 layouts leave the heap where it was', () => {
    const list = text(Array.from({ length: 300 }, (_, i) => `받는분${i}\t서울특별시 중구 세종대로 ${i + 1}`).join('\n'));
    call('layout', list, { template: 'a4-24' });
    const before = ex.memory.buffer.byteLength;
    for (let i = 0; i < 200; i++) call('layout', list, { template: i % 2 ? 'a4-24' : 'a4-65', copies: 1 + (i % 3) });
    assert.ok(ex.memory.buffer.byteLength <= before + (4 << 20), `${before} -> ${ex.memory.buffer.byteLength}`);
  });

  await test('5,000 addresses: time in WebAssembly', () => {
    const sido = ['서울특별시 중구 세종대로', '부산광역시 연제구 중앙대로', '대전광역시 서구 둔산로', '경기도 수원시 영통구 도청로'];
    const codes = ['04524', '47545', '35242', '16508'];
    const rows = ['이름,우편번호,주소,상세주소'];
    for (let i = 0; i < 5000; i++) rows.push(`김${String.fromCharCode(0xac00 + (i * 37) % 11172)}${String.fromCharCode(0xac00 + (i * 91) % 11172)},${codes[i % 4]},${sido[i % 4]} ${1 + (i % 300)},${100 + (i % 20)}동 ${1 + (i % 15)}0${1 + (i % 4)}호`);
    const bytes = text(rows.join('\n') + '\n');
    const t0 = performance.now();
    const r = call('layout', bytes, { name: 'big.csv', template: 'a4-24' });
    const ms = performance.now() - t0;
    assert.equal(r.meta.labels, 5000);
    assert.equal(r.meta.pages, Math.ceil(5000 / 24));
    console.log(`  5,000 addresses: ${r.meta.pages} pages laid out in ${ms.toFixed(0)} ms (wasm), ${(r.data.length / 1024).toFixed(0)} KB of markup`);
    assert.ok(ms < 8000, `${ms} ms`);
  });

  console.log(`labelprint dist${wasmArg ? ' (fresh wasm)' : ''}: ${passed} passed, ${failures} failed`);
  process.exit(failures ? 1 : 0);
})();
