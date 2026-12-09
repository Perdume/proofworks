// Runs the WebAssembly engine and JS glue embedded in the committed pages
// (apps/saenggibu/dist/saenggibu.html and saenggibu.artifact.html) against the
// results the native engine recorded in golden.json
// (crates/saenggibu/tests/golden.rs): every single-text check gives the same
// JSON, every class file the same JSON and the same report bytes. Then random
// texts against an independent byte count, error handling, and speed floors.
//
//   node apps/saenggibu/tests/dist.test.js [--wasm FILE]
//
// --wasm runs the same tests on a fresh wasm32 build instead of the embedded
// engine (native == WASM for this checkout). No dependencies: Node 18+.
'use strict';
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');

const APP = path.join(__dirname, '..');
const FIX = path.join(__dirname, 'fixtures');
const enc = new TextEncoder();
// floors on one core: 1,500-byte 세특 checks per second, students per second in a class file
const FLOOR_CHECKS = 500;
const FLOOR_STUDENTS = 1000;

function load(file) {
  const html = fs.readFileSync(path.join(APP, 'dist', file), 'utf8');
  const b64 = /const SAENGGIBU_WASM_B64 = "([A-Za-z0-9+/=]*)";/.exec(html);
  const glue = /<script id="glue">([\s\S]*?)<\/script>/.exec(html);
  assert.ok(b64 && glue, file + ': engine or glue not found');
  return { html, wasm: Buffer.from(b64[1], 'base64'), glue: glue[1] };
}

async function engine(wasm, glue) {
  const saenggibuGlue = new Function(glue + '\nreturn saenggibuGlue;')();
  const { instance } = await WebAssembly.instantiate(wasm, {});
  return { call: saenggibuGlue(instance), memory: instance.exports.memory };
}

function fnv(bytes) {
  let h = 0xcbf29ce484222325n;
  for (const b of bytes) {
    h ^= BigInt(b);
    h = (h * 0x100000001b3n) & 0xffffffffffffffffn;
  }
  return h.toString(16).padStart(16, '0');
}

