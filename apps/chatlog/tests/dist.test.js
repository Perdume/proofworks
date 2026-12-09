// Runs the WebAssembly engine and JS glue embedded in the committed pages
// (apps/chatlog/dist/chatlog.html and chatlog.artifact.html) against the
// fixtures recorded in golden.json by the native engine
// (crates/chatlog/tests/golden.rs): the load and query JSON, and the evidence
// documents byte for byte (by SHA-256). The original file's hash is checked
// against node:crypto, independently of the engine's own SHA-256. Then
// damaged inputs and a time ceiling on a big chat.
//
//   node apps/chatlog/tests/dist.test.js [--wasm FILE]
//
// No dependencies: Node 18+ built-ins only.
'use strict';
const assert = require('node:assert/strict');
const crypto = require('node:crypto');
const fs = require('node:fs');
const path = require('node:path');

const APP = path.join(__dirname, '..');
// 300,000 messages (about 13 MB, PC format), on one core
const CEILING_MS = { load: 3000, query: 1500, html: 4000, xlsx: 8000 };
const enc = new TextEncoder();
const NONE = new Uint8Array(0);
const sha = (b) => crypto.createHash('sha256').update(b).digest('hex');

function load(file) {
  const html = fs.readFileSync(path.join(APP, 'dist', file), 'utf8');
  const b64 = /const CHATLOG_WASM_B64 = "([A-Za-z0-9+/=]*)";/.exec(html);
  const glue = /<script id="glue">([\s\S]*?)<\/script>/.exec(html);
  assert.ok(b64 && glue, file + ': engine or glue not found');
  return { html, wasm: Buffer.from(b64[1], 'base64'), glue: glue[1] };
}

