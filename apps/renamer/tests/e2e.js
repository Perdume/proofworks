// Browser test of the committed pages in Chromium.
//
// Standalone page on localhost (the origin private file system needs an origin;
// file:// is opaque), with the folder picker answering with a folder in that
// file system, so the page's own rename path (FileSystemFileHandle.move) runs:
//   - the teacher folder from fname's cases, planned through the page's controls
//     (a template rule, the target, the roster from 명단.xlsx, the task name),
//     equals golden.json; "이름 바꾸기" downloads the undo list first (byte for
//     byte the plan's CSV), then the folder holds the planned names with every
//     file's bytes under its new name; "방금 바꾼 것 되돌리기" gives every name
//     back; renamed again, the saved list puts the names back from a fresh page
//     ("예전에 바꾼 이름 되돌리기"), and a second time it refuses (files gone)
//   - a three-cycle and a chain from a pasted old -> new table: the right bytes
//     under every name, the subfolder untouched
// Standalone page from disk (file://), the copy path:
//   - copy marks through the file input: the plan equals golden.json, and the zip
//     is byte for byte `renamer zip` of the same folder (same modified times,
//     zone +09:00), read back by `zipkit test`
//   - photos with EXIF dates and the "사진을 찍은 날짜로" preset: the plan equals
//     `renamer plan` of the same folder (jpegmeta reads the dates on both sides)
// Artifact page: the sample through the viewer's downloads capability.
// Zero network requests and no console errors on every page.
//
//   node apps/renamer/tests/e2e.js   (needs require('playwright') with Chromium; cargo builds renamer and zipkit)
'use strict';
const assert = require('node:assert/strict');
const fs = require('node:fs');
const http = require('node:http');
const os = require('node:os');
const path = require('node:path');
const { execFileSync } = require('node:child_process');
const { pathToFileURL } = require('node:url');
const { chromium } = require('playwright');

const APP = path.join(__dirname, '..');
const ROOT = path.join(APP, '..', '..');
const FIX = path.join(__dirname, 'fixtures');
const BIN = path.join(ROOT, 'target', 'debug');
const SHOTS = process.env.RENAMER_SHOTS; // directory for screenshots, optional
const TMP = fs.mkdtempSync(path.join(os.tmpdir(), 'renamer-e2e-'));
const golden = JSON.parse(fs.readFileSync(path.join(__dirname, 'golden.json'), 'utf8'));
const G = (name) => golden.cases.find((c) => c.name === name);
const nameOf = (f) => (typeof f === 'string' ? f : f.name);
const sorted = (a) => [...a].sort();

function tool(name, args) {
  return execFileSync(path.join(BIN, name), args, { stdio: ['ignore', 'pipe', 'pipe'] });
}

// fname's plan for the request the page sent, from the native engine (`renamer plan`)
function nativePlan(request) {
  const f = path.join(TMP, 'req-' + Math.random().toString(36).slice(2) + '.json');
  fs.writeFileSync(f, JSON.stringify(request));
  return JSON.parse(tool('renamer', ['plan', f]).toString()).plan;
}

// A plan without the order of its input files (the page lists a folder in name order,
// golden.json keeps fname's case order): files, issues and roster matches by file name.
function norm(p) {
  const from = (i) => (i === null || i === undefined ? null : p.files[i].from);
  return {
    target: p.target,
    order_key: p.order_key,
    changed: p.changed,
    files: sorted(p.files.map((f) => JSON.stringify([f.from, f.to, f.changed, f.reasons]))),
    steps: sorted(p.steps.map((s) => JSON.stringify([s.from, s.to, s.temp, s.reason]))),
    issues: sorted(p.issues.map((x) => JSON.stringify([x.code, x.level, x.os, from(x.file), x.person, x.at, x.message]))),
    roster: p.roster && {
      matches: sorted(p.roster.matches.map((m, i) => JSON.stringify([p.files[i].from, m]))),
      missing: p.roster.missing,
      duplicates: p.roster.duplicates.map(([q, fs]) => [q, sorted(fs.map(from))]),
    },
  };
}

