// Runs the WebAssembly engine and JS glue embedded in the committed pages
// (apps/kmask/dist/kmask.html and kmask.artifact.html) against the fixtures
// recorded in golden.json by the native engine (crates/kmask/tests/golden.rs),
// then measures the engine's throughput against a recorded floor.
//
//   node apps/kmask/tests/dist.test.js
//
// No dependencies: Node 18+ built-ins only.
'use strict';
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');

const APP = path.join(__dirname, '..');
// scan (including the JSON the page parses) and mask, each, on one core, on a
// document with one finding every 77 bytes (8 MB, 108,195 findings)
const FLOOR_MBPS = 20;
const enc = new TextEncoder();
const dec = new TextDecoder();

function load(file) {
  const html = fs.readFileSync(path.join(APP, 'dist', file), 'utf8');
  const b64 = /const KMASK_WASM_B64 = "([A-Za-z0-9+/=]*)";/.exec(html);
  const glue = /<script id="glue">([\s\S]*?)<\/script>/.exec(html);
  assert.ok(b64 && glue, file + ': engine or glue not found');
  return { html, wasm: Buffer.from(b64[1], 'base64'), glue: glue[1] };
}

async function engine(page) {
  const kmaskGlue = new Function(page.glue + '\nreturn kmaskGlue;')();
  const { instance } = await WebAssembly.instantiate(page.wasm, {});
  return { call: kmaskGlue(instance), memory: instance.exports.memory };
}

let failures = 0;
let passed = 0;
async function test(name, f) {
  try {
    await f();
    passed++;
  } catch (e) {
    failures++;
    console.log('FAIL ' + name + '\n  ' + String(e.stack || e).split('\n').slice(0, 6).join('\n  '));
  }
}

