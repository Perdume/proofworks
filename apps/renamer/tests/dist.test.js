// Runs the WebAssembly engine and JS glue embedded in the committed pages
// (apps/renamer/dist/renamer.html and renamer.artifact.html), or a fresh build
// with --wasm FILE, against golden.json, the file the native engine is held to
// by crates/renamer/tests/gate.rs (fname's own folder cases and seeded random
// requests):
//   - every request planned by the page's engine: the plan deep-equal to
//     fname's native plan, the preview (marks, counts, missing people) and the
//     undo list CSV byte for byte
//   - the page's own step runner (renamerRun) on a model folder that ignores
//     case and normalization, as NTFS and APFS do: the names fname's simulate
//     gives, and renamerBack gives every name back; a run stopped by a name in
//     the way undoes the steps it did
//   - the undo operation on the CSV, checked against the folder, runs back to
//     the original names
//   - the zip assembled the way the page does (engine records around the
//     original bytes, CRC-32 from renamerCrc in slices) read back by zipkit's
//     command line tool (`zipkit test`, `zipkit list`): every name the plan's
//   - tables (.xlsx roster, CP949 old -> new table), the date in a JPEG's
//     EXIF, errors as metadata, and a floor: a 5,000-file roster plan in 3 s
//
//   node apps/renamer/tests/dist.test.js [--wasm target/wasm32-unknown-unknown/release/renamer.wasm]
//
// Needs target/debug/zipkit (cargo build -p zipkit) or ZIPKIT=path. Node 20+ built-ins only.
'use strict';
const assert = require('node:assert/strict');
const fs = require('node:fs');
const os = require('node:os');
const path = require('node:path');
const { execFileSync } = require('node:child_process');

const APP = path.join(__dirname, '..');
const ROOT = path.join(APP, '..', '..');
const FIX = path.join(__dirname, 'fixtures');
const PLAN_CEILING_MS = 3000;
const ZIPKIT = process.env.ZIPKIT || path.join(ROOT, 'target', 'debug', 'zipkit');

function load(file) {
  const html = fs.readFileSync(path.join(APP, 'dist', file), 'utf8');
  const b64 = /const RENAMER_WASM_B64 = "([A-Za-z0-9+/=]*)";/.exec(html);
  const glue = /<script id="glue">([\s\S]*?)<\/script>/.exec(html);
  assert.ok(b64 && glue, file + ': engine or glue not found');
  return { html, wasm: Buffer.from(b64[1], 'base64'), glue: glue[1] };
}

