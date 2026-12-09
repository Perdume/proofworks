// Runs the WebAssembly engine and JS glue embedded in the committed pages
// (apps/img2pdf/dist/img2pdf.html and img2pdf.artifact.html), or a fresh
// build with --wasm FILE, against the cases in golden.json: every PDF equals
// tests/expected/<name>.pdf byte for byte (the native engine is held to the
// same files by crates/img2pdf/tests/golden.rs), refused files say why, the
// PNG writer round-trips through the engine, errors stay metadata, and the
// engine keeps a throughput floor.
//
//   node apps/img2pdf/tests/dist.test.js [--wasm target/wasm32-unknown-unknown/release/img2pdf.wasm]
//
// No dependencies: Node 18+ built-ins only.
'use strict';
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');

const APP = path.join(__dirname, '..');
const FIX = path.join(__dirname, 'fixtures');
// build: JPEG files concatenated, metadata stripped and wrapped into pages, on one core
const FLOOR_MBPS = 60; // measured 260 MB/s on 4 vCPU

function load(file) {
  const html = fs.readFileSync(path.join(APP, 'dist', file), 'utf8');
  const b64 = /const IMG2PDF_WASM_B64 = "([A-Za-z0-9+/=]*)";/.exec(html);
  const glue = /<script id="glue">([\s\S]*?)<\/script>/.exec(html);
  assert.ok(b64 && glue, file + ': engine or glue not found');
  return { html, wasm: Buffer.from(b64[1], 'base64'), glue: glue[1] };
}