(async () => {
  const main = load('kmask.html');
  const art = load('kmask.artifact.html');
  const golden = JSON.parse(fs.readFileSync(path.join(__dirname, 'golden.json'), 'utf8'));

  await test('both pages embed the same engine and glue', () => {
    assert.ok(main.wasm.equals(art.wasm));
    assert.equal(main.glue, art.glue);
    assert.ok(main.html.includes('http-equiv="Content-Security-Policy"'));
    assert.ok(!art.html.includes('http-equiv="Content-Security-Policy"'));
    assert.equal(fs.readFileSync(path.join(APP, 'src', 'glue.js'), 'utf8'), main.glue);
  });

  await test('the standalone page names no external address', () => {
    // every URL-ish string in the page; only the documentation links in the
    // "어떻게 동작하나요" text may name a host, and they are plain anchors
    const hosts = new Set();
    for (const m of main.html.matchAll(/\b(?:src|href|action)\s*=\s*["']([^"']+)["']/gi)) {
      if (!/^(#|data:|blob:)/.test(m[1])) hosts.add(m[1]);
    }
    for (const h of hosts) assert.ok(/^https:\/\/github\.com\/Perdume\/proofworks\b/.test(h), 'unexpected address ' + h);
    assert.ok(!/fetch\(|XMLHttpRequest|WebSocket|EventSource|sendBeacon|importScripts/.test(main.html));
  });

  // --wasm FILE: run the fixtures on a fresh build instead (same glue)
  const wi = process.argv.indexOf('--wasm');
  const fresh = wi > 0 ? { wasm: fs.readFileSync(process.argv[wi + 1]), glue: main.glue } : null;
  const label = fresh ? path.basename(process.argv[wi + 1]) + ' (fresh build)' : 'dist/kmask.html';
  const { call, memory } = await engine(fresh || main);

  for (const g of golden.fixtures) {
    await test('fixture ' + g.file, () => {
      const raw = fs.readFileSync(path.join(__dirname, 'fixtures', g.file));
      const s = call('scan', raw, g.scan);
      assert.equal(s.meta.error, undefined, JSON.stringify(s.meta));
      assert.equal(s.meta.encoding, g.encoding);
      assert.equal(s.meta.bom, g.bom);
      assert.equal(s.meta.table, g.table);
      assert.equal(dec.decode(s.data), g.text);
      assert.deepEqual(s.meta.findings.map((f) => f.slice(0, 4)), g.findings);
      let table = null;
      for (const style of ['token', 'partial', 'full']) {
        const m = call('mask', s.data, { style, findings: g.mask });
        assert.equal(m.meta.error, undefined, JSON.stringify(m.meta));
        assert.equal(dec.decode(m.data), g[style], style);
        if (style === 'token') table = m.meta.table;
      }
      assert.equal(table, g.tokens);
      const r = call('restore', enc.encode(g.token), { table });
      assert.equal(dec.decode(r.data), g.text, 'restore(mask(x)) == x');
      assert.deepEqual(r.meta.unknown, []);
    });
  }

  await test('restore accepts what AI chats do to tokens', () => {
    const g = golden.fixtures.find((f) => f.file === 'memo.txt');
    const reply = '요약: 【이름_1】 고객님(［주민번호 1］)께 [ 전화번호_1 ]로 연락하고, [이메일1]로 안내를 보냈습니다. [이름_9]는 모르는 표시예요.';
    const r = call('restore', enc.encode(reply), { table: g.tokens });
    const out = dec.decode(r.data);
    assert.ok(out.includes('홍길동 고객님(900101-1234568)께 010-2345-6789로'), out);
    assert.ok(out.includes('gildong.hong@example.com로'), out);
    assert.ok(out.includes('[이름_9]'), out);
    assert.equal(r.meta.replaced, 4);
    assert.equal(r.meta.unknown.length, 1);
    const [us, ue] = r.meta.unknown[0];
    assert.equal(dec.decode(r.data.subarray(us, ue)), '[이름_9]'); // spans in the restored text
  });

  await test('errors come back as metadata, not traps', () => {
    assert.throws(() => call('nope', new Uint8Array(0), {}));
    assert.equal(call('restore', enc.encode('x'), { table: 'not a table' }).meta.error, 'table');
    assert.equal(call('mask', enc.encode('abc'), { findings: [[0, 9, 'name']] }).meta.error, 'findings');
    const e = call('scan', new Uint8Array(0), {});
    assert.deepEqual(e.meta.findings, []);
    // random bytes never trap and never return invalid UTF-8
    let x = 12345;
    for (let n = 0; n < 300; n++) {
      const b = new Uint8Array(1 + (n * 37) % 700);
      for (let i = 0; i < b.length; i++) { x = (x * 1103515245 + 12345) >>> 0; b[i] = x >>> 24; }
      const s = call('scan', b, { min: 'low' });
      new TextDecoder('utf-8', { fatal: true }).decode(s.data);
      for (const f of s.meta.findings) assert.ok(f[0] < f[1] && f[1] <= s.data.length);
      const m = call('mask', s.data, { findings: s.meta.findings.map((f) => [f[0], f[1], f[2], f[5]]) });
      assert.equal(m.meta.error, undefined, JSON.stringify(m.meta));
    }
  });

  await test('throughput floor ' + FLOOR_MBPS + ' MB/s (scan, mask)', () => {
    const memo = golden.fixtures.find((f) => f.file === 'memo.txt').text;
    const prose = '이번 분기 매출은 지난해보다 12.5% 늘었고, 재고 회전율은 3.2회로 목표를 넘었습니다. 회의는 2026-12-15 오후 2시에 본관 3층에서 합니다.\n';
    const parts = [];
    let size = 0;
    for (let i = 0; size < 8 << 20; i++) {
      const p = i % 4 === 0 ? memo.replace('010-2345-6789', '010-' + String(2000 + (i % 7000)) + '-' + String(1000 + (i % 9000))) : prose;
      parts.push(p);
      size += Buffer.byteLength(p);
    }
    const doc = enc.encode(parts.join(''));
    const mb = doc.length / 1048576;
    // one 1 MB pass first, as a page does on its first small paste: V8 compiles
    // the module quickly first and optimizes the hot functions while it runs
    call('scan', doc.subarray(0, 1 << 20), { min: 'low', year: 2026 });
    let t = performance.now();
    const s = call('scan', doc, { min: 'low', year: 2026 });
    const scanMs = performance.now() - t;
    const findings = s.meta.findings.filter((f) => f[3] !== 'low').map((f) => [f[0], f[1], f[2], f[5]]);
    t = performance.now();
    const m = call('mask', s.data, { style: 'token', findings });
    const maskMs = performance.now() - t;
    const scanRate = mb / (scanMs / 1000);
    const maskRate = mb / (maskMs / 1000);
    console.log(`${label} throughput: ${mb.toFixed(1)} MB, ${s.meta.findings.length} findings, scan ${scanRate.toFixed(1)} MB/s, mask ${maskRate.toFixed(1)} MB/s (${m.meta.entries} tokens), wasm memory ${(memory.buffer.byteLength / 1048576).toFixed(0)} MB`);
    assert.ok(scanRate >= FLOOR_MBPS, 'scan ' + scanRate.toFixed(1) + ' MB/s');
    assert.ok(maskRate >= FLOOR_MBPS, 'mask ' + maskRate.toFixed(1) + ' MB/s');
  });

  console.log(`dist.test.js ${label}: ${passed} passed, ${failures} failed (engine ${(fresh || main).wasm.length.toLocaleString('en')} bytes)`);
  process.exit(failures ? 1 : 0);
})();
