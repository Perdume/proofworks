// Runs the WebAssembly engine and JS glue embedded in the committed pages
// (apps/pwko/dist/pwko.html and pwko.artifact.html), or a fresh build with
// --wasm FILE, against golden.json, the file the native engine is held to by
// crates/pwko-demo/tests/ops.rs:
//   - every golden request (checks of the reviewed Korean passwords in both
//     profiles and at several bars, bad options, decode, encode, rules,
//     about) gives exactly the native metadata
//   - the two pages differ only by the CSP line, the page has no network or
//     storage code, and the CSP forbids every request
//   - the pages carry the copyright and MIT notices of the zxcvbn parts
//   - 3,000 random passwords (Hangul, jamo, emoji, controls, long) give a
//     report whose sequence covers the scored characters; memory stays flat
//   - a floor: the slowest crafted 100-character password under 100 ms, and
//     a 1 MB password as fast as its first 100 characters (plus copying)
//
//   node apps/pwko/tests/dist.test.js [--wasm target/wasm32-unknown-unknown/release/pwko_demo.wasm]
//
// Node 20+ built-ins only.
'use strict';
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');

const APP = path.join(__dirname, '..');
const SLOW_CEILING_MS = 100;

function load(file) {
  const html = fs.readFileSync(path.join(APP, 'dist', file), 'utf8');
  const b64 = /const PWKO_WASM_B64 = "([A-Za-z0-9+/=]*)";/.exec(html);
  const glue = /<script id="glue">([\s\S]*?)<\/script>/.exec(html);
  assert.ok(b64 && glue, file + ': engine or glue not found');
  return { html, wasm: Buffer.from(b64[1], 'base64'), glue: glue[1] };
}

