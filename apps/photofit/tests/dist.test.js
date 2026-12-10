// Runs what the committed pages (apps/photofit/dist/photofit.html and
// photofit.artifact.html) embed: the WebAssembly engine with its JS glue on the
// recorded photos in tests/fixtures, and fit.js (crop geometry, the rotation
// transforms, the JPEG quality search) against simulated canvases and encoders.
// The real browser encoder is exercised by tests/e2e.js (verify-full).
//
//   node apps/photofit/tests/dist.test.js [--wasm FILE]
//
// No dependencies: Node 18+ built-ins only.
'use strict';
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');

const APP = path.join(__dirname, '..');
const fx = (name) => new Uint8Array(fs.readFileSync(path.join(__dirname, 'fixtures', name)));

function load(file) {
  const html = fs.readFileSync(path.join(APP, 'dist', file), 'utf8');
  const b64 = /const PHOTOFIT_WASM_B64 = "([A-Za-z0-9+/=]*)";/.exec(html);
  const part = (id) => {
    const m = new RegExp('<script id="' + id + '"[^>]*>([\\s\\S]*?)</script>').exec(html);
    return m && m[1];
  };
  const glue = part('glue');
  const fit = part('fit');
  const worker = part('worker');
  assert.ok(b64 && glue && fit && worker, file + ': engine, glue, fit or worker not found');
  return { html, wasm: Buffer.from(b64[1], 'base64'), glue, fit, worker };
}

let failures = 0;
let passed = 0;
async function test(name, f) {
  try {
    await f();
    passed++;
  } catch (e) {
    failures++;
    console.log('FAIL ' + name + '\n  ' + String(e.stack || e).split('\n').slice(0, 8).join('\n  '));
  }
}

// A ZIP reader just big enough for stored entries (what the engine writes for JPEGs).
function unzip(z) {
  const dv = new DataView(z.buffer, z.byteOffset, z.byteLength);
  let e = z.length - 22;
  while (e >= 0 && dv.getUint32(e, true) !== 0x06054b50) e--;
  assert.ok(e >= 0, 'no end record');
  const n = dv.getUint16(e + 10, true);
  let c = dv.getUint32(e + 16, true);
  const out = [];
  for (let i = 0; i < n; i++) {
    assert.equal(dv.getUint32(c, true), 0x02014b50);
    const flags = dv.getUint16(c + 8, true);
    const method = dv.getUint16(c + 10, true);
    const size = dv.getUint32(c + 20, true);
    const nl = dv.getUint16(c + 28, true);
    const xl = dv.getUint16(c + 30, true);
    const cl = dv.getUint16(c + 32, true);
    const lho = dv.getUint32(c + 42, true);
    const name = new TextDecoder().decode(z.subarray(c + 46, c + 46 + nl));
    const lnl = dv.getUint16(lho + 26, true);
    const lxl = dv.getUint16(lho + 28, true);
    const start = lho + 30 + lnl + lxl;
    out.push({ name, utf8: !!(flags & 0x800), method, data: z.subarray(start, start + size) });
    c += 46 + nl + xl + cl;
  }
  return out;
}

// A 2D context that only tracks the transform, to check where the corners of
// the source land on the output for each quarter turn.
function mockCtx(log) {
  let m = [1, 0, 0, 1, 0, 0];
  const mul = (a, b) => [
    a[0] * b[0] + a[2] * b[1], a[1] * b[0] + a[3] * b[1],
    a[0] * b[2] + a[2] * b[3], a[1] * b[2] + a[3] * b[3],
    a[0] * b[4] + a[2] * b[5] + a[4], a[1] * b[4] + a[3] * b[5] + a[5],
  ];
  return {
    fillRect() {},
    setTransform(a, b, c, d, e, f) { m = [a, b, c, d, e, f]; },
    transform(a, b, c, d, e, f) { m = mul(m, [a, b, c, d, e, f]); },
    scale(x, y) { m = mul(m, [x, 0, 0, y, 0, 0]); },
    drawImage(src, x, y, w, h) { log.push({ m: m.slice(), src, x, y, w, h }); },
  };
}
const apply = (m, x, y) => [m[0] * x + m[2] * y + m[4], m[1] * x + m[3] * y + m[5]];