// the page's plan is fname's for its request, and golden.json's up to file order
function samePlan(s, g) {
  assert.deepEqual(s.plan, nativePlan(s.request));
  assert.deepEqual(norm(s.plan), norm(g.plan));
}

function zipNames(file) {
  tool('zipkit', ['test', file]);
  return tool('zipkit', ['list', file]).toString('utf8').trim().split('\n').slice(1).map((l) => l.split('\t').slice(7).join('\t'));
}

// The folder picker answers with a folder in the origin private file system.
function fakePicker() {
  window.__pick = 'pick';
  window.showDirectoryPicker = async () => (await navigator.storage.getDirectory()).getDirectoryHandle(window.__pick, { create: true });
}

async function fillFolder(page, files, dirs) {
  await page.evaluate(async ({ files, dirs }) => {
    const root = await navigator.storage.getDirectory();
    try { await root.removeEntry(window.__pick, { recursive: true }); } catch (e) { /* first time */ }
    const d = await root.getDirectoryHandle(window.__pick, { create: true });
    for (const [n, bytes] of files) {
      const h = await d.getFileHandle(n, { create: true });
      const w = await h.createWritable();
      await w.write(new Uint8Array(bytes));
      await w.close();
    }
    for (const n of dirs) await d.getDirectoryHandle(n, { create: true });
  }, { files: files.map(([n, b]) => [n, Array.from(b)]), dirs: dirs || [] });
}

async function readFolder(page) {
  const out = await page.evaluate(async () => {
    const d = await (await navigator.storage.getDirectory()).getDirectoryHandle(window.__pick);
    const r = [];
    for await (const [n, h] of d.entries()) {
      r.push([n, h.kind === 'file' ? Array.from(new Uint8Array(await (await h.getFile()).arrayBuffer())) : null]);
    }
    return r;
  });
  return new Map(out.map(([n, b]) => [n, b ? Buffer.from(b) : 'dir']));
}

// the target lives under "이름 규칙 고르기", closed at first
async function setTarget(page, v) {
  await page.evaluate(() => { document.querySelector('.opts-more').open = true; });
  await page.selectOption('#target', v);
}

async function settle(page) {
  await page.waitForFunction(() => {
    const s = window.renamerState;
    return s && s.plan && !s.busy && s.request;
  }, null, { timeout: 60000 });
  await page.waitForTimeout(400); // a change schedules a replan after 120 ms
  await page.waitForFunction(() => !window.renamerState.busy, null, { timeout: 60000 });
}

const state = (page) => page.evaluate(() => {
  const s = window.renamerState;
  return { mode: s.mode, plan: s.plan, view: s.view, request: s.request, items: s.items.map((it) => it.name) };
});

async function status(page, id, re) {
  await page.waitForFunction(({ id, re }) => new RegExp(re).test(document.getElementById(id).textContent), { id, re: re.source }, { timeout: 60000 });
  return page.textContent('#' + id);
}

// JPEG with EXIF DateTimeOriginal `when` (as dist.test.js)
function jpeg(when) {
  const t = [];
  const u16 = (v) => t.push(v & 255, v >> 8);
  const u32 = (v) => t.push(v & 255, (v >> 8) & 255, (v >> 16) & 255, (v >>> 24) & 255);
  t.push(0x49, 0x49, 0x2a, 0);
  u32(8);
  u16(1); u16(0x8769); u16(4); u32(1); u32(26); u32(0);
  u16(1); u16(0x9003); u16(2); u32(20); u32(44); u32(0);
  for (const ch of when) t.push(ch.charCodeAt(0));
  t.push(0);
  const len = 2 + 6 + t.length;
  return Buffer.from([0xff, 0xd8, 0xff, 0xe1, len >> 8, len & 255, 0x45, 0x78, 0x69, 0x66, 0, 0, ...t, 0xff, 0xd9]);
}

