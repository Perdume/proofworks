// Runs the WebAssembly engine and JS glue embedded in the committed pages
// (apps/photosort/dist/photosort.html and photosort.artifact.html), or a fresh
// build with --wasm FILE, against golden.json, the file the native engine is
// held to by crates/photosort/tests/golden.rs:
//   - every fixture through photosortScan, the page's own reader, as a whole
//     file and again by ranges (the path for files over 64 MB): capture time,
//     its source and SHA-256 as expected, and the two readings equal
//   - the dHash of every fixture thumbnail, and each plan case (names,
//     folders, identical and similar sets) as expected
//   - the default plan's ZIP assembled the way the page does (engine headers
//     around the original files): byte for byte the native engine's archive,
//     read back by a small reader here (names, CRC-32, DOS times, the list)
//   - errors stay metadata; throughput floors for hashing and planning
//
//   node apps/photosort/tests/dist.test.js [--wasm target/wasm32-unknown-unknown/release/photosort.wasm]
//
// No dependencies: Node 20+ built-ins only.
'use strict';
const assert = require('node:assert/strict');
const crypto = require('node:crypto');
const fs = require('node:fs');
const path = require('node:path');

const APP = path.join(__dirname, '..');
const ALBUM = path.join(__dirname, 'fixtures', 'album');
const THUMBS = path.join(__dirname, 'thumbs');
// SHA-256 + CRC-32 over a file read in 8 MB slices, on one core
const HASH_FLOOR_MBPS = 60;
// a plan of 20,000 files (the page replans on every option change)
const PLAN_CEILING_MS = 4000; // measured 1.5 s on 4 vCPU (every pair of photos compared)

function load(file) {
  const html = fs.readFileSync(path.join(APP, 'dist', file), 'utf8');
  const b64 = /const PHOTOSORT_WASM_B64 = "([A-Za-z0-9+/=]*)";/.exec(html);
  const glue = /<script id="glue">([\s\S]*?)<\/script>/.exec(html);
  assert.ok(b64 && glue, file + ': engine or glue not found');
  return { html, wasm: Buffer.from(b64[1], 'base64'), glue: glue[1] };
}

