// Runs the WebAssembly engine and JS glue embedded in the committed pages
// (apps/sheetdiff/dist/sheetdiff.html and sheetdiff.artifact.html) against the
// fixture pairs recorded in golden.json by the native engine
// (crates/sheetdiff/tests/golden.rs): the comparison JSON, and the report and
// CSV bytes by length and CRC-32. Then a time ceiling on a big comparison.
//
//   node apps/sheetdiff/tests/dist.test.js [--wasm FILE]
//
// No dependencies: Node 18+ built-ins only.
'use strict';
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const zlib = require('node:zlib');

const APP = path.join(__dirname, '..');
// 50,000 rows x 8 columns, two versions, keyed: compare (with the JSON the page
// parses) and the .xlsx report, each, on one core
const CEILING_MS = { compare: 1500, report: 4000 };
const enc = new TextEncoder();

function load(file) {
  const html = fs.readFileSync(path.join(APP, 'dist', file), 'utf8');
  const b64 = /const SHEETDIFF_WASM_B64 = "([A-Za-z0-9+/=]*)";/.exec(html);
  const glue = /<script id="glue">([\s\S]*?)<\/script>/.exec(html);
  assert.ok(b64 && glue, file + ': engine or glue not found');
  return { html, wasm: Buffer.from(b64[1], 'base64'), glue: glue[1] };
}

async function engine(page) {
  const sheetdiffGlue = new Function(page.glue + '\nreturn sheetdiffGlue;')();
  const { instance } = await WebAssembly.instantiate(page.wasm, {});
  return { call: sheetdiffGlue(instance), memory: instance.exports.memory };
}

function pack(a, b) {
  const out = new Uint8Array(4 + a.length + b.length);
  new DataView(out.buffer).setUint32(0, a.length, true);
  out.set(a, 4);
  out.set(b, 4 + a.length);
  return out;
}