(async () => {
  const main = load('photofit.html');
  const art = load('photofit.artifact.html');

  await test('both pages embed the same engine and scripts, and the sources', () => {
    assert.ok(main.wasm.equals(art.wasm));
    for (const k of ['glue', 'fit', 'worker']) {
      assert.equal(main[k], art[k], k);
      assert.equal(fs.readFileSync(path.join(APP, 'src', k + '.js'), 'utf8'), main[k], k + '.js is current');
    }
    assert.ok(main.html.includes('http-equiv="Content-Security-Policy"'));
    assert.ok(!art.html.includes('http-equiv="Content-Security-Policy"'));
    assert.ok(main.html.length < 1_500_000, 'size budget');
  });

  await test('the pages name no external address and have no network code', () => {
    for (const m of main.html.matchAll(/\b(?:src|href|action)\s*=\s*["']([^"']+)["']/gi)) {
      assert.ok(/^(#|data:|blob:)/.test(m[1]), 'unexpected address ' + m[1]);
    }
    assert.ok(!/fetch\(|XMLHttpRequest|WebSocket|EventSource|sendBeacon|importScripts|navigator\.share/.test(main.html));
  });

  const wi = process.argv.indexOf('--wasm');
  const fresh = wi > 0 ? fs.readFileSync(process.argv[wi + 1]) : null;
  const label = fresh ? path.basename(process.argv[wi + 1]) + ' (fresh build)' : 'dist/photofit.html';
  const glueFn = new Function(main.glue + '\nreturn photofitGlue;')();
  const { instance } = await WebAssembly.instantiate(fresh || main.wasm, {});
  const raw = glueFn(instance);
  const call = (op, bytes, opts) => raw(op, bytes || new Uint8Array(0), opts);
  const PF = new Function(main.fit + '\nreturn PF;')();

  await test('specs: the published pixel sizes and the head guide', () => {
    const s = call('specs', null, {}).meta.specs;
    const got = s.map((t) => [t.id, t.w, t.h, t.dpi, t.kb, t.cm]);
    assert.deepEqual(got, [
      ['passport', 413, 531, 300, 200, '3.5×4.5'],
      ['idcard', 413, 531, 300, 200, '3.5×4.5'],
      ['driver', 413, 531, 300, 200, '3.5×4.5'],
      ['foreign', 413, 531, 300, 200, '3.5×4.5'],
      ['half', 354, 472, 300, 200, '3×4'],
      ['card', 591, 827, 300, 300, '5×7'],
      ['usvisa', 600, 600, 300, 240, '5.08×5.08'],
    ]);
    assert.deepEqual(s[0].guide, { kind: 'official', top: 0.0889, chin_min: 0.8, chin_max: 0.8889, head_min_mm10: 320, head_max_mm10: 360 });
    for (const t of s) assert.ok(t.source.length > 4 && t.rule.length > 4, t.id);
    const c = call('plan', null, { spec: 'custom', unit: 'cm', w: '3', h: '4', dpi: '600', kb: '100' }).meta;
    assert.deepEqual([c.w, c.h, c.limit], [709, 945, 100000]);
    assert.equal(call('plan', null, { spec: 'custom', unit: 'px', w: 5, h: 5 }).meta.error, 'size');
    assert.equal(call('plan', null, { spec: 'passport', kb: -1 }).meta.error, 'kb');
  });

  const photos = ['phone-iphone.jpg', 'phone-samsung.jpg', 'motion-photo.jpg', 'restart-xmpgps.jpg', 'progressive.jpg', 'plain-grey.jpg', 'meta.png', 'lossy.webp', 'canvas-chromium.jpg'];
  const withGps = new Set(['phone-iphone.jpg', 'phone-samsung.jpg', 'motion-photo.jpg', 'restart-xmpgps.jpg', 'meta.png', 'lossy.webp']);

  await test('inspect: location found where it is, HEIC named', () => {
    for (const f of photos) {
      const s = call('inspect', fx(f), {}).meta.summary;
      assert.equal(s.gps, withGps.has(f), f);
      assert.ok(s.browser && s.editable, f);
    }
    const h = call('inspect', fx('header-only.heic'), {}).meta.summary;
    assert.ok(h.heic && !h.browser);
    assert.equal(call('inspect', new Uint8Array([1, 2, 3]), {}).meta.error, 'format');
  });

  await test('clean: no location left, picture bytes untouched, both modes', () => {
    for (const f of photos) {
      for (const mode of ['location', 'all']) {
        const src = fx(f);
        const r = call('clean', src, { mode });
        assert.equal(r.meta.error, undefined, f + ' ' + JSON.stringify(r.meta));
        assert.equal(r.meta.pixels_same, true, f);
        assert.equal(r.meta.after.gps, false, f + ' ' + mode);
        assert.equal(call('inspect', r.data, {}).meta.summary.gps, false, f + ' read again');
        assert.equal(r.meta.size_after, r.data.length);
        if (r.meta.before.orientation && r.meta.before.orientation !== 1) assert.equal(r.meta.after.orientation, r.meta.before.orientation, f);
      }
    }
    assert.equal(call('clean', fx('header-only.heic'), {}).meta.error, 'heic');
  });

  await test('finish: DPI written in place, nothing else in the file', () => {
    const src = fx('canvas-chromium.jpg');
    const r = call('finish', src, { dpi: 300 });
    assert.equal(r.meta.dpi, 300);
    assert.equal(r.meta.clean, true);
    assert.equal(r.data.length, src.length, 'size unchanged, so the search measured the download');
    const p = call('finish', fx('phone-iphone.jpg'), { dpi: 300 });
    assert.equal(p.meta.clean, true);
    assert.equal(p.meta.gps, false);
  });

  await test('zip: Korean names, stored JPEGs, repeats renamed', () => {
    const a = fx('plain-grey.jpg');
    const b = fx('canvas-chromium.jpg');
    const all = new Uint8Array(a.length * 2 + b.length);
    all.set(a, 0);
    all.set(b, a.length);
    all.set(a, a.length + b.length);
    const z = call('zip', all, { files: [['홍길동_여권_413x531.jpg', a.length], ['김철수.jpg', b.length], ['홍길동_여권_413x531.jpg', a.length]] });
    const e = unzip(z.data);
    assert.deepEqual(e.map((x) => x.name), ['홍길동_여권_413x531.jpg', '김철수.jpg', '홍길동_여권_413x531 (2).jpg']);
    assert.ok(e.every((x) => x.utf8 && x.method === 0));
    assert.deepEqual(Array.from(e[1].data), Array.from(b));
    assert.deepEqual(Array.from(e[2].data), Array.from(a));
  });

  await test('engine errors stay metadata on hostile bytes', () => {
    assert.throws(() => call('nope', new Uint8Array(0), {}));
    let x = 99;
    const base = fx('phone-iphone.jpg');
    for (let n = 0; n < 400; n++) {
      const b = base.slice(0, 1 + ((n * 131) % base.length));
      for (let k = 0; k < 3; k++) {
        x = (x * 1103515245 + 12345) >>> 0;
        b[x % b.length] = x >>> 24;
      }
      for (const op of ['inspect', 'clean', 'finish']) {
        const r = call(op, b, { mode: 'all', dpi: 300 });
        assert.equal(typeof r.meta, 'object', op);
        if (!r.meta.error && op === 'clean') assert.equal(r.meta.after.gps, false);
      }
    }
  });

  await test('crop: exact aspect, inside the picture, white margins only when zoomed out', () => {
    let s = 7;
    const rnd = () => ((s = (s * 1103515245 + 12345) >>> 0) / 4294967296);
    for (let i = 0; i < 20000; i++) {
      const W0 = 16 + Math.floor(rnd() * 5000);
      const H0 = 16 + Math.floor(rnd() * 5000);
      const w = 16 + Math.floor(rnd() * 1200);
      const h = 16 + Math.floor(rnd() * 1200);
      const st = { rot: [0, 90, 180, 270][i % 4], zoom: 0.5 + rnd() * 3.5, ux: rnd() * 1.4 - 0.2, uy: rnd() * 1.4 - 0.2 };
      const r = PF.crop(st, W0, H0, w, h);
      const eps = 1e-6 * Math.max(W0, H0);
      assert.ok(Math.abs(r.w * h - r.h * w) < 1e-6 * r.w * h, 'aspect');
      assert.deepEqual([r.W, r.H], st.rot % 180 ? [H0, W0] : [W0, H0]);
      for (const [o, size, full] of [[r.x, r.w, r.W], [r.y, r.h, r.H]]) {
        if (size <= full + eps) assert.ok(o >= -eps && o + size <= full + eps, 'inside');
        else assert.ok(o <= eps && o + size >= full - eps, 'around');
      }
      if (st.zoom >= 1) assert.ok(r.w <= r.W + eps && r.h <= r.H + eps, 'zoom >= 1 never shows white');
    }
    // zoom 1, centred: the largest crop of that aspect, centred
    const r = PF.crop({ rot: 0, zoom: 1, ux: 0.5, uy: 0.5 }, 3000, 4000, 413, 531);
    assert.ok(Math.abs(r.w - 3000) < 1e-9 && Math.abs(r.x) < 1e-9 && Math.abs(r.y - (4000 - r.h) / 2) < 1e-9);
  });

  await test('draw: each quarter turn puts the source corners where they belong', () => {
    const sw = 400;
    const sh = 300;
    for (const rot of [0, 90, 180, 270]) {
      for (const k of [1, 0.25]) {
        const log = [];
        const src = { width: sw * k, height: sh * k };
        // the whole turned picture into an output of the same shape at half size
        const T = PF.rotated(sw, sh, rot);
        const r = { x: 0, y: 0, w: T.W, h: T.H };
        PF.draw(mockCtx(log), src, rot, r, T.W / 2, T.H / 2, k);
        const m = log[0].m;
        // source pixel (x, y) of the upright picture -> where it shows after the turn, halved
        const want = (x, y) => {
          const t = rot === 0 ? [x, y] : rot === 90 ? [sh - y, x] : rot === 180 ? [sw - x, sh - y] : [y, sw - x];
          return [t[0] / 2, t[1] / 2];
        };
        for (const [x, y] of [[0, 0], [sw, 0], [0, sh], [sw, sh], [123, 45]]) {
          const got = apply(m, x * k, y * k);
          const w = want(x, y);
          assert.ok(Math.abs(got[0] - w[0]) < 1e-9 && Math.abs(got[1] - w[1]) < 1e-9, `rot ${rot} k ${k} (${x},${y}) -> ${got} want ${w}`);
        }
      }
    }
    assert.deepEqual([PF.halvings(4000, 413), PF.halvings(800, 413), PF.halvings(413, 413), PF.halvings(100, 413)], [3, 0, 0, 0]);
    assert.equal(PF.halvings(1700, 413), 2);
  });

  // a simulated encoder: size grows with quality and pixels, with a wobble
  function encoder(w, h, wobble) {
    return async (c, q) => {
      const base = (w * h * (0.05 + (q / 100) ** 2.2 * 1.6)) | 0;
      const jitter = wobble ? ((q * 7919) % 13) * 40 : 0;
      return new Uint8Array(base + jitter + 600);
    };
  }
  const canvasStub = (w, h) => ({ width: w, height: h, getContext: () => mockCtx([]) });

  await test('search: the highest quality that fits, q+1 tried and too big, at most 8 encodes', async () => {
    for (const wobble of [false, true]) {
      for (const [w, h] of [[413, 531], [600, 600], [1200, 1600]]) {
        for (const kb of [10, 20, 30, 60, 100, 200, 500, 1000, 0]) {
          const limit = kb * 1000;
          const enc = encoder(w, h, wobble);
          const r = await PF.search(async (q) => ({ size: (await enc(null, q)).length }), limit);
          assert.ok(r.tries.length <= 8, 'encodes ' + r.tries.length);
          if (r.fits) {
            assert.ok(!limit || r.r.size <= limit);
            if (r.q < PF.QMAX) {
              const next = r.tries.find((t) => t[0] === r.q + 1);
              assert.ok(next && next[1] > limit, `${w}x${h} ${kb}KB q${r.q}: q+1 not shown too big ${JSON.stringify(r.tries)}`);
            }
            if (!wobble) {
              // monotone sizes: no higher quality fits at all
              for (let q = r.q + 1; q <= PF.QMAX; q++) assert.ok((await enc(null, q)).length > limit);
            }
          } else {
            assert.ok(r.tries.some((t) => t[0] === PF.QMIN), 'the lowest quality was tried');
            assert.ok(r.r.size > limit);
          }
        }
      }
    }
  });

  await test('fit: fixed sizes keep their pixels; "크기 그대로" shrinks until it fits', async () => {
    const io = (wobble) => ({
      make: canvasStub,
      encode: (c, q) => encoder(c.width, c.height, wobble)(c, q),
      finish: (b) => ({ meta: { clean: true }, data: b }),
    });
    const src = { width: 4000, height: 3000 };
    const r0 = PF.crop({ rot: 90, zoom: 1, ux: 0.5, uy: 0.5 }, 4000, 3000, 413, 531);
    const a = await PF.fit({ src, rot: 90, r: r0, w: 413, h: 531, limit: 200000, dpi: 300, keep: false, k: 1 }, io(false));
    assert.deepEqual([a.w, a.h, a.fits, a.rounds], [413, 531, true, 1]);
    assert.ok(a.data.length <= 200000 && a.encodes <= 8);
    const tiny = await PF.fit({ src, rot: 0, r: r0, w: 413, h: 531, limit: 5000, dpi: 300, keep: false, k: 1 }, io(false));
    assert.equal(tiny.fits, false);
    assert.deepEqual([tiny.w, tiny.h], [413, 531]);
    const whole = { x: 0, y: 0, w: 4000, h: 3000 };
    const b = await PF.fit({ src, rot: 0, r: whole, w: 4000, h: 3000, limit: 500000, dpi: 0, keep: true, k: 1 }, io(true));
    assert.ok(b.fits && b.data.length <= 500000 && b.rounds > 1 && b.w < 4000, JSON.stringify([b.w, b.h, b.rounds, b.q]));
    assert.ok(b.q >= PF.QMIN_KEEP, 'quality stays at 60 or more');
    assert.ok(Math.abs(b.w / b.h - 4 / 3) < 0.01, 'aspect kept');
  });

  await test('names and sizes as the page shows them', () => {
    const t = { name: '반명함판(이력서)' };
    assert.equal(PF.outName('C:\\사진\\IMG_0001.HEIC.jpeg', t, 354, 472), 'IMG_0001.HEIC_반명함판_354x472.jpg');
    assert.equal(PF.outName('.jpg', { name: '미국 비자(DS-160)' }, 600, 600), '.jpg_미국비자_600x600.jpg');
    assert.equal(PF.stem('사진'), '사진');
    assert.equal(PF.ext('a.WEBP'), 'webp');
    assert.equal(PF.kbText(200000), '195.3KB');
    assert.equal(PF.kbText(1023), '0.9KB');
  });

  console.log(`dist.test.js ${label}: ${passed} passed, ${failures} failed (engine ${(fresh || main.wasm).length.toLocaleString('en')} bytes)`);
  process.exit(failures ? 1 : 0);
})();
