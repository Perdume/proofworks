// Runs the WebAssembly engine and JS glue embedded in the committed pages
// (apps/secretmask/dist/secretmask.html and secretmask.artifact.html) against
// the fixtures recorded in golden.json by the native engine
// (crates/secretmask/tests/golden.rs), then measures throughput against a floor.
//
//   node apps/secretmask/tests/dist.test.js [--wasm FILE]
//
// Fixtures are templates; the engine's own `expand` turns them into look-alike
// secrets, and recorded texts have them turned back into placeholders.
// No dependencies: Node 18+ built-ins only.
'use strict';
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');

const APP = path.join(__dirname, '..');
// scan (including the JSON the page parses) and mask, each, on one core, on an
// 8 MB log with a secret every ~300 bytes. The engine's own speed gate is in
// crates/secretscan (native); this floor only catches a slow path in the page
// (measured 20-22 MB/s for scan on 4 vCPU, so 10 leaves room for slower CI).
const FLOOR_MBPS = 10;
const enc = new TextEncoder();
const dec = new TextDecoder();

function load(file) {
  const html = fs.readFileSync(path.join(APP, 'dist', file), 'utf8');
  const b64 = /const SECRETMASK_WASM_B64 = "([A-Za-z0-9+/=]*)";/.exec(html);
  const glue = /<script id="glue">([\s\S]*?)<\/script>/.exec(html);
  assert.ok(b64 && glue, file + ': engine or glue not found');
  return { html, wasm: Buffer.from(b64[1], 'base64'), glue: glue[1] };
}

