// Runs the WebAssembly engine and JS glue embedded in the committed pages
// (apps/safecopy/dist/safecopy.html and safecopy.artifact.html), or a fresh
// build with --wasm FILE:
//   * the 14 P33 PDFs give P33's verdicts, the same report as the native CLI
//     (`safecopy check --json`, when target/debug/safecopy exists), and never
//     the hidden text;
//   * the P32 photos: GPS, EXIF thumbnail bytes, bytes after IEND;
//   * box verdicts and the thumbnail comparison on grey pixels;
//   * the PDF copy, its AES-256 lock and the check before download;
//   * errors stay metadata; a throughput floor for the box finder.
//
//   node apps/safecopy/tests/dist.test.js [--wasm target/wasm32-unknown-unknown/release/safecopy.wasm]
//
// No dependencies: Node 18+ built-ins only.
'use strict';
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const { execFileSync } = require('node:child_process');

const ROOT = path.join(__dirname, '..', '..', '..');
const APP = path.join(__dirname, '..');
const DATA = path.join(ROOT, 'crates', 'safecopy', 'tests', 'data');
const NATIVE = path.join(ROOT, 'target', 'debug', 'safecopy');
const FLOOR_MPX = 2; // find_boxes + verdicts, megapixels a second on one core (measured 7-8 on 4 vCPU)

