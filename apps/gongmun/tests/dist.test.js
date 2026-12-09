// Runs the WebAssembly engine and JS glue embedded in the committed pages
// (apps/gongmun/dist/gongmun.html and gongmun.artifact.html) against the ten
// fixture documents recorded in golden.json by the native engine
// (crates/gongmunapp/tests/golden.rs), so native, WASM and the shipped page
// agree; then the converters, the comparison, errors, and a throughput floor.
//
//   node apps/gongmun/tests/dist.test.js [--wasm FILE]
//
// No dependencies: Node 18+ built-ins only.
'use strict';
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');

const APP = path.join(__dirname, '..');
const ROOT = path.join(APP, '..', '..');
// check (including the JSON the page parses) and fix all, on one core, on a
// 1 MB document made of the fixtures
const FLOOR_MBPS = { check: 2, fix: 0.5 };
const enc = new TextEncoder();
const dec = new TextDecoder();

function load(file) {
  const html = fs.readFileSync(path.join(APP, 'dist', file), 'utf8');
  const b64 = /const GONGMUN_WASM_B64 = "([A-Za-z0-9+/=]*)";/.exec(html);
  const glue = /<script id="glue">([\s\S]*?)<\/script>/.exec(html);
  assert.ok(b64 && glue, file + ': engine or glue not found');
  return { html, wasm: Buffer.from(b64[1], 'base64'), glue: glue[1] };
}