async function engine(page, wasm) {
  const chatlogGlue = new Function(page.glue + '\nreturn chatlogGlue;')();
  const { instance } = await WebAssembly.instantiate(wasm || page.wasm, {});
  return { call: chatlogGlue(instance), memory: instance.exports.memory };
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

// A synthetic PC export of n messages over many days.
function bigChat(n) {
  const names = ['김민수', '박[총무]', '이: 서연', '정하늘', 'Jay', '최 :D'];
  const out = ['큰 방 님과 카카오톡 대화', '저장한 날짜 : 2025-01-01 00:00:00', ''];
  let day = 0;
  let minute = 0;
  const start = Date.UTC(2023, 0, 1);
  for (let i = 0; i < n; i++) {
    if (i % 300 === 0) {
      const d = new Date(start + day * 86400000);
      out.push('--------------- ' + d.getUTCFullYear() + '년 ' + (d.getUTCMonth() + 1) + '월 ' + d.getUTCDate() + '일 ' +
        '일월화수목금토'[d.getUTCDay()] + '요일 ---------------');
      day++;
      minute = 0;
    }
    minute = Math.min(minute + (i % 7 === 0 ? 1 : 0), 1439);
    const h = Math.floor(minute / 60);
    const ampm = h < 12 ? '오전' : '오후';
    const h12 = h % 12 === 0 ? 12 : h % 12;
    out.push('[' + names[i % names.length] + '] [' + ampm + ' ' + h12 + ':' + String(minute % 60).padStart(2, '0') + '] 메시지 ' + i +
      (i % 11 === 0 ? ' 회비 입금했어요' : '') + (i % 13 === 0 ? '\n둘째 줄 ' + i : ''));
  }
  return enc.encode(out.join('\n') + '\n');
}

(async () => {
  const main = load('chatlog.html');
  const art = load('chatlog.artifact.html');
  const golden = JSON.parse(fs.readFileSync(path.join(__dirname, 'golden.json'), 'utf8'));
  const fixture = (n) => new Uint8Array(fs.readFileSync(path.join(__dirname, 'fixtures', n)));
  const wi = process.argv.indexOf('--wasm');
  const fresh = wi > 0 ? fs.readFileSync(process.argv[wi + 1]) : null;
  const label = fresh ? 'fresh wasm build' : 'committed pages';

  await test('both pages embed the same engine and glue', () => {
    assert.ok(main.wasm.length > 10000);
    assert.deepEqual(main.wasm, art.wasm);
    assert.equal(main.glue, art.glue);
    assert.ok(main.html.includes("default-src 'none'"), 'standalone page has the CSP');
    assert.ok(!art.html.includes('Content-Security-Policy'), 'artifact page has no CSP meta');
    for (const page of [main.html, art.html]) {
      assert.ok(!/(src|href)=["']https?:/i.test(page), 'no outside resource');
      assert.ok(!/\bfetch\(|XMLHttpRequest|WebSocket|sendBeacon|EventSource/.test(page.replace(/const CHATLOG_WASM_B64 = "[^"]*";/, '')), 'no network code');
    }
  });

  const e = await engine(main, fresh);

  for (const c of golden.cases) {
    await test(label + ': ' + c.name, () => {
      const bytes = fixture(c.file);
      assert.equal(sha(bytes), c.sha256, 'recorded hash is the file hash (node:crypto)');
      const l = e.call('load', bytes, c.opts);
      assert.deepEqual(l.meta, c.load);
      const q = e.call('query', NONE, c.opts);
      assert.deepEqual(q.meta, c.query);
      if (c.load.error) return;
      assert.equal(c.load.file.sha256, sha(bytes), 'engine SHA-256 matches node:crypto');
      const h = e.call('html', NONE, c.opts);
      assert.equal(h.data.length, c.html.bytes);
      assert.equal(sha(h.data), c.html.sha256);
      const text = new TextDecoder().decode(h.data);
      assert.ok(text.includes(sha(bytes)), 'evidence html carries the original hash');
      assert.ok(text.includes(golden.now), 'evidence html carries the time it was made');
      const x = e.call('xlsx', NONE, c.opts);
      assert.equal(x.data.length, c.xlsx.bytes);
      assert.equal(sha(x.data), c.xlsx.sha256);
      assert.equal(h.meta.sha256, sha(bytes));
      if (c.opts.mask) {
        // a name in Latin letters is hidden as a whole word (`Jun`, not `June`)
        const esc = (w) => w.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
        const has = (doc, who) => /^[A-Za-z0-9 ]+$/.test(who)
          ? new RegExp('(?<![A-Za-z0-9])' + esc(who) + '(?![A-Za-z0-9])').test(doc)
          : doc.includes(who);
        for (const who of c.opts.mask.people) {
          assert.ok(!has(text, who), who + ' is hidden in the html');
          assert.ok(!has(JSON.stringify(q.meta.shown), who), who + ' is hidden in the rows shown');
        }
      }
    });
  }

  await test(label + ': the kept chat is replaced by the next load', () => {
    e.call('load', fixture('ios-ko.txt'), {});
    e.call('load', fixture('pc-ko-cp949.txt'), {});
    const q = e.call('query', NONE, {});
    assert.equal(q.meta.rows, 3);
    const bad = e.call('load', fixture('not-chat.txt'), {});
    assert.equal(bad.meta.error, 'not_chat');
    // a failed load keeps the earlier chat
    assert.equal(e.call('query', NONE, {}).meta.rows, 3);
  });

  await test(label + ': damaged and odd inputs stay errors, never traps', () => {
    let s = 12345;
    const rnd = () => (s = (s * 1103515245 + 12345) >>> 0);
    const base = fixture('pc-ko.txt');
    for (let k = 0; k < 200; k++) {
      const b = base.slice(0, rnd() % (base.length + 1));
      for (let j = 0; j < 4; j++) if (b.length) b[rnd() % b.length] = rnd() & 255;
      for (const op of ['load', 'query', 'html', 'xlsx']) {
        const r = e.call(op, b, { q: 'a', context: 3, mask: { people: ['김민수'], pii: true } });
        assert.equal(typeof r.meta, 'object');
      }
    }
    const r = e.call('query', fixture('pc-ko.txt'), { from: 'yesterday' });
    assert.equal(r.meta.error, 'input');
  });

  await test(label + ': time ceiling, 300,000 messages', () => {
    const big = bigChat(300000);
    const t = {};
    let t0 = performance.now();
    const l = e.call('load', big, { name: 'big.txt' });
    t.load = performance.now() - t0;
    assert.equal(l.meta.file.messages, 300000);
    t0 = performance.now();
    const q = e.call('query', NONE, { q: '회비', people: ['김민수'], limit: 300 });
    t.query = performance.now() - t0;
    assert.ok(q.meta.matched > 1000);
    t0 = performance.now();
    const h = e.call('html', NONE, { q: '회비', context: 1, now: 'x' });
    t.html = performance.now() - t0;
    assert.ok(h.data.length > 100000);
    t0 = performance.now();
    const x = e.call('xlsx', NONE, { q: '회비', now: 'x' });
    t.xlsx = performance.now() - t0;
    assert.ok(x.data.length > 10000);
    for (const k of Object.keys(CEILING_MS)) assert.ok(t[k] < CEILING_MS[k], k + ' took ' + t[k].toFixed(0) + ' ms');
    console.log('  big chat (' + (big.length / 1048576).toFixed(1) + ' MB): ' + Object.entries(t).map(([k, v]) => k + ' ' + v.toFixed(0) + ' ms').join(', '));
  });

  console.log('chatlog dist test (' + label + '): ' + passed + ' passed, ' + failures + ' failed');
  process.exit(failures ? 1 : 0);
})();