// zlib.crc32 is Node 20.15+ / 22.2+; older Node gets the table version
const CRC_TABLE = Array.from({ length: 256 }, (_, n) => {
  let c = n;
  for (let k = 0; k < 8; k++) c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1;
  return c >>> 0;
});
function crc(b) {
  let c;
  if (typeof zlib.crc32 === 'function') {
    c = zlib.crc32(b);
  } else {
    c = 0xffffffff;
    for (let i = 0; i < b.length; i++) c = CRC_TABLE[(c ^ b[i]) & 0xff] ^ (c >>> 8);
    c ^= 0xffffffff;
  }
  return (c >>> 0).toString(16).padStart(8, '0');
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
  const main = load('sheetdiff.html');
  const art = load('sheetdiff.artifact.html');
  const golden = JSON.parse(fs.readFileSync(path.join(__dirname, 'golden.json'), 'utf8'));
  const fixture = (n) => new Uint8Array(fs.readFileSync(path.join(__dirname, 'fixtures', n)));

  await test('both pages embed the same engine and glue', () => {
    assert.ok(main.wasm.equals(art.wasm));
    assert.equal(main.glue, art.glue);
    assert.ok(main.html.includes('http-equiv="Content-Security-Policy"'));
    assert.ok(!art.html.includes('http-equiv="Content-Security-Policy"'));
    assert.equal(fs.readFileSync(path.join(APP, 'src', 'glue.js'), 'utf8'), main.glue);
  });

  await test('the standalone page names no external address', () => {
    for (const m of main.html.matchAll(/\b(?:src|href|action)\s*=\s*["']([^"']+)["']/gi)) {
      assert.ok(/^(#|data:|blob:)/.test(m[1]), 'unexpected address ' + m[1]);
    }
    assert.ok(!/fetch\(|XMLHttpRequest|WebSocket|EventSource|sendBeacon|importScripts/.test(main.html));
  });

  const wi = process.argv.indexOf('--wasm');
  const fresh = wi > 0 ? { wasm: fs.readFileSync(process.argv[wi + 1]), glue: main.glue } : null;
  const label = fresh ? path.basename(process.argv[wi + 1]) + ' (fresh build)' : 'dist/sheetdiff.html';
  const { call, memory } = await engine(fresh || main);

  for (const g of golden.cases) {
    await test('case ' + g.name, () => {
      const input = pack(fixture(g.old), fixture(g.new));
      const c = call('compare', input, g.opts);
      assert.deepEqual(c.meta, g.compare);
      const r = call('report', input, g.opts);
      assert.equal(r.meta.error, undefined, JSON.stringify(r.meta));
      assert.equal(r.data.length, g.report.bytes, 'report length');
      assert.equal(crc(r.data), g.report.crc32, 'report bytes');
      const v = call('csv', input, g.opts);
      assert.equal(v.data.length, g.csv.bytes, 'csv length');
      assert.equal(crc(v.data), g.csv.crc32, 'csv bytes');
    });
  }

  for (const g of golden.inspect) {
    await test('inspect ' + g.file + ' ' + JSON.stringify(g.opts), () => {
      assert.deepEqual(call('inspect', fixture(g.file), g.opts).meta, g.meta);
    });
  }

  await test('errors come back as metadata, not traps', () => {
    assert.equal(call('compare', new Uint8Array([1]), {}).meta.error, 'input');
    assert.equal(call('inspect', new Uint8Array(0), {}).meta.error, 'empty');
    assert.equal(call('inspect', enc.encode('PK\x03\x04broken'), {}).meta.error, 'zip');
    const a = enc.encode('a,b\n1,2\n');
    assert.equal(call('compare', pack(a, a), { key: ['zz'] }).meta.error, 'key');
    assert.throws(() => call('nope', a, {}));
    // random bytes and damaged workbooks never trap
    const book = fixture('roster-old.xlsx');
    let x = 12345;
    const rnd = (n) => { x = (x * 1103515245 + 12345) >>> 0; return (x >>> 8) % n; };
    for (let n = 0; n < 150; n++) {
      const b = new Uint8Array(1 + (n * 37) % 700);
      for (let i = 0; i < b.length; i++) b[i] = rnd(256);
      call('compare', pack(b, a), {});
      const d = book.slice();
      for (let k = 0; k < 1 + rnd(6); k++) d[rnd(d.length)] = rnd(256);
      call('compare', pack(d, book), {});
      call('inspect', d.subarray(0, rnd(d.length)), {});
    }
  });

  await test('time ceiling: 50,000 x 8, compare ' + CEILING_MS.compare + ' ms, report ' + CEILING_MS.report + ' ms', () => {
    const head = '사번,이름,부서,직급,입사일,연봉,내선,비고\n';
    const DEPTS = ['영업팀', '총무팀', '개발팀', '기획팀', '인사팀'];
    const row = (i, v) => [String(100000 + i), '직원' + i, DEPTS[(i + v) % 5], '사원', '2020-01-' + String(1 + (i % 28)).padStart(2, '0'),
      String(40000000 + (i % 97) * 100000 + (v && i % 50 === 0 ? 500000 : 0)), String(2000 + (i % 900)), ''].join(',');
    const N = 50000;
    const a = [head];
    const b = [head];
    for (let i = 0; i < N; i++) {
      a.push(row(i, 0) + '\n');
      if (i % 100 !== 7) b.push(row(i, i % 500 === 0 ? 1 : 0) + '\n'); // 1% removed
      if (i % 200 === 3) b.push(row(N + i, 0) + '\n'); // 0.5% added
    }
    const input = pack(enc.encode(a.join('')), enc.encode(b.join('')));
    call('compare', input.subarray(0, 4 + 1000), {}); // warm up (an error is fine)
    let t = performance.now();
    const c = call('compare', input, { key: ['사번'] });
    const cmpMs = performance.now() - t;
    assert.equal(c.meta.error, undefined, JSON.stringify(c.meta));
    assert.equal(c.meta.summary.removed, 500);
    assert.equal(c.meta.summary.added, 250);
    t = performance.now();
    const r = call('report', input, { key: ['사번'] });
    const repMs = performance.now() - t;
    console.log(`${label} time: 50,000 x 8 compare ${cmpMs.toFixed(0)} ms (${c.meta.summary.changed_cells} changed cells), report ${repMs.toFixed(0)} ms (${(r.data.length / 1048576).toFixed(1)} MB), wasm memory ${(memory.buffer.byteLength / 1048576).toFixed(0)} MB`);
    assert.ok(cmpMs <= CEILING_MS.compare, 'compare ' + cmpMs.toFixed(0) + ' ms');
    assert.ok(repMs <= CEILING_MS.report, 'report ' + repMs.toFixed(0) + ' ms');
  });

  console.log(`dist.test.js ${label}: ${passed} passed, ${failures} failed (engine ${(fresh || main).wasm.length.toLocaleString('en')} bytes)`);
  process.exit(failures ? 1 : 0);
})();