function load(file) {
  const html = fs.readFileSync(path.join(APP, 'dist', file), 'utf8');
  const b64 = /const SAFECOPY_WASM_B64 = "([A-Za-z0-9+/=]*)";/.exec(html);
  const glue = /<script id="glue">([\s\S]*?)<\/script>/.exec(html);
  assert.ok(b64 && glue, file + ': engine or glue not found');
  return { html, wasm: Buffer.from(b64[1], 'base64'), glue: glue[1] };
}
async function engine(wasm, glue) {
  const g = new Function(glue + '\nreturn safecopyGlue;')();
  const { instance } = await WebAssembly.instantiate(wasm, {});
  return g(instance);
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
const read = (p) => new Uint8Array(fs.readFileSync(path.join(DATA, p)));
const cat = (...parts) => { const b = Buffer.concat(parts.map((p) => Buffer.from(p))); return new Uint8Array(b); };
const rows = (p) => fs.readFileSync(path.join(DATA, p), 'utf8').split('\n').filter((l) => l && !l.startsWith('#')).map((l) => l.split('\t'));

// P32's paper: 228 +- 4 with ink strokes, `flat` boxes filled with one value
function page(w, h, flat) {
  const px = new Uint8Array(w * h);
  let s = 12345;
  for (let i = 0; i < px.length; i++) {
    s = (Math.imul(s, 1103515245) + 12345) >>> 0;
    const n = ((s >>> 16) % 9) - 4;
    const x = i % w, y = (i / w) | 0;
    px[i] = (((x / 7 | 0) + (y / 11 | 0)) % 5 === 0 ? 40 : 228) + n;
  }
  for (const [x0, y0, bw, bh, v] of flat || []) for (let y = y0; y < y0 + bh; y++) px.fill(v, y * w + x0, y * w + x0 + bw);
  return px;
}
const rng = (seed) => Array.from({ length: 140 }, (_, i) => ((i * 37 + seed) & 255).toString(16).padStart(2, '0')).join('');

(async () => {
  const wi = process.argv.indexOf('--wasm');
  const main = load('safecopy.html');
  const art = load('safecopy.artifact.html');
  const label = wi > 0 ? 'fresh wasm build' : 'committed page';
  const call = await engine(wi > 0 ? fs.readFileSync(process.argv[wi + 1]) : main.wasm, main.glue);

  await test('both pages embed the same engine', () => {
    assert.ok(main.wasm.equals(art.wasm));
    assert.equal(main.glue, art.glue);
    assert.match(main.html, /<meta http-equiv="Content-Security-Policy" content="default-src 'none';/);
    assert.ok(!/Content-Security-Policy/.test(art.html));
  });

  let native = 0;
  await test('P33 PDFs: verdicts, native == wasm, no hidden text', () => {
    const v = rows('pdf/verdicts.tsv');
    assert.equal(v.length, 14);
    for (const [name, trap, kinds] of v) {
      const pdf = read(`pdf/${name}.pdf`);
      const needs = call('pdfneeds', pdf, {});
      assert.ok(!needs.meta.error, name + JSON.stringify(needs.meta));
      assert.equal(needs.data.length, needs.meta.needs.reduce((a, n) => a + n.len, 0));
      for (let o = 0, k = 0; k < needs.meta.needs.length; o += needs.meta.needs[k].len, k++) {
        assert.deepEqual([...needs.data.subarray(o, o + 2)], [0xff, 0xd8], name + ': a need is not a JPEG');
      }
      const r = call('pdfcheck', pdf, { pdf_len: pdf.length, tiles: [] });
      assert.ok(!r.meta.error, name + JSON.stringify(r.meta));
      const got = [...new Set(r.meta.pages.flatMap((p) => p.left).concat(r.meta.old).map((l) => l.kind))].sort();
      assert.deepEqual(got, kinds === '-' ? [] : kinds.split(';'), name);
      assert.equal(r.meta.ok, trap === 'ok', name);
      const s = JSON.stringify(r.meta);
      assert.ok(!s.includes('1234567') && !s.includes('GILDONG'), name + ': hidden text in the report');
      if (fs.existsSync(NATIVE)) {
        let out;
        try { out = execFileSync(NATIVE, ['check', '--json', path.join(DATA, 'pdf', name + '.pdf')], { encoding: 'utf8' }); } catch (e) { out = e.stdout; }
        const n = JSON.parse(out);
        assert.deepEqual(n.pages, r.meta.pages, name + ': native pages differ');
        assert.deepEqual(n.old, r.meta.old, name + ': native old differs');
        assert.equal(n.ok, r.meta.ok, name);
        native++;
      }
    }
  });

  await test('P32 photos: facts and thumbnail bytes', () => {
    const card = read('photo/card-photo.jpg');
    const r = call('inspect', card, {});
    assert.equal(r.meta.format, 'jpeg');
    assert.deepEqual([r.meta.width, r.meta.height, r.meta.orientation, r.meta.has_gps, r.meta.has_thumbnail], [1024, 720, 1, true, true]);
    assert.deepEqual([...r.data], [...card.subarray(r.meta.thumbnail[0], r.meta.thumbnail[1])]);
    assert.deepEqual([...r.data.subarray(0, 2)], [0xff, 0xd8]);
    assert.equal(call('inspect', read('photo/card-photo-rot6.jpg'), {}).meta.orientation, 6);
    assert.ok(call('inspect', read('photo/trap-png-trailer.png'), {}).meta.trailer > 30000);
    const ok = call('inspect', read('photo/ok-opaque.jpg'), {});
    assert.deepEqual([ok.meta.has_exif, ok.meta.has_thumbnail, ok.meta.trailer, ok.data.length], [false, false, 0, 0]);
    const heic = call('inspect', new Uint8Array(fs.readFileSync(path.join(ROOT, 'crates/jpegmeta/tests/data/fixtures/iphone.heic'))), {});
    assert.equal(heic.meta.format, 'heic');
  });

  await test('box verdicts and the thumbnail comparison', () => {
    const px = page(320, 200, [[48, 64, 96, 32, 0]]);
    let m = call('judge', px, { w: 320, h: 200, boxes: [[48, 64, 96, 32]] }).meta;
    assert.deepEqual([m.boxes[0].kind, m.boxes[0].safe, m.boxes[0].found], ['opaque', true, false]);
    m = call('judge', px, { w: 320, h: 200 }).meta;
    assert.ok(m.boxes.some((b) => b.found && b.kind === 'opaque'));
    m = call('judge', px, { w: 320, h: 200, boxes: [[180, 64, 96, 32]] }).meta;
    assert.equal(m.boxes[0].safe, false);
    // a thumbnail made before the cover
    const before = page(320, 200);
    const shrink = (p) => { const t = new Uint8Array(80 * 50); for (let y = 0; y < 50; y++) for (let x = 0; x < 80; x++) { let s = 0; for (let dy = 0; dy < 4; dy++) for (let dx = 0; dx < 4; dx++) s += p[(y * 4 + dy) * 320 + x * 4 + dx]; t[y * 80 + x] = (s / 16) | 0; } return t; };
    assert.deepEqual(call('thumbleak', cat(px, shrink(before)), { w: 320, h: 200, tw: 80, th: 50, boxes: [[48, 64, 96, 32]] }).meta, { leaks: [[48, 64, 96, 32]] });
    assert.deepEqual(call('thumbleak', cat(px, shrink(px)), { w: 320, h: 200, tw: 80, th: 50, boxes: [[48, 64, 96, 32]] }).meta, { leaks: [] });
  });

  await test('the PDF copy, its lock and the check before download', () => {
    const jpeg = read('photo/ok-opaque.jpg');
    const plain = call('pdf', jpeg, { width_mm: 85.6, margin_mm: 5 });
    assert.deepEqual(plain.meta, { bytes: plain.data.length, locked: false });
    assert.deepEqual([...call('embedded', plain.data, {}).data], [...jpeg]);
    const lock = call('pdf', jpeg, { width_mm: 85.6, margin_mm: 5, password: '열려라 참깨', rng: rng(1) });
    assert.equal(lock.meta.locked, true);
    assert.ok(Buffer.from(lock.data).includes('/AESV3'));
    assert.deepEqual([...call('embedded', lock.data, { password: '열려라 참깨' }).data], [...jpeg]);
    assert.ok(call('embedded', lock.data, { password: '열려라' }).meta.error);
    assert.ok(call('embedded', lock.data, {}).meta.error);
    assert.ok(!Buffer.from(lock.data).equals(Buffer.from(call('pdf', jpeg, { password: '열려라 참깨', rng: rng(2) }).data)));
    assert.ok(call('pdf', jpeg, { password: 'pw', rng: '00' }).meta.error, 'a lock without randomness');
    const g = page(856, 540, [[480, 224, 208, 48, 0]]);
    const boxes = [[480, 224, 208, 48]];
    let c = call('check', cat(lock.data, g), { file_len: lock.data.length, kind: 'pdf', password: '열려라 참깨', w: 856, h: 540, boxes }).meta;
    assert.equal(c.ok, true, JSON.stringify(c));
    assert.deepEqual(c.checks.map((x) => x.id), ['lock', 'pdf-open', 'pdf-pages', 'pdf-text', 'pdf-info', 'pdf-image', 'format', 'metadata', 'gps', 'thumbnail', 'trailer', 'box']);
    c = call('check', cat(jpeg, g), { file_len: jpeg.length, kind: 'jpeg', w: 856, h: 540, boxes }).meta;
    assert.equal(c.ok, true);
    // a phone photo is refused, and so is a box that is not opaque
    const card = read('photo/card-photo.jpg');
    c = call('check', cat(card, page(1024, 720)), { file_len: card.length, kind: 'jpeg', w: 1024, h: 720, boxes: [[100, 100, 200, 60]] }).meta;
    assert.deepEqual(c.checks.filter((x) => !x.ok).map((x) => x.id), ['metadata', 'gps', 'thumbnail', 'box']);
  });

  await test('errors are metadata', () => {
    assert.throws(() => call('nope', new Uint8Array(0), {}), /not a function/); // no such export
    assert.equal(call('judge', new Uint8Array(10), { w: 5, h: 5 }).meta.error, 'judge');
    assert.match(call('pdfcheck', new TextEncoder().encode('hello'), { pdf_len: 5 }).meta.message, /not-pdf/);
    assert.equal(call('inspect', new Uint8Array([1, 2, 3]), {}).meta.error, 'inspect');
    assert.equal(call('check', new Uint8Array(4), { file_len: 9 }).meta.error, 'check');
  });

  let mpx = 0;
  await test('throughput floor', () => {
    // P32's paper (a slow pattern plus noise) with two covers
    const w = 2000, h = 1500;
    const px = new Uint8Array(w * h);
    let s = 7;
    for (let y = 0, i = 0; y < h; y++) {
      for (let x = 0; x < w; x++, i++) {
        s = (Math.imul(s, 1103515245) + 12345) >>> 0;
        px[i] = Math.round(200 + 14 * Math.sin(x / 97) * Math.cos(y / 71) + ((s >>> 16) % 7) - 3);
      }
    }
    for (const [x0, y0, bw, bh, v] of [[400, 304, 320, 64, 0], [912, 704, 400, 96, 255]]) for (let y = y0; y < y0 + bh; y++) px.fill(v, y * w + x0, y * w + x0 + bw);
    const t0 = process.hrtime.bigint();
    const m = call('judge', px, { w, h }).meta;
    const secs = Number(process.hrtime.bigint() - t0) / 1e9;
    assert.ok(m.boxes.filter((b) => b.kind === 'opaque').length >= 2, JSON.stringify(m));
    mpx = w * h / 1e6 / secs;
    assert.ok(mpx >= FLOOR_MPX, `${mpx.toFixed(1)} Mpx/s under the floor ${FLOOR_MPX}`);
  });

  if (failures) {
    console.log(`dist.test (${label}): ${failures} failed, ${passed} passed`);
    process.exit(1);
  }
  console.log(`dist.test (${label}): ${passed} groups ok; 14 P33 PDFs as P33 judges them` +
    (native ? `, native == wasm on ${native}` : ', native CLI not built') + `; box finder ${mpx.toFixed(1)} Mpx/s`);
})();