(async () => {
  const srv = http.createServer((q, s) => {
    s.setHeader('content-type', 'text/html; charset=utf-8');
    s.end(fs.readFileSync(path.join(APP, 'dist', 'renamer.html')));
  }).listen(0, '127.0.0.1');
  await new Promise((r) => srv.on('listening', r));
  const HOME = `http://127.0.0.1:${srv.address().port}/`;
  const browser = await chromium.launch({ env: { ...process.env, LANG: 'C.UTF-8', LC_ALL: 'C.UTF-8' } });
  const external = [];
  const errors = [];
  let ok = 0;
  // a page in a new context, or another page in `same`'s context (the same origin storage)
  async function newPage(init, same) {
    let ctx = same && same.context();
    if (!ctx) {
      ctx = await browser.newContext({ acceptDownloads: true, timezoneId: 'Asia/Seoul', locale: 'ko-KR' });
      if (init) await ctx.addInitScript(init);
    }
    const page = await ctx.newPage();
    page.on('request', (r) => {
      if (!/^(file|data|blob):/.test(r.url()) && r.url() !== HOME) external.push(r.url());
    });
    page.on('console', (m) => { if (m.type() === 'error') errors.push(m.text()); });
    page.on('pageerror', (e) => errors.push(String(e)));
    return page;
  }
  async function step(name, f) {
    await f();
    ok++;
    console.log('ok ' + name);
  }
  async function download(page, click) {
    const [dl] = await Promise.all([page.waitForEvent('download', { timeout: 60000 }), page.click(click)]);
    const p = path.join(TMP, `${ok}-${dl.suggestedFilename()}`);
    await dl.saveAs(p);
    return { path: p, name: dl.suggestedFilename(), bytes: fs.readFileSync(p) };
  }

  // ------------------------------------------------------------ folder path
  const page = await newPage(fakePicker);
  await page.goto(HOME);
  const teacher = G('teacher_folder');
  const tNames = teacher.request.files.map(nameOf);
  const tBytes = tNames.map((n, i) => Buffer.from(`과제 ${i}: ${n}\n`));
  let csvPath = null;

  await step('teacher folder: the plan from the page\'s controls is fname\'s (golden.json)', async () => {
    await fillFolder(page, tNames.map((n, i) => [n, tBytes[i]]));
    await page.click('#pick-folder');
    await settle(page);
    assert.equal((await state(page)).mode, 'folder');
    await page.selectOption('#add-rule', 'template');
    await setTarget(page, 'windows');
    await page.setInputFiles('#roster-input', path.join(FIX, '명단.xlsx'));
    await status(page, 'roster-status', /명단 7명/);
    await page.fill('#var-task', '독후감');
    await settle(page);
    const s = await state(page);
    samePlan(s, teacher);
    assert.deepEqual(s.view.missing.map((p) => p.name), ['이민', '김서연', '정하은']);
    assert.match(await page.textContent('#missing'), /과제를 안 낸 사람 3명/);
    // the class list's 번호 column fills {번호}; the file number is offered as {순번}
    const chips = await page.$$eval('[data-ins]', (bs) => bs.map((b) => b.dataset.ins));
    assert.ok(chips.includes('{번호}') && chips.includes('{순번}'), chips.join(' '));
    if (SHOTS) await page.screenshot({ path: path.join(SHOTS, 'renamer-plan.png'), fullPage: true });
  });

  await step('rename in place: the undo list first, then the planned names with the same bytes', async () => {
    const dl = await download(page, '#run');
    assert.match(dl.name, /^이름 되돌리기 목록 .*\.csv$/);
    assert.equal(dl.bytes.toString('utf8'), teacher.csv);
    csvPath = dl.path;
    await status(page, 'go-status', /바꿨어요/);
    const f = await readFolder(page);
    assert.deepEqual(sorted(f.keys()), sorted(teacher.after));
    teacher.after.forEach((n, i) => assert.deepEqual(f.get(n), tBytes[i], n)); // golden after[i] is file i's new name
    if (SHOTS) await page.screenshot({ path: path.join(SHOTS, 'renamer-done.png'), fullPage: true });
  });

  await step('"방금 바꾼 것 되돌리기" gives every name back', async () => {
    await page.click('#undo');
    await status(page, 'go-status', /되돌렸어요/);
    const f = await readFolder(page);
    assert.deepEqual(sorted(f.keys()), sorted(tNames));
    tNames.forEach((n, i) => assert.deepEqual(f.get(n), tBytes[i], n));
    await settle(page);
    samePlan(await state(page), teacher); // read again, planned again
  });

  await step('renamed again, the saved list restores the names from a fresh page', async () => {
    await download(page, '#run');
    await status(page, 'go-status', /바꿨어요/);
    assert.deepEqual(sorted((await readFolder(page)).keys()), sorted(teacher.after));
    const p2 = await newPage(null, page);
    await p2.goto(HOME);
    await p2.setInputFiles('#restore-input', csvPath);
    await status(p2, 'restore-status', /원래 이름으로 돌려요/);
    await p2.click('#restore-run');
    await status(p2, 'restore-status', /되돌렸어요/);
    const f = await readFolder(p2);
    assert.deepEqual(sorted(f.keys()), sorted(tNames));
    tNames.forEach((n, i) => assert.deepEqual(f.get(n), tBytes[i], n));
    // the same list a second time: the renamed files are not there
    await p2.click('#restore-run');
    await status(p2, 'restore-status', /없어요/);
    await p2.close();
  });

  await step('a cycle and a chain from a pasted table: the right bytes under every name, the subfolder kept', async () => {
    const c = G('cycles_and_chains');
    const names = c.request.files.map(nameOf);
    await fillFolder(page, names.map((n) => [n, Buffer.from('내용 ' + n)]), ['하위폴더']);
    await page.click('#pick-folder');
    await settle(page);
    await page.click('#clear-rules');
    await page.click('button[data-preset="map"]');
    const tsv = c.request.rules[0].pairs.map(([a, b]) => `${a}\t${b}`).join('\n');
    await page.fill('#map-paste', tsv);
    await page.dispatchEvent('#map-paste', 'change');
    await status(page, 'map-status', /5줄/);
    await setTarget(page, 'windows');
    await settle(page);
    samePlan(await state(page), c);
    await download(page, '#run');
    await status(page, 'go-status', /바꿨어요/);
    const f = await readFolder(page);
    assert.deepEqual(sorted(f.keys()), sorted([...c.after, '하위폴더']));
    names.forEach((n, i) => assert.equal(f.get(c.after[i]).toString(), '내용 ' + n));
    assert.equal(f.get('하위폴더'), 'dir');
  });

  // ------------------------------------------------------------ copy path (file://)
  const disk = await newPage();
  await disk.goto(pathToFileURL(path.join(APP, 'dist', 'renamer.html')).href);

  await step('copies: the zip is `renamer zip` of the same folder byte for byte', async () => {
    const c = G('copy_marks_numbered');
    const dir = path.join(TMP, 'copies');
    fs.mkdirSync(dir);
    const names = c.request.files.map(nameOf);
    names.forEach((n, i) => {
      const p = path.join(dir, n);
      fs.writeFileSync(p, `사본 ${i}\n`.repeat(100 * (i + 1)));
      const t = 1772429400 + i * 3600; // 2026-03-02 14:30 +09:00 onwards
      fs.utimesSync(p, t, t);
    });
    await disk.setInputFiles('#files', names.map((n) => path.join(dir, n)));
    await settle(disk);
    assert.equal((await state(disk)).mode, 'copy');
    await disk.selectOption('#add-rule', 'strip_copy');
    await setTarget(disk, 'windows');
    await settle(disk);
    samePlan(await state(disk), c);
    const dl = await download(disk, '#download');
    assert.deepEqual(sorted(zipNames(dl.path)), sorted(c.plan.files.map((f) => f.to)));
    const req = path.join(TMP, 'strip.json');
    fs.writeFileSync(req, JSON.stringify({ target: 'windows', rules: [{ type: 'strip_copy' }] }));
    const cli = path.join(TMP, 'cli.zip');
    tool('renamer', ['zip', req, dir, '-o', cli, '--zone', '+09:00']);
    assert.ok(fs.readFileSync(cli).equals(dl.bytes), 'the page zip differs from `renamer zip`');
    await status(disk, 'go-status', /받았어요/);
  });

  await step('photos: dates from EXIF as `renamer plan` reads them', async () => {
    const dir = path.join(TMP, 'photos');
    fs.mkdirSync(dir);
    const files = [['IMG_0003.JPG', '2026:03:02 09:00:00'], ['IMG_0001.JPG', '2026:03:01 10:00:00'], ['KakaoTalk_20260302_1234.jpg', null], ['메모.txt', null]];
    files.forEach(([n, when], i) => {
      const p = path.join(dir, n);
      fs.writeFileSync(p, when ? jpeg(when) : Buffer.from('글 ' + i));
      const t = 1772600000 + i * 61;
      fs.utimesSync(p, t, t);
    });
    await disk.setInputFiles('#files', files.map(([n]) => path.join(dir, n)));
    await settle(disk);
    await disk.click('#clear-rules');
    await disk.click('button[data-preset="photo"]');
    await setTarget(disk, 'all');
    await settle(disk);
    const s = await state(disk);
    const req = path.join(TMP, 'photo.json');
    fs.writeFileSync(req, JSON.stringify({ target: 'all', rules: s.request.rules }));
    const cli = JSON.parse(tool('renamer', ['plan', req, dir, '--zone', '+09:00']).toString());
    assert.deepEqual(s.plan, cli.plan);
    const to = Object.fromEntries(s.plan.files.map((f) => [f.from, f.to]));
    assert.equal(to['IMG_0003.JPG'], '2026-03-02_IMG_0003.jpg');
    assert.equal(to['IMG_0001.JPG'], '2026-03-01_IMG_0001.jpg');
    assert.match(to['KakaoTalk_20260302_1234.jpg'], /^2026-03-04_KakaoTalk/); // no EXIF: modified date
  });

  // ------------------------------------------------------------ artifact page
  const art = await newPage(() => {
    window.claude = {
      use: async (name) => (name === 'downloads' ? {
        save: async ({ filename, data }) => {
          const b = new Uint8Array(await data.arrayBuffer());
          window.__saved = { filename, bytes: Array.from(b) };
        },
      } : null),
    };
  });
  await art.goto(pathToFileURL(path.join(APP, 'dist', 'renamer.artifact.html')).href);
  await step('artifact page: the sample, saved through the downloads capability', async () => {
    await art.click('#sample');
    await status(art, 'roster-status', /명단 7명/);
    await settle(art);
    const s = await state(art);
    assert.equal(s.mode, 'copy');
    assert.ok(s.view.counts.changed >= 5, JSON.stringify(s.view.counts));
    assert.ok(s.view.missing.length >= 1);
    if (SHOTS) await art.screenshot({ path: path.join(SHOTS, 'renamer-artifact.png'), fullPage: true });
    await art.click('#download');
    await art.waitForFunction(() => window.__saved, null, { timeout: 30000 });
    const got = await art.evaluate(() => window.__saved);
    assert.match(got.filename, /\.zip$/);
    const p = path.join(TMP, 'artifact.zip');
    fs.writeFileSync(p, Buffer.from(got.bytes));
    const names = zipNames(p);
    assert.equal(names.length, s.items.length);
    assert.ok(names.includes('10202_이민수_독후감.hwp'), names.join(', '));
  });

  await step('zero network requests, no console errors', () => {
    assert.deepEqual(external, []);
    assert.deepEqual(errors, []);
  });

  await browser.close();
  srv.close();
  fs.rmSync(TMP, { recursive: true, force: true });
  console.log(`renamer e2e: ${ok} steps passed`);
})().catch((e) => {
  console.log('FAIL ' + String(e.stack || e));
  process.exit(1);
});
