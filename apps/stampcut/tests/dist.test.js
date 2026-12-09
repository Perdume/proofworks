// Node test of the engine embedded in the committed page (default) or of a
// fresh build (--wasm PATH): every case in cases.json gives exactly its
// expected PNG (so the same alpha mask, size and pHYs as the native build),
// inspect / zip / errors stay metadata, 300 random pictures and options run
// without a trap and deterministically, and a 12-megapixel photo is timed.
//
//   node apps/stampcut/tests/dist.test.js [--wasm target/wasm32-unknown-unknown/release/stampcut.wasm]
'use strict';
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const { stampcutGlue } = require('../src/glue.js');
const { decode, alpha } = require('./png.js');

const APP = path.join(__dirname, '..');
const FIX = path.join(__dirname, 'fixtures');
const cases = JSON.parse(fs.readFileSync(path.join(__dirname, 'cases.json'), 'utf8'));

async function main() {
  const i = process.argv.indexOf('--wasm');
  let wasm, label;
  if (i > 0) {
    wasm = fs.readFileSync(process.argv[i + 1]);
    label = 'fresh build';
  } else {
    const html = fs.readFileSync(path.join(APP, 'dist', 'stampcut.html'), 'utf8');
    wasm = Buffer.from(html.match(/const STAMPCUT_WASM_B64 = "([A-Za-z0-9+/=]+)"/)[1], 'base64');
    label = 'committed page';
  }
  const { instance } = await WebAssembly.instantiate(wasm, {});
  const call = stampcutGlue(instance);

  // the shared cases: byte for byte
  for (const c of cases.cases) {
    const img = decode(fs.readFileSync(path.join(FIX, c.fixture)));
    const r = call('export', img.rgba, { ...c.opts, width: img.width, height: img.height });
    assert.equal(r.meta.error, undefined, c.name + ': ' + JSON.stringify(r.meta));
    const want = fs.readFileSync(path.join(__dirname, 'expected', c.name + '.png'));
    assert.ok(Buffer.from(r.data).equals(want), c.name + ': differs from expected/' + c.name + '.png');
    const got = decode(r.data);
    assert.deepEqual(alpha(got.rgba), alpha(decode(want).rgba));
    assert.ok(got.crcOk, c.name + ': chunk CRCs');
    if (c.opts.size_mm) assert.equal(Math.max(got.width, got.height), Math.round((c.opts.size_mm * c.opts.dpi) / 25.4), c.name + ': long side');
    assert.equal(got.dpi.ppm, Math.round(c.opts.dpi / 0.0254), c.name + ': pHYs');
    assert.deepEqual(got.types, ['IHDR', 'pHYs', 'IDAT', 'IEND'], c.name + ': no metadata besides pHYs');
  }

  // inspect: the JPEG fixture, a scan's DPI, a HEIC header, junk
  const jpg = call('inspect', fs.readFileSync(path.join(FIX, 'seal-square-photo.jpg')), {}).meta;
  assert.equal(jpg.format, 'jpeg');
  assert.equal(jpg.width, 520);
  assert.equal(call('inspect', fs.readFileSync(path.join(FIX, 'seal-round-scan.png')), {}).meta.dpi, 300);
  const heic = Buffer.concat([Buffer.from([0, 0, 0, 24]), Buffer.from('ftypheic'), Buffer.alloc(4), Buffer.from('mif1heic')]);
  assert.equal(call('inspect', heic, {}).meta.heic, true);
  assert.equal(call('inspect', Buffer.from('hello'), {}).meta.error, 'unknown_format');

  // zip: names in UTF-8, stored
  const te = new TextEncoder();
  const parts = [[te.encode('도장_투명.png'), new Uint8Array([1, 2, 3])], [te.encode('b.png'), new Uint8Array(0)]];
  const packed = Buffer.concat(parts.flatMap(([n, d]) => [u32(n.length), Buffer.from(n), u32(d.length), Buffer.from(d)]));
  const z = call('zip', packed, {});
  assert.equal(z.meta.files, 2);
  assert.equal(Buffer.from(z.data).readUInt32LE(0), 0x04034b50);
  assert.ok(Buffer.from(z.data).includes(Buffer.from('도장_투명.png')));

  // errors are metadata, never a trap
  const small = new Uint8Array(4 * 4 * 4).fill(200);
  for (const [opts, code] of [
    [{ width: 4, height: 5 }, 'bad_size'],
    [{ width: 4, height: 4, size_mm: 10 }, 'bad_target'],
    [{ width: 4, height: 4, crop: [3, 3, 4, 4] }, 'bad_crop'],
    [{ width: 4, height: 4, ink: 'pink' }, 'options'],
    [{ width: 4, height: 4 }, 'no_ink'],
  ]) {
    assert.equal(call('export', small, opts).meta.error, code, JSON.stringify(opts));
  }
  assert.throws(() => call('nope', small, {}), /not a function/);

  // 300 random pictures and options: no trap, same bytes twice
  let seed = 12345;
  const rnd = (n) => { seed = (seed * 1103515245 + 12345) >>> 0; return (seed >>> 8) % n; };
  let made = 0;
  for (let k = 0; k < 300; k++) {
    const w = 1 + rnd(40), h = 1 + rnd(40);
    const px = new Uint8Array(w * h * 4);
    const ink = [rnd(256), rnd(256), rnd(256)];
    for (let p = 0; p < w * h; p++) {
      const on = rnd(4) === 0;
      px.set(on ? [...ink, 255] : [230 + rnd(25), 230 + rnd(25), 220 + rnd(35), rnd(3) ? 255 : rnd(256)], p * 4);
    }
    const opts = {
      width: w, height: h,
      ink: ['auto', 'red', 'blue', 'black', '#' + ink.map((v) => v.toString(16).padStart(2, '0')).join('')][rnd(5)],
      softness: rnd(101), flatten: rnd(2) === 0, rotate: [0, 90, 180, -7.5, 33][rnd(5)],
    };
    if (rnd(2)) opts.threshold = rnd(256);
    if (rnd(2)) { opts.size_mm = 1 + rnd(30); opts.dpi = [96, 300, 600][rnd(3)]; }
    if (rnd(3) === 0) opts.crop = [rnd(w), rnd(h), 1 + rnd(w), 1 + rnd(h)];
    const a = call(rnd(2) ? 'export' : 'preview', px, opts);
    if (!a.meta.error) made++;
    else assert.ok(['no_ink', 'bad_crop'].includes(a.meta.error), JSON.stringify(a.meta));
  }
  assert.ok(made > 100, `only ${made} of 300 random pictures had ink`);
  const one = decode(fs.readFileSync(path.join(FIX, 'sign-black-photo.png')));
  const o = { width: one.width, height: one.height, rotate: 13, size_mm: 30, dpi: 300 };
  assert.ok(Buffer.from(call('export', one.rgba, o).data).equals(Buffer.from(call('export', one.rgba, o).data)));

  // a 12-megapixel phone photo (4000 x 3000) with a seal in it
  const W = 4000, H = 3000;
  const big = new Uint8Array(W * H * 4);
  for (let y = 0; y < H; y++) {
    for (let x = 0; x < W; x++) {
      const d = Math.hypot(x - 2000, y - 1500);
      const shade = 1 - 0.25 * (x / W);
      const on = (d > 560 && d < 600) || (d < 450 && ((x >> 5) + (y >> 6)) % 3 === 0);
      const c = on ? [200, 35, 45] : [244, 240, 230];
      big.set([c[0] * shade, c[1] * shade, c[2] * shade, 255], (y * W + x) * 4);
    }
  }
  let t = Date.now();
  const e = call('export', big, { width: W, height: H, size_mm: 24, dpi: 300 });
  const ms = Date.now() - t;
  assert.equal(e.meta.error, undefined, JSON.stringify(e.meta));
  assert.equal(e.meta.width, 283);
  t = Date.now();
  call('preview', big.subarray(0, 1400 * 1050 * 4), { width: 1400, height: 1050 });
  const pms = Date.now() - t;
  assert.ok(ms < 20000, `12 MP export took ${ms} ms`);
  console.log(`stampcut ${label}: ${cases.cases.length} cases byte for byte, inspect/zip/errors, 300 random (${made} with ink), ` +
    `12 MP export ${ms} ms, 1.5 MP preview ${pms} ms (WASM ${wasm.length.toLocaleString()} B)`);
}

function u32(n) { const b = Buffer.alloc(4); b.writeUInt32LE(n); return b; }

main().catch((e) => { console.error(e); process.exit(1); });