async function engine(wasm, glue) {
  const g = new Function(glue + '\nreturn { photosortGlue, photosortScan };')();
  const { instance } = await WebAssembly.instantiate(wasm, {});
  return { call: g.photosortGlue(instance), scan: g.photosortScan };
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

function album() {
  const out = [];
  (function walk(dir, rel) {
    for (const n of fs.readdirSync(dir).sort()) {
      const p = path.join(dir, n);
      if (fs.statSync(p).isDirectory()) walk(p, rel + '/' + n);
      else out.push({ path: rel + '/' + n, bytes: fs.readFileSync(p) });
    }
  })(ALBUM, 'album');
  // the Rust test sorts by file name bytes; JS sort is by UTF-16 units, the same here
  return out;
}

const CRC = new Uint32Array(256).map((_, n) => {
  let c = n;
  for (let k = 0; k < 8; k++) c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1;
  return c >>> 0;
});
function crc32(b) {
  let c = 0xffffffff;
  for (let i = 0; i < b.length; i++) c = CRC[(c ^ b[i]) & 0xff] ^ (c >>> 8);
  return (c ^ 0xffffffff) >>> 0;
}

// A small ZIP reader: the central directory, each local header, stored data.
function readZip(z) {
  const v = new DataView(z.buffer, z.byteOffset, z.byteLength);
  let e = z.length - 22;
  while (e >= 0 && v.getUint32(e, true) !== 0x06054b50) e--;
  assert.ok(e >= 0, 'no end of central directory');
  const n = v.getUint16(e + 10, true);
  let at = v.getUint32(e + 16, true);
  assert.equal(at + v.getUint32(e + 12, true), e, 'central directory ends at the EOCD');
  const out = [];
  for (let k = 0; k < n; k++) {
    assert.equal(v.getUint32(at, true), 0x02014b50);
    const flags = v.getUint16(at + 8, true);
    const method = v.getUint16(at + 10, true);
    const time = v.getUint16(at + 12, true);
    const date = v.getUint16(at + 14, true);
    const crc = v.getUint32(at + 16, true);
    const csize = v.getUint32(at + 20, true);
    const usize = v.getUint32(at + 24, true);
    const nl = v.getUint16(at + 28, true);
    const xl = v.getUint16(at + 30, true);
    const cl = v.getUint16(at + 32, true);
    const local = v.getUint32(at + 42, true);
    const name = Buffer.from(z.subarray(at + 46, at + 46 + nl)).toString('utf8');
    assert.equal(v.getUint32(local, true), 0x04034b50, name + ': local header');
    const lnl = v.getUint16(local + 26, true);
    const lxl = v.getUint16(local + 28, true);
    assert.equal(Buffer.from(z.subarray(local + 30, local + 30 + lnl)).toString('utf8'), name);
    const data = z.subarray(local + 30 + lnl + lxl, local + 30 + lnl + lxl + csize);
    const dos = `${(date >> 9) + 1980}-${String((date >> 5) & 15).padStart(2, '0')}-${String(date & 31).padStart(2, '0')} ` +
      `${String(time >> 11).padStart(2, '0')}:${String((time >> 5) & 63).padStart(2, '0')}:${String((time & 31) * 2).padStart(2, '0')}`;
    out.push({ name, flags, method, crc, csize, usize, data, dos });
    at += 46 + nl + xl + cl;
  }
  return out;
}

function planItems(scanned, dhash) {
  return scanned.map((s) => {
    const o = {
      path: s.path, size: s.hash.size, sha256: s.hash.sha256, kind: s.info.kind, ext: s.info.ext,
      when: s.info.when, pixels: (s.info.width || 0) * (s.info.height || 0),
    };
    if (s.info.camera) o.camera = s.info.camera;
    if (dhash[s.path]) o.dhash = dhash[s.path];
    return o;
  });
}

function unixOf(when, zone) {
  const m = /^(\d{4})-(\d\d)-(\d\d) (\d\d):(\d\d):(\d\d)$/.exec(when.at);
  return Date.UTC(+m[1], +m[2] - 1, +m[3], +m[4], +m[5], +m[6]) / 1000 - (when.offset !== undefined ? when.offset : zone) * 60;
}

(async () => {
  const wi = process.argv.indexOf('--wasm');
  const main = load('photosort.html');
  const art = load('photosort.artifact.html');
  const label = wi > 0 ? 'fresh wasm build' : 'committed page';
  const { call, scan } = await engine(wi > 0 ? fs.readFileSync(process.argv[wi + 1]) : main.wasm, main.glue);
  const golden = JSON.parse(fs.readFileSync(path.join(__dirname, 'golden.json'), 'utf8'));
  const files = album();
  const mtime = (p) => (golden.mtime_ms[p] !== undefined ? golden.mtime_ms[p] : golden.default_mtime_ms);

  await test('both pages embed the same engine and glue', () => {
    assert.ok(main.wasm.equals(art.wasm));
    assert.equal(main.glue, art.glue);
    assert.ok(main.html.includes('http-equiv="Content-Security-Policy"'));
    assert.ok(!art.html.includes('http-equiv="Content-Security-Policy"'));
    assert.ok(art.html.includes("window.claude.use('downloads')"));
    assert.equal(fs.readFileSync(path.join(APP, 'src', 'glue.js'), 'utf8'), main.glue);
  });

  await test('the standalone page names no external address', () => {
    const urls = main.html.match(/\b(?:https?|wss?|ftp):\/\/[^\s"'<>)]+/g) || [];
    assert.deepEqual(urls, []);
    assert.ok(!/\bfetch\(|XMLHttpRequest|navigator\.sendBeacon|new WebSocket|EventSource/.test(main.html));
  });

  const scanned = [];
  await test('every fixture: capture time, its source and SHA-256, whole and by ranges', async () => {
    assert.deepEqual(files.map((f) => f.path), Object.keys(golden.times).sort());
    for (const f of files) {
      const file = new File([f.bytes], path.basename(f.path), { lastModified: mtime(f.path) });
      const opts = { name: f.path, mtime: mtime(f.path), zone: golden.zone };
      const whole = await scan(call, file, opts);
      const ranged = await scan(call, file, { ...opts, whole: 0 });
      assert.deepEqual(ranged, { ...whole, hash: { ...whole.hash, id: ranged.hash.id } }, f.path + ': ranges differ');
      const w = whole.info.when;
      assert.equal(w ? `${w.at} ${w.source}` : null, golden.times[f.path], f.path);
      assert.equal(whole.hash.sha256, golden.sha256[f.path], f.path);
      assert.equal(whole.hash.sha256, crypto.createHash('sha256').update(f.bytes).digest('hex'), f.path);
      assert.equal(whole.hash.crc32, crc32(f.bytes), f.path);
      assert.equal(whole.hash.size, f.bytes.length);
      scanned.push({ path: f.path, bytes: f.bytes, ...whole });
    }
    const v = scanned.find((s) => s.path === 'album/phone/IMG_0004.MOV').info;
    assert.equal(v.camera, 'Apple iPhone 15');
    assert.equal(v.when.offset, 540);
  });

  const dhash = {};
  await test('dHash of every thumbnail: four turns, 32 hex digits each', () => {
    for (const s of scanned) {
      const t = path.join(THUMBS, s.path.slice('album/'.length).replaceAll('/', '__') + '.gray');
      if (!fs.existsSync(t)) continue;
      const r = call('dhash', new Uint8Array(fs.readFileSync(t)), {});
      assert.ok(!r.meta.error, s.path);
      assert.equal(r.meta.dhash.length, 4);
      for (const h of r.meta.dhash) assert.match(h, /^[0-9a-f]{32}$/);
      dhash[s.path] = r.meta.dhash;
    }
    assert.equal(Object.keys(dhash).length, 14);
  });

  let defaultPlan = null;
  await test('every plan case: names, folders, identical and similar sets', () => {
    const items = planItems(scanned, dhash);
    for (const c of golden.cases) {
      const r = call('plan', new Uint8Array(0), { items, ...c.opts });
      assert.ok(!r.meta.error, c.name + ': ' + JSON.stringify(r.meta));
      const names = {};
      r.meta.items.forEach((p, i) => { names[items[i].path] = p.path || null; });
      assert.deepEqual(names, c.names, c.name + ': names');
      const sets = (v) => v.map((s) => s.map((i) => items[i].path));
      assert.deepEqual(sets(r.meta.identical), c.identical, c.name + ': identical');
      assert.deepEqual(sets(r.meta.near), c.near, c.name + ': similar');
      const csv = Buffer.from(r.data).toString('utf8');
      assert.ok(csv.startsWith('﻿원본,'), c.name + ': list header');
      assert.equal(csv.trimEnd().split('\r\n').length, items.length + 1, c.name + ': list rows');
      if (c.name === 'default') defaultPlan = r;
    }
  });

  await test('the default ZIP is the native engine\'s archive byte for byte, and reads back', () => {
    const P = defaultPlan.meta;
    const idx = [];
    P.items.forEach((p, i) => { if (p.path) idx.push(i); });
    idx.sort((a, b) => (P.items[a].path < P.items[b].path ? -1 : 1));
    const members = idx.map((i) => {
      const s = scanned[i];
      const m = { name: P.items[i].path, size: s.hash.size, crc32: s.hash.crc32 };
      if (s.info.when) Object.assign(m, { at: s.info.when.at, unix: unixOf(s.info.when, golden.zone) });
      return m;
    });
    const r = call('zip', defaultPlan.data, { members });
    assert.ok(!r.meta.error, JSON.stringify(r.meta));
    const parts = [];
    let at = 0;
    idx.forEach((i, k) => {
      parts.push(r.data.subarray(at, at + r.meta.headers[k]));
      at += r.meta.headers[k];
      parts.push(scanned[i].bytes);
    });
    parts.push(r.data.subarray(at));
    const zip = Buffer.concat(parts);
    assert.equal(zip.length, r.meta.total);
    assert.equal(crypto.createHash('sha256').update(zip).digest('hex'), golden.default_zip_sha256);
    const entries = readZip(zip);
    assert.equal(entries.length, idx.length + 1);
    idx.forEach((i, k) => {
      const e = entries[k];
      assert.equal(e.name, P.items[i].path);
      assert.equal(e.method, 0);
      assert.ok(e.flags & 0x800, e.name + ': UTF-8 flag');
      assert.ok(Buffer.from(e.data).equals(scanned[i].bytes), e.name + ': bytes');
      assert.equal(e.crc, crc32(e.data));
      // DOS times count seconds in twos
      const at = scanned[i].info.when.at;
      const even = at.slice(0, 17) + String(Number(at.slice(17)) & ~1).padStart(2, '0');
      assert.equal(e.dos, even, e.name + ': DOS time is the local capture time');
    });
    const list = entries[entries.length - 1];
    assert.equal(list.name, '정리 목록.csv');
    assert.ok(Buffer.from(list.data).equals(Buffer.from(defaultPlan.data)));
    assert.equal(list.crc, crc32(list.data));
  });

  await test('similar photos are all copied until one is left out; the suggestion keeps the best', () => {
    const items = planItems(scanned, dhash);
    const opts = golden.cases[0].opts;
    const base = call('plan', new Uint8Array(0), { items, ...opts }).meta;
    assert.ok(base.near.length >= 2);
    for (const g of base.near) for (const i of g) assert.ok(base.items[i].path, items[i].path + ': copied until the user decides');
    // "추천만 넣기": keep the best of each set, leave the rest out
    let dropped = 0;
    for (const g of base.near) {
      assert.equal(g.filter((i) => base.items[i].best).length, 1);
      for (const i of g) items[i].keep = !!base.items[i].best;
      dropped += g.length - 1;
    }
    const picked = call('plan', new Uint8Array(0), { items, ...opts }).meta;
    assert.equal(picked.counts.copied, base.counts.copied - dropped);
    assert.equal(picked.counts.left_out, dropped);
    for (const g of base.near) {
      for (const i of g) {
        assert.equal(picked.items[i].why, base.items[i].best ? 'kept_by_user' : 'left_out', items[i].path);
        assert.equal(!!picked.items[i].path, !!base.items[i].best);
      }
    }
    // the best of the turned set is the camera's original (as many pixels as the upright re-save, larger file)
    const turned = base.near.find((g) => g.some((i) => items[i].path.includes('sideways')));
    assert.equal(items[turned.find((i) => base.items[i].best)].path, 'album/phone/IMG_0006.JPG');
  });

  await test('errors stay metadata', () => {
    const bad = [
      ['probe', new Uint8Array(3), {}],
      ['probe', new Uint8Array(3), { size: 3, name: 'a.jpg', pieces: [[0, 9]] }],
      ['dhash', new Uint8Array(10), {}],
      ['plan', new Uint8Array(0), { items: [{ path: 'a' }] }],
      ['plan', new Uint8Array(0), { items: [], near: 65 }],
      ['zip', new Uint8Array(0), { members: [{ name: '', size: 1, crc32: 0 }] }],
    ];
    for (const [op, d, o] of bad) {
      const r = call(op, d, o);
      assert.ok(r.meta.error && r.data.length === 0, op + ' ' + JSON.stringify(o) + ' -> ' + JSON.stringify(r.meta));
    }
  });

  await test(`hashing keeps ${HASH_FLOOR_MBPS} MB/s`, async () => {
    const big = new Uint8Array(96 << 20);
    for (let i = 0; i < big.length; i += 4096) big[i] = i >> 12;
    const file = new File([big], 'big.mov');
    const t0 = performance.now();
    const r = await scan(call, file, { name: 'big.mov', mtime: 0, zone: 540 });
    const s = (performance.now() - t0) / 1000;
    assert.equal(r.hash.sha256, crypto.createHash('sha256').update(big).digest('hex'));
    const mbps = big.length / 1e6 / s;
    console.log(`  ${label}: scan of a 96 MB file at ${mbps.toFixed(0)} MB/s`);
    assert.ok(mbps >= HASH_FLOOR_MBPS, `${mbps.toFixed(1)} MB/s`);
  });

  await test(`a plan of 20,000 files in under ${PLAN_CEILING_MS} ms`, () => {
    const items = [];
    for (let i = 0; i < 20000; i++) {
      const s = i % 50;
      const h = (i * 2654435761 >>> 0).toString(16).padStart(8, '0');
      items.push({
        path: `album/${Math.floor(i / 1000)}/IMG_${i}.JPG`, size: 1000 + (i % 7), sha256: (h.repeat(8)).slice(0, 64),
        kind: 'photo', ext: 'jpg', pixels: 12e6,
        when: { at: `2026-0${1 + (i % 9)}-1${i % 10} 1${i % 10}:${String(s).padStart(2, '0')}:0${i % 10}`, source: 'exif' },
        dhash: [0, 1, 2, 3].map((k) => (h + h + h + h).slice(0, 16).replace(/./, String(k)) + 'ffffffffffffffff'),
      });
    }
    const t0 = performance.now();
    const r = call('plan', new Uint8Array(0), { items, folders: 'month', identical: 'one', near: 7 });
    const ms = performance.now() - t0;
    assert.ok(!r.meta.error, JSON.stringify(r.meta).slice(0, 200));
    console.log(`  ${label}: plan of 20,000 files in ${ms.toFixed(0)} ms`);
    assert.ok(ms < PLAN_CEILING_MS, `${ms.toFixed(0)} ms`);
  });

  console.log(`photosort dist (${label}): ${passed} passed, ${failures} failed`);
  process.exit(failures ? 1 : 0);
})();