async function engine(page) {
  const gongmunGlue = new Function(page.glue + '\nreturn gongmunGlue;')();
  const { instance } = await WebAssembly.instantiate(page.wasm, {});
  return { call: gongmunGlue(instance), memory: instance.exports.memory };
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

const row = (f) => [f.start, f.end, f.u16_start, f.u16_end, f.rule, f.fix];

(async () => {
  const main = load('gongmun.html');
  const art = load('gongmun.artifact.html');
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

  // --wasm FILE: run everything on a fresh build instead (same glue)
  const wi = process.argv.indexOf('--wasm');
  const fresh = wi > 0 ? { wasm: fs.readFileSync(process.argv[wi + 1]), glue: main.glue } : null;
  const label = fresh ? path.basename(process.argv[wi + 1]) + ' (fresh build)' : 'dist/gongmun.html';
  const { call, memory } = await engine(fresh || main);
  const check = (t, o) => call('check', enc.encode(t), o || {});
  const fix = (t, o) => dec.decode(call('fix', enc.encode(t), o || {}).data);

  assert.equal(golden.fixtures.length, 10);
  for (const g of golden.fixtures) {
    await test('fixture ' + g.file, () => {
      const text = fs.readFileSync(path.join(__dirname, 'fixtures', g.file), 'utf8');
      const c = check(text);
      assert.equal(c.meta.error, undefined, JSON.stringify(c.meta));
      assert.deepEqual(c.meta.findings.map(row), g.findings, 'findings');
      assert.equal(c.meta.count, g.findings.length);
      assert.equal(c.meta.fixable, g.findings.filter((f) => f[5] !== null).length);
      // UTF-16 ranges are what a JavaScript string slice needs
      for (const f of c.meta.findings) assert.equal(text.slice(f.u16_start, f.u16_end), f.text);
      // the groups add up
      assert.equal(c.meta.groups.reduce((a, x) => a + x.count, 0), c.meta.count);
      const fixed = fix(text);
      assert.equal(fixed, g.fixed, 'fix all');
      const left = check(fixed).meta.findings;
      assert.deepEqual(left.map((f) => [f.rule, f.text]), g.left, 'left after fixing');
      assert.ok(left.every((f) => f.fix === null), 'nothing fixable left');
      assert.equal(fix(fixed), fixed, 'idempotent');
      if (g.alt) {
        assert.deepEqual(check(text, g.alt.options).meta.findings.map(row), g.alt.findings, 'alt options');
      }
      // 하나씩 고치기 until nothing fixable: the fix-all text
      let cur = text;
      for (let step = 0; step < 200; step++) {
        const f = check(cur).meta.findings.find((x) => x.fix !== null);
        if (!f) break;
        const a = call('apply', enc.encode(cur), { pick: [[f.start, f.end, f.rule]] });
        assert.equal(a.meta.applied, 1);
        cur = dec.decode(a.data);
      }
      assert.equal(cur, g.fixed, 'one at a time');
      // 종류별 모두 고치기: that kind has nothing fixable left
      for (const grp of c.meta.groups) {
        if (!grp.fixable) continue;
        const once = fix(text, { rules: [grp.rule] });
        const still = check(once).meta.findings.filter((f) => f.rule === grp.rule && f.fix !== null);
        assert.deepEqual(still, [], grp.rule);
      }
    });
  }

  await test('a pasted document keeps its line breaks, tabs and full-width spaces', () => {
    // the browser gives LF; the fixed text equals the recorded one with LF
    const g = golden.fixtures.find((x) => x.file === '09-hwp-paste.txt');
    const text = fs.readFileSync(path.join(__dirname, 'fixtures', g.file), 'utf8').replace(/\r\n/g, '\n');
    assert.equal(fix(text), g.fixed.replace(/\r\n/g, '\n'));
    assert.ok(fix(text).startsWith('수신　　각 학교장\n'));
  });

  await test('amounts: the shared vectors both ways, and the forms people type', () => {
    const tsv = fs.readFileSync(path.join(ROOT, 'crates/gongmun/tests/data/amount_gongmun.tsv'), 'utf8');
    let n = 0;
    for (const line of tsv.split('\n')) {
      if (!line || line.startsWith('#')) continue;
      const [num, han] = line.split('\t');
      const m = call('amount', enc.encode(num), {}).meta;
      assert.equal(m.hangul, han, num);
      assert.equal(m.value, num);
      assert.equal(m.text, '금' + BigInt(num).toLocaleString('en-US') + '원(금' + han + '원)');
      assert.equal(call('amount', enc.encode(han), {}).meta.value, num, han);
      n++;
    }
    assert.ok(n >= 20, 'vectors read');
    for (const [s, v] of [['113,560원', '113560'], ['금일십일만삼천오백육십원정', '113560'], ['1억 2,500만', '125000000'], ['21,345천원', '21345000'], ['십만', '100000']]) {
      assert.equal(call('amount', enc.encode(s), {}).meta.value, v, s);
    }
    assert.equal(call('amount', enc.encode('열 냥'), {}).meta.error, 'amount');
    assert.equal(call('amount', enc.encode('  '), {}).meta.empty, true);
  });

  await test('dates and times', () => {
    const dt = (s, weekday) => {
      const r = call('datetime', enc.encode(s), { weekday });
      return { text: dec.decode(r.data), meta: r.meta };
    };
    assert.equal(dt('2026-12-09 오후 3시', true).text, '2026. 12. 9.(수) 15:00');
    assert.equal(dt('2026-12-09 오후 3시', false).text, '2026. 12. 9. 15:00');
    assert.equal(dt('2026. 12. 9.(목)', true).text, '2026. 12. 9.(수)');
    assert.equal(dt('9시 30분 ~ 6:00 PM', false).text, '09:30~18:00');
    const amb = dt('3시부터', true);
    assert.equal(amb.text, '3시부터');
    assert.equal(amb.meta.findings.length, 1);
    assert.equal(amb.meta.findings[0].fix, null);
  });

  await test('the comparison rebuilds both texts', () => {
    let s = 7;
    const rnd = (n) => { s = (s * 1103515245 + 12345) % 2147483648; return s % n; };
    const al = ['가', '나', ' ', '\n', '.', '1', '2', ':', '금', '\t', '　', '😀'];
    for (let k = 0; k < 400; k++) {
      let a = '';
      for (let i = rnd(50); i > 0; i--) a += al[rnd(al.length)];
      const b = [...a];
      for (let e = rnd(6); e > 0; e--) b.splice(rnd(b.length + 1), rnd(2), al[rnd(al.length)]);
      const after = b.join('');
      const segs = call('diff', enc.encode(a), { after }).meta.segments;
      assert.equal(segs.filter(([x]) => x !== '+').map(([, t]) => t).join(''), a);
      assert.equal(segs.filter(([x]) => x !== '-').map(([, t]) => t).join(''), after);
    }
  });

  await test('errors come back as metadata, not traps; random input never traps', () => {
    assert.throws(() => call('nope', new Uint8Array(0), {}));
    assert.equal(call('fix', enc.encode('x'), { rules: ['nope'] }).meta.error, 'rules');
    assert.equal(call('apply', enc.encode('x'), {}).meta.error, 'pick');
    assert.equal(call('diff', enc.encode('x'), {}).meta.error, 'after');
    assert.equal(call('rules', new Uint8Array(0), {}).meta.rules.length, 26);
    let s = 1;
    const before = memory.buffer.byteLength;
    for (let k = 0; k < 300; k++) {
      const b = new Uint8Array(1 + (k % 200));
      for (let i = 0; i < b.length; i++) { s = (s * 48271) % 2147483647; b[i] = s & 0xff; }
      for (const op of ['check', 'fix', 'amount', 'datetime']) {
        const r = call(op, b, {});
        assert.ok(r.meta && typeof r.meta === 'object');
      }
    }
    assert.ok(memory.buffer.byteLength <= before + 4 * 65536 * 16, 'memory stays bounded');
  });

  await test('throughput floor (one core)', () => {
    let doc = '';
    const texts = golden.fixtures.map((g) => fs.readFileSync(path.join(__dirname, 'fixtures', g.file), 'utf8'));
    while (doc.length < 400000) doc += texts.join('\n');
    const bytes = enc.encode(doc);
    const mb = bytes.length / 1e6;
    let t = process.hrtime.bigint();
    const c = call('check', bytes, {});
    const tc = Number(process.hrtime.bigint() - t) / 1e9;
    t = process.hrtime.bigint();
    call('fix', bytes, {});
    const tf = Number(process.hrtime.bigint() - t) / 1e9;
    console.log(`throughput (${label}): check ${(mb / tc).toFixed(1)} MB/s (${c.meta.count} findings), fix all ${(mb / tf).toFixed(1)} MB/s on ${mb.toFixed(2)} MB`);
    assert.ok(mb / tc >= FLOOR_MBPS.check, 'check below floor');
    assert.ok(mb / tf >= FLOOR_MBPS.fix, 'fix below floor');
  });

  console.log(`node (${label}): ${passed} passed, ${failures} failed: 10 fixtures native == WASM, one at a time == fix all, amounts, dates, comparison, errors`);
  process.exit(failures ? 1 : 0);
})();