async function engine(page) {
  const secretmaskGlue = new Function(page.glue + '\nreturn secretmaskGlue;')();
  const { instance } = await WebAssembly.instantiate(page.wasm, {});
  return { call: secretmaskGlue(instance), memory: instance.exports.memory };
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
  const main = load('secretmask.html');
  const art = load('secretmask.artifact.html');
  const golden = JSON.parse(fs.readFileSync(path.join(__dirname, 'golden.json'), 'utf8'));

  await test('both pages embed the same engine and glue', () => {
    assert.ok(main.wasm.equals(art.wasm));
    assert.equal(main.glue, art.glue);
    assert.ok(main.html.includes('http-equiv="Content-Security-Policy"'));
    assert.ok(!art.html.includes('http-equiv="Content-Security-Policy"'));
    assert.equal(fs.readFileSync(path.join(APP, 'src', 'glue.js'), 'utf8'), main.glue);
  });

  await test('the standalone page names no external address and has no network code', () => {
    for (const m of main.html.matchAll(/\b(?:src|href|action)\s*=\s*["']([^"']+)["']/gi)) {
      assert.ok(/^(#|data:|blob:)/.test(m[1]), 'unexpected address ' + m[1]);
    }
    assert.ok(!/fetch\(|XMLHttpRequest|WebSocket|EventSource|sendBeacon|importScripts/.test(main.html));
  });

  // --wasm FILE: run the fixtures on a fresh build instead (same glue)
  const wi = process.argv.indexOf('--wasm');
  const fresh = wi > 0 ? { wasm: fs.readFileSync(process.argv[wi + 1]), glue: main.glue } : null;
  const label = fresh ? path.basename(process.argv[wi + 1]) + ' (fresh build)' : 'dist/secretmask.html';
  const { call, memory } = await engine(fresh || main);

  const expand = (t) => dec.decode(call('expand', enc.encode(t), {}).data);
  function pairs(template) {
    const seen = new Map();
    for (const m of template.matchAll(/\{\{[a-z-]+:\d+\}\}/g)) {
      if (!seen.has(m[0])) {
        const v = expand(m[0]);
        if (v !== m[0]) seen.set(m[0], v);
      }
    }
    return [...seen].sort((a, b) => b[1].length - a[1].length);
  }
  const templatize = (text, ps) => ps.reduce((t, [ph, v]) => t.split(v).join(ph), text);

  await test('the page holds no look-alike secret (its sample is a template)', () => {
    const s = call('scan', enc.encode(main.html), {});
    const valid = s.meta.findings.filter((f) => f[3] === 'valid');
    assert.deepEqual(valid, [], 'checksum-valid secrets in the page');
  });

  for (const g of golden.fixtures) {
    await test('fixture ' + g.file, () => {
      const template = fs.readFileSync(path.join(__dirname, 'fixtures', g.file), 'utf8');
      const ps = pairs(template);
      const text = expand(template);
      const s = call('scan', enc.encode(text), g.scan);
      assert.equal(s.meta.error, undefined, JSON.stringify(s.meta));
      assert.equal(dec.decode(s.data), text);
      assert.deepEqual(s.meta.findings.map((f) => f.slice(0, 4)), g.findings);
      let map = null;
      for (const mode of ['token', 'partial', 'full']) {
        const m = call('mask', s.data, { mode, findings: g.mask });
        assert.equal(m.meta.error, undefined, JSON.stringify(m.meta));
        assert.equal(templatize(dec.decode(m.data), ps), g[mode], mode);
        if (mode === 'token') {
          map = m.meta.map;
          assert.equal(m.meta.entries, g.entries);
          // every span is the replacement of its finding
          m.meta.spans.forEach(([a, b], i) => {
            const t = dec.decode(m.data.subarray(a, b));
            assert.ok(/^\[[A-Z_]+_\d+\]$|^\[[^\]]+_\d+\]$/.test(t), g.mask[i][2] + ': ' + t);
          });
        }
      }
      const r = call('restore', enc.encode(dec.decode(call('mask', s.data, { mode: 'token', findings: g.mask }).data)), { map });
      assert.equal(dec.decode(r.data), text, 'restore(mask(x)) == x');
      assert.equal(r.meta.unknown, 0);
    });
  }

  await test('restore accepts what chats and Markdown do to tokens', () => {
    const t = expand('GITHUB_TOKEN={{github:1}}\nSLACK={{slack:2}}\n');
    const s = call('scan', enc.encode(t), {});
    const m = call('mask', s.data, { mode: 'token', findings: s.meta.findings });
    const reply = 'Rotate \\[GITHUB_TOKEN_1\\] and `[SLACK_TOKEN 1]`; [GITHUB_TOKEN_9] is unknown.';
    const r = call('restore', enc.encode(reply), { map: m.meta.map });
    const out = dec.decode(r.data);
    assert.ok(out.startsWith('Rotate ' + expand('{{github:1}}') + ' and `' + expand('{{slack:2}}') + '`'), out);
    assert.equal(r.meta.replaced, 2);
    assert.equal(r.meta.unknown, 1);
  });

  await test('a map continues across texts in one tab', () => {
    const a = expand('A={{github:1}}\n');
    const b = expand('B={{github:2}}\nA={{github:1}}\n');
    const sa = call('scan', enc.encode(a), {});
    const ma = call('mask', sa.data, { mode: 'token', findings: sa.meta.findings });
    const sb = call('scan', enc.encode(b), {});
    const mb = call('mask', sb.data, { mode: 'token', findings: sb.meta.findings, base: ma.meta.map });
    assert.equal(dec.decode(mb.data), 'B=[GITHUB_TOKEN_2]\nA=[GITHUB_TOKEN_1]\n');
    const r = call('restore', enc.encode(dec.decode(ma.data) + dec.decode(mb.data)), { map: mb.meta.map });
    assert.equal(dec.decode(r.data), a + b);
  });

  await test('errors come back as metadata, not traps; random input never traps', () => {
    assert.throws(() => call('nope', new Uint8Array(0), {}));
    assert.equal(call('restore', enc.encode('x'), { map: '{"not":"a map"}' }).meta.error, 'map');
    assert.equal(call('mask', enc.encode('abc'), { findings: [[0, 9, 'github']] }).meta.error, 'findings');
    assert.equal(call('mask', enc.encode('abc'), { findings: [[0, 2, 'no-such-kind']] }).meta.error, 'findings');
    assert.deepEqual(call('scan', new Uint8Array(0), {}).meta.findings, []);
    let x = 12345;
    const alphabet = enc.encode('ghp_npm_xoxb-sk-AKIAeyJ.-=:/@"\' \n\\abcXYZ0129+-----BEGIN PRIVATE KEY-----password=token:');
    for (let n = 0; n < 400; n++) {
      const b = new Uint8Array(1 + (n * 37) % 900);
      for (let i = 0; i < b.length; i++) {
        x = (x * 1103515245 + 12345) >>> 0;
        b[i] = n % 2 ? x >>> 24 : alphabet[(x >>> 16) % alphabet.length];
      }
      const s = call('scan', b, { pii: n % 3 === 0, year: 2026 });
      new TextDecoder('utf-8', { fatal: true }).decode(s.data);
      for (const f of s.meta.findings) assert.ok(f[0] < f[1] && f[1] <= s.data.length);
      for (const mode of ['token', 'partial', 'full']) {
        const m = call('mask', s.data, { mode, findings: s.meta.findings });
        assert.equal(m.meta.error, undefined, JSON.stringify(m.meta));
        if (mode === 'token') {
          const r = call('restore', m.data, { map: m.meta.map });
          assert.equal(dec.decode(r.data), dec.decode(s.data), 'restore(mask(x)) == x on random input');
        }
      }
    }
  });

  await test('throughput floor ' + FLOOR_MBPS + ' MB/s (scan, mask)', () => {
    const log = expand(fs.readFileSync(path.join(__dirname, 'fixtures', 'app.log'), 'utf8'));
    const line = '2026-12-09 11:02:11 INFO  request id=4f9c2a7e-1b3d-4c5e-9f00-112233445566 path=/api/orders status=200 took=12ms\n';
    const parts = [];
    let size = 0;
    for (let i = 0; size < 8 << 20; i++) {
      const p = i % 20 === 0 ? log : line;
      parts.push(p);
      size += Buffer.byteLength(p);
    }
    const doc = enc.encode(parts.join(''));
    const mb = doc.length / 1048576;
    call('scan', doc.subarray(0, 1 << 20), {});
    let t = performance.now();
    const s = call('scan', doc, {});
    const scanMs = performance.now() - t;
    const findings = s.meta.findings.filter((f) => f[3] !== 'invalid');
    t = performance.now();
    const m = call('mask', s.data, { mode: 'token', findings });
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