async function engine(wasm, glue) {
  const g = new Function(glue + '\nreturn { pwkoGlue };')();
  const { instance } = await WebAssembly.instantiate(wasm, {});
  return { call: g.pwkoGlue(instance), memory: instance.exports.memory };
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

// SplitMix64 on BigInt, as the Rust tests seed theirs.
function rng(seed) {
  let s = BigInt.asUintN(64, BigInt(seed));
  const next = () => {
    s = BigInt.asUintN(64, s + 0x9e3779b97f4a7c15n);
    let z = s;
    z = BigInt.asUintN(64, (z ^ (z >> 30n)) * 0xbf58476d1ce4e5b9n);
    z = BigInt.asUintN(64, (z ^ (z >> 27n)) * 0x94d049bb133111ebn);
    return z ^ (z >> 31n);
  };
  return (n) => Number(next() % BigInt(n));
}

const PIECES = ['dkssud', 'tkfkdgo', 'rlaalstn', 'ㅂㅈㄷㄱ', '사랑해', '김민수', 'kim', 'minsu', '1q2w3e4r', 'qwer', '0315',
  '950315', '010-1234-5678', '9503151234567', '년', '월', '일', '가나다', 'ㅋㅋ', 'P@ss', '!@#', '😀', '\u0000', '\t', ' ',
  '"', '\\', 'é', '가', 'Ｑ'];

function randomPassword(r) {
  let s = '';
  const n = r(10);
  for (let i = 0; i < n; i++) {
    const k = r(8);
    if (k === 0) s += String.fromCharCode(32 + r(95));
    else if (k === 1) s += String.fromCharCode(0xac00 + r(11172));
    else if (k === 2) s += String.fromCharCode(0x3131 + r(51));
    else if (k === 3) s += String(r(100000000));
    else s += PIECES[r(PIECES.length)];
  }
  if (r(50) === 0) s = s.repeat(40);
  return s;
}

async function main() {
  const golden = JSON.parse(fs.readFileSync(path.join(__dirname, 'golden.json'), 'utf8'));
  const args = process.argv.slice(2);
  const pages = ['pwko.html', 'pwko.artifact.html'].map(load);
  const targets = [];
  if (args[0] === '--wasm') {
    targets.push({ name: 'fresh ' + path.basename(args[1]), wasm: fs.readFileSync(args[1]), glue: pages[0].glue });
  } else {
    targets.push({ name: 'pwko.html', ...pages[0] }, { name: 'pwko.artifact.html', ...pages[1] });
  }

  await test('pages: same page but for the CSP, no network or storage code', async () => {
    const [a, b] = pages;
    const csp = /<meta http-equiv="Content-Security-Policy" content="([^"]*)">/.exec(a.html);
    assert.ok(csp, 'pwko.html has no CSP');
    assert.match(csp[1], /^default-src 'none'; /);
    assert.equal(a.html.replace(csp[0], ''), b.html);
    assert.ok(!/Content-Security-Policy/.test(b.html));
    const app = /<script>([\s\S]*?)<\/script>/.exec(a.html.replace(/<script id="glue">[\s\S]*?<\/script>/, ''))[1];
    for (const bad of ['fetch(', 'XMLHttpRequest', 'localStorage', 'sessionStorage', 'indexedDB', 'sendBeacon', 'WebSocket', 'http://', 'https://']) {
      assert.ok(!app.includes(bad) && !a.glue.includes(bad), 'page code contains ' + bad);
    }
  });

  await test('pages: the notices of the zxcvbn parts, as crates/pwko ships them', async () => {
    const notices = fs.readFileSync(path.join(APP, '../../crates/pwko/LICENSE-zxcvbn'), 'utf8');
    for (const p of pages) {
      const shown = /<pre id="license">([^<]*)<\/pre>/.exec(p.html);
      assert.ok(shown, 'no notices in the page');
      assert.equal(shown[1].replace(/&lt;/g, '<').replace(/&gt;/g, '>').replace(/&quot;/g, '"').replace(/&amp;/g, '&'), notices);
    }
  });

  for (const t of targets) {
    const { call, memory } = await engine(t.wasm, t.glue);

    await test(t.name + ': golden requests give the native metadata', async () => {
      for (const g of golden) {
        if (/^unknown operation/.test(g.meta.error || '')) {
          // the module exports no such function: the glue refuses the call
          assert.throws(() => call(g.op, g.input, g.opts), TypeError);
          continue;
        }
        const r = call(g.op, g.input, g.opts);
        assert.deepEqual(r.meta, g.meta, `${g.op} ${JSON.stringify(g.input)} ${JSON.stringify(g.opts)}`);
        assert.equal(r.data.length, 0);
      }
    });

    await test(t.name + ': random passwords keep the invariants, memory stays flat', async () => {
      const r = rng(7);
      let first = 0;
      for (let i = 0; i < 3000; i++) {
        const pw = randomPassword(r);
        const m = call('check', pw, { min_score: r(5), profile: r(4) === 0 ? 'zxcvbn' : 'korean' }).meta;
        assert.ok(!m.error, m.error);
        const rep = m.report;
        const chars = Array.from(pw);
        assert.equal(rep.chars, chars.length);
        assert.equal(rep.analyzed, Math.min(chars.length, 100));
        let at = 0;
        for (const it of rep.sequence) {
          assert.equal(it.start, at, JSON.stringify(pw));
          assert.equal(it.token, chars.slice(it.start, it.end).join(''));
          at = it.end;
        }
        assert.equal(at, rep.analyzed);
        assert.ok(rep.score >= 0 && rep.score <= 4 && rep.guesses_log10 >= 0);
        assert.equal(m.ok, rep.score >= m.min_score);
        for (const f of m.findings) assert.ok(f.rule.startsWith('pwko/') && ['low', 'medium', 'high'].includes(f.severity));
        if (i === 500) first = memory.buffer.byteLength;
      }
      assert.ok(memory.buffer.byteLength <= first + (4 << 20), `memory grew from ${first} to ${memory.buffer.byteLength}`);
    });

    await test(t.name + ': cost bounded by the 100 characters scored', async () => {
      const slow = ['가'.repeat(100), '가나'.repeat(50), '4@8({[<3^6!|170$5+7%2'.repeat(5), 'rlaalstn'.repeat(13),
        '19881225'.repeat(13), 'qwerty'.repeat(17), 'ㅋ'.repeat(100), 'a'.repeat(100)];
      let worst = 0;
      for (const s of slow) {
        const t0 = performance.now();
        call('check', s, {});
        worst = Math.max(worst, performance.now() - t0);
      }
      assert.ok(worst < SLOW_CEILING_MS, `slowest crafted password took ${worst.toFixed(1)} ms`);
      const huge = 'dkssud950315가'.repeat(80000);
      const t1 = performance.now();
      const m = call('check', huge, {}).meta;
      const dt = performance.now() - t1;
      assert.equal(m.report.analyzed, 100);
      assert.ok(dt < SLOW_CEILING_MS, `1 MB password took ${dt.toFixed(1)} ms`);
      t.timing = `slowest crafted ${worst.toFixed(1)} ms, 1 MB password ${dt.toFixed(1)} ms`;
    });
  }

  const sizes = pages.map((p, i) => `${['pwko.html', 'pwko.artifact.html'][i]} ${p.html.length.toLocaleString('en')} chars`).join(', ');
  const timing = targets.map((t) => t.timing).filter(Boolean).join('; ');
  if (failures) {
    console.log(`pwko dist: ${failures} failed, ${passed} passed`);
    process.exit(1);
  }
  console.log(`pwko dist: ${passed} tests passed on ${targets.map((t) => t.name).join(' and ')} (${golden.length} golden requests; ${timing}; ${sizes})`);
}

main().catch((e) => {
  console.log(e);
  process.exit(1);
});