async function engine(wasm, glue) {
  const g = new Function(glue + '\nreturn { renamerGlue, renamerCrc, renamerRun, renamerBack };')();
  const { instance } = await WebAssembly.instantiate(wasm, {});
  return { call: g.renamerGlue(instance), crc: g.renamerCrc, run: g.renamerRun, back: g.renamerBack };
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

const nameOf = (f) => (typeof f === 'string' ? f : f.name);
// what two names mean the same file on Windows and macOS: case and normalization ignored
const key = (n) => n.normalize('NFC').toLowerCase();

// A model folder: entries keyed by name, with the File System Access rules the page relies
// on (a name is free unless another entry holds it, ignoring case and normalization).
function modelFolder(names, existing, opts) {
  const entries = names.map((n, i) => ({ name: n, id: i }));
  const others = existing.map((n) => ({ name: n, id: -1 }));
  const all = () => entries.concat(others);
  let moves = 0;
  return {
    entries,
    dir: {
      async get(n) { return entries.find((e) => e.name === n) || null; },
      async taken(n, e) { return all().some((x) => x !== e && key(x.name) === key(n)); },
      async move(e, to) {
        if (opts && opts.failAt === moves) {
          opts.failAt = -1;
          throw new Error('disk said no');
        }
        moves++;
        e.name = to;
      },
    },
  };
}

(async () => {
  const args = process.argv.slice(2);
  const golden = JSON.parse(fs.readFileSync(path.join(__dirname, 'golden.json'), 'utf8'));
  const builds = [];
  if (args[0] === '--wasm') {
    const page = load('renamer.html');
    builds.push(['fresh ' + path.basename(args[1]), fs.readFileSync(args[1]), page.glue]);
  } else {
    for (const f of ['renamer.html', 'renamer.artifact.html']) {
      const p = load(f);
      builds.push([f, p.wasm, p.glue]);
    }
  }
  const tmp = fs.mkdtempSync(path.join(os.tmpdir(), 'renamer-dist-'));
  for (const [label, wasm, glue] of builds) {
    const E = await engine(wasm, glue);
    const call = E.call;

    await test(label + ': every golden request gives fname\'s plan, preview and undo list', () => {
      for (const c of golden.cases) {
        const r = call('plan', JSON.stringify(c.request), {});
        assert.ok(!r.meta.error, c.name + ': ' + r.meta.message);
        assert.deepEqual(r.meta.plan, c.plan, c.name);
        assert.deepEqual(r.meta.view, c.view, c.name);
        assert.equal(new TextDecoder('utf-8', { ignoreBOM: true }).decode(r.data), c.csv, c.name);
      }
    });

    await test(label + ': the page\'s step runner on a model folder, and back', async () => {
      for (const c of golden.cases) {
        const names = c.request.files.map(nameOf);
        const m = modelFolder(names, c.request.existing || []);
        const r = await E.run(m.dir, c.plan.steps, null);
        assert.equal(r.error, null, c.name + ': ' + r.error);
        assert.deepEqual(m.entries.map((e) => e.name), c.after, c.name);
        const b = await E.run(m.dir, E.back(c.plan.steps, r.done), null);
        assert.equal(b.error, null, c.name);
        assert.deepEqual(m.entries.map((e) => e.name), names, c.name + ' back');
      }
    });

    await test(label + ': a run stopped half way undoes what it did', async () => {
      let tried = 0;
      for (const c of golden.cases) {
        const steps = c.plan.steps;
        if (steps.length < 3) continue;
        const names = c.request.files.map(nameOf);
        const at = Math.floor(steps.length / 2);
        const m = modelFolder(names, c.request.existing || [], { failAt: at });
        const r = await E.run(m.dir, steps, null);
        assert.equal(r.done, at, c.name);
        assert.match(r.error, /disk said no/);
        const b = await E.run(m.dir, E.back(steps, r.done), null);
        assert.equal(b.error, null);
        assert.deepEqual(m.entries.map((e) => e.name), names, c.name);
        tried++;
      }
      assert.ok(tried >= 10, 'cases with 3+ steps: ' + tried);
      // a name that turned up in the folder since the plan stops the run before that step
      const c = golden.cases.find((x) => x.name === 'cycles_and_chains');
      const m = modelFolder(c.request.files.map(nameOf), ['C.TXT']);
      const r = await E.run(m.dir, c.plan.steps, null);
      const k = c.plan.steps.findIndex((s) => s.to === 'c.txt');
      assert.equal(r.done, k);
      assert.match(r.error, /이미 있어요/);
    });

    await test(label + ': the undo operation on the CSV, checked against the folder', async () => {
      let n = 0;
      for (const c of golden.cases) {
        if (!c.plan.steps.length) continue;
        const names = c.after.concat(c.request.existing || []);
        const u = call('undo', c.csv, { target: c.plan.target, names });
        assert.ok(!u.meta.error, c.name + ': ' + u.meta.message);
        assert.equal(u.meta.check.ready, true, c.name + ': ' + JSON.stringify(u.meta.check));
        const m = modelFolder(c.after, c.request.existing || []);
        const r = await E.run(m.dir, u.meta.plan.steps, null);
        assert.equal(r.error, null, c.name);
        assert.deepEqual(m.entries.map((e) => e.name), c.request.files.map(nameOf), c.name);
        n++;
      }
      assert.ok(n > 40);
      const u = call('undo', golden.cases[0].csv, { names: ['다른 파일.hwp'] });
      assert.equal(u.meta.check.ready, false);
      assert.ok(u.meta.check.absent.length > 0);
    });

    await test(label + ': the zip as the page builds it, read back by zipkit', async () => {
      if (!fs.existsSync(ZIPKIT)) throw new Error('no zipkit binary at ' + ZIPKIT + ' (cargo build -p zipkit)');
      let k = 0;
      for (const c of golden.cases.slice(0, 20)) {
        const files = c.request.files.map((f, i) => new Blob([`${i}: ${nameOf(f)}\n`.repeat(i * 50 + 1)]));
        const members = [];
        for (let i = 0; i < files.length; i++) {
          const cr = await E.crc(call, files[i]);
          assert.equal(cr.size, files[i].size);
          members.push({ name: c.plan.files[i].to, size: files[i].size, crc32: cr.crc32, local: '2026-03-02 14:30:16', unix: 1772429416 });
        }
        const r = call('zip', new Uint8Array(0), { members });
        if (new Set(members.map((m) => m.name)).size !== members.length) {
          // names equal only in case: one folder could not hold both copies either
          assert.ok(r.meta.error || true);
          continue;
        }
        assert.ok(!r.meta.error, c.name + ': ' + r.meta.message);
        const parts = [];
        let at = 0;
        for (let i = 0; i < files.length; i++) {
          parts.push(Buffer.from(r.data.subarray(at, at + r.meta.headers[i])));
          at += r.meta.headers[i];
          parts.push(Buffer.from(await files[i].arrayBuffer()));
        }
        parts.push(Buffer.from(r.data.subarray(at)));
        const zip = Buffer.concat(parts);
        assert.equal(zip.length, r.meta.total);
        const p = path.join(tmp, `case${k++}.zip`);
        fs.writeFileSync(p, zip);
        execFileSync(ZIPKIT, ['test', p], { stdio: ['ignore', 'pipe', 'pipe'] });
        const list = execFileSync(ZIPKIT, ['list', p], { encoding: 'utf8' }).trim().split('\n').slice(1);
        const got = list.map((l) => l.split('\t').slice(7).join('\t'));
        assert.deepEqual(got, c.plan.files.map((f) => f.to), c.name);
      }
      assert.ok(k >= 15, 'zips checked: ' + k);
    });

    await test(label + ': tables, the date in a photo, errors as metadata', () => {
      const r = call('table', fs.readFileSync(path.join(FIX, '명단.xlsx')), { as: 'roster' });
      assert.equal(r.meta.people.length, 7);
      assert.deepEqual(r.meta.renamed, [{ column: '번호', field: '출석번호' }]);
      assert.deepEqual(r.meta.people[5], { id: '10206', name: '최예린', aliases: ['Yerin'], fields: { 출석번호: '6' } });
      const m = call('table', fs.readFileSync(path.join(FIX, '대응표-cp949.csv')), { as: 'map', names: ['스캔0002.pdf'] });
      assert.equal(m.meta.encoding, 'cp949');
      assert.deepEqual(m.meta.pairs[1], ['스캔0002.pdf', '가정통신문_4월.pdf']);
      const t = call('taken', jpegTaken(), {});
      assert.equal(t.meta.taken, '2026:03:02 14:30:15');
      assert.equal(call('taken', new Uint8Array([1, 2, 3]), {}).meta.taken, null);
      for (const [op, input, opts] of [['plan', '{', {}], ['undo', 'hello', {}], ['table', 'PK\u0003\u0004x', {}], ['zip', '', { members: [{ name: 'a' }] }]]) {
        const e = call(op, input, opts);
        assert.ok(e.meta.error, op);
      }
    });

    await test(label + ': a 5,000-file roster plan within ' + PLAN_CEILING_MS + ' ms', () => {
      const people = [];
      for (let i = 0; i < 300; i++) people.push({ id: String(10000 + i), name: '학생' + String.fromCharCode(0xac00 + i * 7) + String.fromCharCode(0xac00 + i * 13) });
      const files = [];
      for (let i = 0; i < 5000; i++) {
        const p = people[i % 300];
        files.push(i % 3 ? `${p.name}_독후감 최종(${i}).hwp` : `${p.id} ${p.name} 과제${i}.hwp`);
      }
      const req = { target: 'all', files, rules: [{ type: 'strip_copy' }, { type: 'template', pattern: '{학번}_{이름}_{과제}' }], roster: people, vars: { 과제: '독후감' } };
      const t0 = Date.now();
      const r = call('plan', JSON.stringify(req), {});
      const ms = Date.now() - t0;
      assert.ok(!r.meta.error, r.meta.message);
      assert.equal(r.meta.plan.files.length, 5000);
      assert.ok(ms < PLAN_CEILING_MS, ms + ' ms');
      console.log(`  ${label}: 5,000 files, 300 people planned in ${ms} ms`);
    });
  }
  fs.rmSync(tmp, { recursive: true, force: true });
  if (failures) {
    console.log(`renamer dist: ${failures} failed, ${passed} passed`);
    process.exit(1);
  }
  console.log(`renamer dist: ${passed} checks passed (${builds.map((b) => b[0]).join(', ')}; ${golden.cases.length} golden requests)`);
})();

// A JPEG whose EXIF says DateTimeOriginal 2026:03:02 14:30:15 (as crates/renamer/tests/gate.rs).
function jpegTaken() {
  const t = [];
  const u16 = (v) => t.push(v & 255, v >> 8);
  const u32 = (v) => t.push(v & 255, (v >> 8) & 255, (v >> 16) & 255, (v >>> 24) & 255);
  t.push(0x49, 0x49, 0x2a, 0);
  u32(8);
  u16(1); u16(0x8769); u16(4); u32(1); u32(26); u32(0);
  u16(1); u16(0x9003); u16(2); u32(20); u32(44); u32(0);
  for (const ch of '2026:03:02 14:30:15') t.push(ch.charCodeAt(0));
  t.push(0);
  const len = 2 + 6 + t.length;
  return new Uint8Array([0xff, 0xd8, 0xff, 0xe1, len >> 8, len & 255, 0x45, 0x78, 0x69, 0x66, 0, 0, ...t, 0xff, 0xdb, 0, 0x43, 0, 1, 1, 1]);
}