// The byte rule written independently: Hangul and other BMP 3 (UTF-8 length),
// ASCII 1, U+0080..U+07FF 2, astral 4, a line break (CRLF, LF or CR) `newline`.
function neisBytes(text, newline) {
  let n = 0;
  for (let i = 0; i < text.length; i++) {
    const c = text.codePointAt(i);
    if (c > 0xffff) i++;
    if (c === 13) { if (text.charCodeAt(i + 1) === 10) i++; n += newline; continue; }
    if (c === 10) { n += newline; continue; }
    n += c < 0x80 ? 1 : c < 0x800 ? 2 : c < 0x10000 ? 3 : 4;
  }
  return n;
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

(async () => {
  const main = load('saenggibu.html');
  const art = load('saenggibu.artifact.html');
  const golden = JSON.parse(fs.readFileSync(path.join(__dirname, 'golden.json'), 'utf8'));
  const wasmArg = process.argv.indexOf('--wasm');
  const wasm = wasmArg > 0 ? fs.readFileSync(process.argv[wasmArg + 1]) : main.wasm;
  const label = wasmArg > 0 ? 'fresh wasm build' : 'embedded engine';
  const { call, memory } = await engine(wasm, main.glue);

  await test('both pages embed the same engine and glue', () => {
    assert.ok(main.wasm.equals(art.wasm));
    assert.equal(main.glue, art.glue);
    assert.ok(main.html.includes('http-equiv="Content-Security-Policy"'));
    assert.ok(!art.html.includes('http-equiv="Content-Security-Policy"'));
    assert.equal(fs.readFileSync(path.join(APP, 'src', 'glue.js'), 'utf8'), main.glue);
    assert.ok(!/https?:\/\//.test(main.html.replace(/xmlns(:\w+)?="[^"]*"/g, '')), 'no external address in the standalone page');
  });

  await test('info lists the rule sets, newest first', () => {
    const m = call('info', new Uint8Array(0), {}).meta;
    assert.equal(m.ok, true);
    assert.ok(m.rulesets.length >= 7);
    assert.equal(m.rulesets[0].level, 'high');
    assert.ok(m.rulesets.every((r, i) => i === 0 || r.year <= m.rulesets[i - 1].year));
    assert.equal(m.newline_default, 1);
  });

  for (const t of golden.texts) {
    await test('check ' + t.name, () => {
      const cases = JSON.parse(fs.readFileSync(path.join(FIX, 'texts.json'), 'utf8'));
      const c = cases.find((x) => x.name === t.name);
      const r = call('check', enc.encode(c.text), JSON.parse(t.opts));
      assert.deepEqual(r.meta, t.meta);
      // the UTF-16 offsets slice the JavaScript string at the finding
      for (const f of r.meta.findings) assert.equal(c.text.slice(f.start, f.end), f.text);
      if (r.meta.trim) assert.ok(neisBytes(c.text.slice(0, r.meta.trim.cut), r.meta.newline) <= r.meta.limit);
    });
  }

  for (const b of golden.batches) {
    await test(`batch ${b.file} ${b.opts}`, () => {
      const r = call('batch', fs.readFileSync(path.join(FIX, b.file)), JSON.parse(b.opts));
      assert.deepEqual(r.meta, b.meta);
      assert.equal(r.data.length, b.meta.report_bytes);
      assert.equal(fnv(r.data), b.report_fnv);
      assert.equal(Buffer.from(r.data.subarray(0, 4)).toString('latin1'), 'PK\x03\x04');
    });
  }

  await test('errors stay metadata', () => {
    for (const [input, opts, code] of [
      [new Uint8Array(0), {}, 'empty'],
      [enc.encode('PK\x03\x04broken'), {}, 'zip'],
      [new Uint8Array([0xd0, 0xcf, 0x11, 0xe0, 0xa1, 0xb1, 0x1a, 0xe1, 0, 0]), {}, 'xls'],
    ]) {
      const m = call('batch', input, opts).meta;
      assert.equal(m.ok, false);
      assert.equal(m.error, code);
      assert.ok(m.message.length > 0);
    }
    assert.equal(call('check', enc.encode('x'), { area: 'nope' }).meta.error, 'area');
    assert.equal(call('check', enc.encode('x'), { year: 1999 }).meta.error, 'ruleset');
    assert.equal(call('check', new Uint8Array([0xff, 0xfe]), {}).meta.error, 'input');
    assert.throws(() => call('nope', new Uint8Array(0), {}), /not a function/);
  });

  await test('400 random texts: bytes match an independent count, offsets slice', () => {
    let seed = 7;
    const rnd = (n) => { seed = (seed * 1103515245 + 12345) & 0x7fffffff; return seed % n; };
    const pool = ['가', '힣', '한', 'a', 'Z', '7', ' ', '.', '\n', '\r\n', '\r', '·', '※', 'é', '😀', 'TOEIC', '서울대', '교외 대회', '아버지가 의사', '\t', '"', '대회'];
    for (let i = 0; i < 400; i++) {
      let s = '';
      const len = rnd(120);
      for (let j = 0; j < len; j++) s += pool[rnd(pool.length)];
      const newline = 1 + rnd(2);
      const m = call('check', enc.encode(s), { area: 'behavior', newline }).meta;
      assert.equal(m.ok, true);
      assert.equal(m.bytes, neisBytes(s, newline), JSON.stringify(s));
      for (const f of m.findings) assert.equal(s.slice(f.start, f.end), f.text);
      if (m.trim) assert.ok(neisBytes(s.slice(0, m.trim.cut), newline) <= m.limit);
    }
  });

  await test(`speed floors (${label})`, () => {
    const text = ('문학 작품 속 인물의 심리 변화를 분석하고 TOEIC 점수를 언급함. 서울대학교 견학을 다녀옴. ').repeat(12);
    const bytes = enc.encode(text);
    let t0 = process.hrtime.bigint();
    const N = 300;
    for (let i = 0; i < N; i++) call('check', bytes, { area: 'subject_note' });
    const perSec = N / (Number(process.hrtime.bigint() - t0) / 1e9);
    const rows = ['번호,이름,국어 세특,행동특성 및 종합의견'];
    for (let i = 1; i <= 600; i++) rows.push(`${i},학생${i},"${text.slice(0, 400)}","성실함. 아버지가 의사임."`);
    const csv = enc.encode(rows.join('\r\n'));
    t0 = process.hrtime.bigint();
    const r = call('batch', csv, {});
    const secs = Number(process.hrtime.bigint() - t0) / 1e9;
    assert.equal(r.meta.summary.students, 600);
    const studentsPerSec = 600 / secs;
    console.log(`  ${Math.round(perSec)} checks/s of 1,500-byte texts, ${Math.round(studentsPerSec)} students/s with the report (${(memory.buffer.byteLength / 1048576).toFixed(0)} MB memory)`);
    assert.ok(perSec >= FLOOR_CHECKS, `${perSec} checks/s < ${FLOOR_CHECKS}`);
    assert.ok(studentsPerSec >= FLOOR_STUDENTS, `${studentsPerSec} students/s < ${FLOOR_STUDENTS}`);
  });

  console.log(`saenggibu dist (${label}): ${passed} passed, ${failures} failed`);
  process.exit(failures ? 1 : 0);
})();