async function engine(wasm, glue) {
  const img2pdfGlue = new Function(glue + '\nreturn img2pdfGlue;')();
  const { instance } = await WebAssembly.instantiate(wasm, {});
  return img2pdfGlue(instance);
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

function caseInput(c) {
  const parts = c.files.map((f) => fs.readFileSync(path.join(FIX, f)));
  const input = Buffer.concat(parts);
  const images = parts.map((p, i) => ({ len: p.length, turns: c.turns[i] }));
  return { input: new Uint8Array(input), opts: { ...c.opts, images } };
}

(async () => {
  const wi = process.argv.indexOf('--wasm');
  const main = load('img2pdf.html');
  const art = load('img2pdf.artifact.html');
  const label = wi > 0 ? 'fresh wasm build' : 'committed page';
  const call = await engine(wi > 0 ? fs.readFileSync(process.argv[wi + 1]) : main.wasm, main.glue);
  const golden = JSON.parse(fs.readFileSync(path.join(__dirname, 'golden.json'), 'utf8'));

  await test('both pages embed the same engine and glue', () => {
    assert.ok(main.wasm.equals(art.wasm));
    assert.equal(main.glue, art.glue);
    assert.ok(main.html.includes('http-equiv="Content-Security-Policy"'));
    assert.ok(!art.html.includes('http-equiv="Content-Security-Policy"'));
    assert.equal(fs.readFileSync(path.join(APP, 'src', 'glue.js'), 'utf8'), main.glue);
  });

  await test('the standalone page names no external address', () => {
    const urls = main.html.match(/\b(?:https?|wss?|ftp):\/\/[^\s"'<>)]+/g) || [];
    assert.deepEqual(urls, []);
    assert.ok(!/\bfetch\(|XMLHttpRequest|navigator\.sendBeacon|new WebSocket|EventSource/.test(main.html));
  });

  await test('golden cases equal the expected PDFs byte for byte', () => {
    for (const c of golden.cases) {
      const { input, opts } = caseInput(c);
      const r = call('build', input, opts);
      assert.ok(!r.meta.error, c.name + ': ' + JSON.stringify(r.meta));
      const want = fs.readFileSync(path.join(__dirname, 'expected', c.name + '.pdf'));
      assert.ok(Buffer.from(r.data).equals(want), c.name + ': differs from expected/' + c.name + '.pdf');
      assert.equal(r.meta.pages.length, c.files.length);
      assert.equal(r.meta.bytes, want.length);
    }
  });

  await test('phone photos lose their location, and the meta says so', () => {
    const c = golden.cases.find((x) => x.name === 'phones');
    const { input, opts } = caseInput(c);
    const r = call('build', input, opts);
    assert.deepEqual(r.meta.pages.map((p) => p.gps_removed), [true, true, true, true, true]);
    assert.deepEqual(r.meta.pages.map((p) => p.orientation), [6, 6, 1, 1, 8]);
    const pdf = Buffer.from(r.data);
    assert.equal(pdf.indexOf('Exif\0\0'), -1);
    assert.equal(pdf.indexOf('<x:xmpmeta'), -1);
  });

  await test('refused files say why', () => {
    for (const r of golden.refused) {
      const d = new Uint8Array(fs.readFileSync(path.join(FIX, r.file)));
      const i = call('inspect', d, {});
      assert.equal(i.meta.direct, false, r.file);
      assert.equal(i.meta.reason, r.reason, r.file);
      const b = call('build', d, { images: [{ len: d.length }] });
      assert.ok(b.meta.error && b.data.length === 0, r.file);
    }
    const heic = call('inspect', new Uint8Array(fs.readFileSync(path.join(FIX, 'header-only.heic'))), {});
    assert.equal(heic.meta.format, 'heic');
  });

  await test('canvas pixels become a PNG the engine takes as it is', () => {
    const w = 37, h = 11;
    const rgba = new Uint8Array(w * h * 4);
    for (let i = 0; i < w * h; i++) rgba.set([i % 256, (i * 7) % 256, (i * 13) % 256, i % 5 ? 255 : 128], i * 4);
    const p = call('png', rgba, { width: w, height: h });
    assert.equal(p.meta.color, 'rgb');
    const i = call('inspect', p.data, {});
    assert.equal(i.meta.direct, true);
    assert.deepEqual([i.meta.width, i.meta.height], [w, h]);
    const g = call('png', new Uint8Array(4 * 4).fill(200), { width: 2, height: 2 });
    assert.equal(g.meta.color, 'gray');
    const bad = call('png', rgba, { width: w, height: h + 1 });
    assert.ok(bad.meta.error);
  });

  await test('errors stay metadata', () => {
    const d = new Uint8Array(fs.readFileSync(path.join(FIX, 'orient-1.jpg')));
    for (const o of [{ images: [{ len: 3 }] }, { images: [] }, { paper: 'b5', images: [{ len: d.length }] }]) {
      const r = call('build', d, o);
      assert.ok(r.meta.error && r.data.length === 0, JSON.stringify(o));
    }
    assert.ok(call('png', d, { width: 0, height: 0 }).meta.error);
  });

  await test(`build keeps ${FLOOR_MBPS} MB/s`, () => {
    // 2,000 phone photos (the iPhone-style fixture: EXIF, XMP, ICC, a secondary image with GPS)
    const one = new Uint8Array(fs.readFileSync(path.join(FIX, 'phone-iphone.jpg')));
    const n = 2000;
    const input = new Uint8Array(one.length * n);
    for (let i = 0; i < n; i++) input.set(one, i * one.length);
    const opts = { images: Array.from({ length: n }, () => ({ len: one.length })) };
    call('build', input, opts);
    const t = process.hrtime.bigint();
    const r = call('build', input, opts);
    const s = Number(process.hrtime.bigint() - t) / 1e9;
    assert.equal(r.meta.pages.length, n);
    const mbps = input.length / 1e6 / s;
    console.log(`  build: ${n} photos, ${(input.length / 1e6).toFixed(1)} MB in ${(s * 1000).toFixed(0)} ms = ${mbps.toFixed(0)} MB/s`);
    assert.ok(mbps >= FLOOR_MBPS, `${mbps.toFixed(0)} MB/s is under the floor`);
  });

  console.log(`dist test (${label}): ${passed} passed, ${failures} failed`);
  process.exit(failures ? 1 : 0);
})();
