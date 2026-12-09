// Browser test of the committed pages, opened from disk (file://) in Chromium,
// on the fixture album copied with the modified times golden.json gives:
//
// Standalone page: the album through the folder picker; every capture time,
// its source and SHA-256, and every new name and folder as golden.json says;
// identical and similar sets as golden.json, from Chromium's own decoding of
// the photos; the zip downloaded is byte for byte the native engine's archive
// (golden default_zip_sha256), reads back with Python's zipfile and holds the
// original bytes; with similar-photo grouping off it equals `photosort zip`
// from the command line byte for byte; the other option cases; "추천만 넣기"
// leaves the rest of a set out and the zip follows; writing into a folder
// (File System Access, a stand-in directory) writes the same files and skips
// names already there; zero network requests and no console errors.
// Artifact page: the sample album, saved through the viewer's downloads capability.
//
//   node apps/photosort/tests/e2e.js     (needs require('playwright') with Chromium, python3, cargo)
'use strict';
const assert = require('node:assert/strict');
const crypto = require('node:crypto');
const fs = require('node:fs');
const os = require('node:os');
const path = require('node:path');
const { execFileSync } = require('node:child_process');
const { pathToFileURL } = require('node:url');
const { chromium } = require('playwright');

const ROOT = path.join(__dirname, '..', '..', '..');
const APP = path.join(__dirname, '..');
const ALBUM = path.join(__dirname, 'fixtures', 'album');
const ORACLE = path.join(ROOT, 'research', 'photosort', 'oracle.py');
const SHOTS = process.env.PHOTOSORT_SHOTS; // directory for screenshots, optional
const TMP = fs.mkdtempSync(path.join(os.tmpdir(), 'photosort-e2e-'));
const golden = JSON.parse(fs.readFileSync(path.join(__dirname, 'golden.json'), 'utf8'));
const sha = (b) => crypto.createHash('sha256').update(b).digest('hex');

// the album with the modified times the tests agree on (git does not keep them)
function copyAlbum() {
  const dst = path.join(TMP, 'album');
  fs.cpSync(ALBUM, dst, { recursive: true });
  for (const p of Object.keys(golden.times)) {
    const ms = golden.mtime_ms[p] !== undefined ? golden.mtime_ms[p] : golden.default_mtime_ms;
    fs.utimesSync(path.join(TMP, p), ms / 1000, ms / 1000);
  }
  return dst;
}

function cliZip(album, out) {
  execFileSync('cargo', ['run', '-q', '--release', '-p', 'photosort', '--', 'zip', '--zone', '+09:00', album, '-o', out],
    { cwd: ROOT, stdio: ['ignore', 'pipe', 'pipe'] });
  return fs.readFileSync(out);
}

// Python's zipfile: testzip, then {name: sha256} of every member
function pyZip(file) {
  const out = execFileSync('python3', ['-I', '-c', `
import hashlib, json, sys, zipfile
z = zipfile.ZipFile(sys.argv[1])
assert z.testzip() is None, z.testzip()
print(json.dumps({i.filename: [hashlib.sha256(z.read(i)).hexdigest(), list(i.date_time)] for i in z.infolist()}, ensure_ascii=False))
`, file], { encoding: 'utf8' });
  return JSON.parse(out);
}

function oracleZip(file, album) {
  try {
    return execFileSync('python3', ['-I', ORACLE, '--zip', file, '--album', album], { encoding: 'utf8', stdio: ['ignore', 'pipe', 'pipe'] });
  } catch (e) {
    throw new Error('oracle: ' + (e.stdout || '') + (e.stderr || ''));
  }
}

async function settle(page) {
  await page.waitForFunction(() => window.photosortState && window.photosortState.plan && !window.photosortState.busy &&
    window.photosortState.items.every((it) => it.info), null, { timeout: 120000 });
  // a replan after a click is asynchronous: wait until the page shows the plan it holds
  await page.waitForTimeout(200);
}

async function state(page) {
  return page.evaluate(() => {
    const S = window.photosortState;
    return {
      items: S.items.map((it) => ({ path: it.path, when: it.info.when, sha256: it.sha256, dhash: it.dhash || null })),
      plan: S.plan,
    };
  });
}

function sets(st, v) {
  return v.map((s) => s.map((i) => st.items[i].path));
}

function namesOf(st) {
  const o = {};
  st.plan.items.forEach((p, i) => { o[st.items[i].path] = p.path || null; });
  return o;
}

async function setOpt(page, name, value) {
  await page.check(`input[name=${name}][value="${value}"]`);
  await settle(page);
}

async function download(page) {
  const [dl] = await Promise.all([page.waitForEvent('download'), page.click('#download')]);
  const p = path.join(TMP, 'dl-' + Date.now() + '.zip');
  await dl.saveAs(p);
  return { name: dl.suggestedFilename(), path: p, bytes: fs.readFileSync(p) };
}

// A directory handle in memory, enough for the page's folder writer.
function fakeDirectoryPicker() {
  const store = new Map(); // path -> Uint8Array
  function dir(prefix) {
    return {
      kind: 'directory',
      async getDirectoryHandle(name, o) {
        const p = prefix + name + '/';
        if (!(o && o.create) && ![...store.keys()].some((k) => k.startsWith(p))) throw new DOMException('no', 'NotFoundError');
        return dir(p);
      },
      async getFileHandle(name, o) {
        const p = prefix + name;
        if (!store.has(p)) {
          if (!(o && o.create)) throw new DOMException('no', 'NotFoundError');
        }
        return {
          kind: 'file',
          async createWritable() {
            const parts = [];
            return {
              async write(d) { parts.push(new Uint8Array(await new Blob([d]).arrayBuffer())); },
              async close() { store.set(p, new Uint8Array(await new Blob(parts).arrayBuffer())); },
            };
          },
        };
      },
    };
  }
  window.__written = store;
  window.showDirectoryPicker = async () => dir('');
}

(async () => {
  const album = copyAlbum();
  const browser = await chromium.launch({ env: { ...process.env, LANG: 'C.UTF-8', LC_ALL: 'C.UTF-8' } });
  const external = [];
  const errors = [];
  let ok = 0;
  async function newPage(init) {
    const ctx = await browser.newContext({ acceptDownloads: true, timezoneId: 'Asia/Seoul', locale: 'ko-KR' });
    if (init) await ctx.addInitScript(init);
    const page = await ctx.newPage();
    page.on('request', (r) => {
      if (!/^(file|data|blob):/.test(r.url())) external.push(r.url());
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

  // ------------------------------------------------------------ standalone page
  const page = await newPage(fakeDirectoryPicker);
  await page.goto(pathToFileURL(path.join(APP, 'dist', 'photosort.html')).href);
  await page.setInputFiles('#folder', album);
  await settle(page);
  const def = golden.cases.find((c) => c.name === 'default');
  let st = await state(page);

  await step('every capture time, its source and SHA-256', () => {
    assert.deepEqual(st.items.map((it) => it.path).sort(), Object.keys(golden.times).sort());
    for (const it of st.items) {
      assert.equal(it.when ? `${it.when.at} ${it.when.source}` : null, golden.times[it.path], it.path);
      assert.equal(it.sha256, golden.sha256[it.path], it.path);
    }
  });

  await step('default names and folders; identical and similar sets from Chromium\'s decoding', () => {
    assert.deepEqual(namesOf(st), def.names);
    assert.deepEqual(sets(st, st.plan.identical), def.identical);
    assert.deepEqual(sets(st, st.plan.near), def.near);
    // every JPEG and PNG decoded and hashed; the HEIC is not decodable in Chromium
    assert.equal(st.items.filter((it) => it.dhash).length, 14);
  });

  if (SHOTS) await page.screenshot({ path: path.join(SHOTS, 'photosort-plan.png'), fullPage: true });

  await step('the zip is the native engine\'s archive byte for byte and reads back', async () => {
    const dl = await download(page);
    assert.match(dl.name, /\.zip$/);
    assert.equal(sha(dl.bytes), golden.default_zip_sha256);
    const z = pyZip(dl.path);
    const copied = Object.entries(def.names).filter(([, n]) => n);
    assert.equal(Object.keys(z).length, copied.length + 1);
    for (const [from, to] of copied) assert.equal(z[to][0], golden.sha256[from], to);
    oracleZip(dl.path, album);
  });

  await step('similar grouping off: the zip equals `photosort zip` byte for byte', async () => {
    await setOpt(page, 'near', 'off');
    const dl = await download(page);
    const cli = cliZip(album, path.join(TMP, 'cli.zip'));
    assert.ok(dl.bytes.equals(cli), `page ${dl.bytes.length} B, CLI ${cli.length} B`);
  });

  await step('the other option cases', async () => {
    const radios = (o) => ({ folders: o.folders, identical: o.identical, near: o.near === null ? 'off' : String(o.near) });
    for (const c of golden.cases) {
      const r = radios(c.opts);
      // the page offers 4, 7 and 12 bits; other thresholds are for the engine's callers
      if (!(await page.$(`input[name=near][value="${r.near}"]`))) continue;
      for (const [k, v] of Object.entries(r)) await setOpt(page, k, v);
      st = await state(page);
      assert.deepEqual(namesOf(st), c.names, c.name);
      assert.deepEqual(sets(st, st.plan.identical), c.identical, c.name);
      assert.deepEqual(sets(st, st.plan.near), c.near, c.name);
    }
    for (const [k, v] of Object.entries(radios(def.opts))) await setOpt(page, k, v);
  });

  await step('"추천만 넣기" leaves the rest of a set out, and the zip follows', async () => {
    st = await state(page);
    const k = st.plan.near.findIndex((g) => g.some((i) => st.items[i].path.includes('sideways')));
    const g = st.plan.near[k];
    await page.click(`button[data-best="${k}"]`);
    await settle(page);
    st = await state(page);
    const out = g.filter((i) => !st.plan.items[i].best);
    for (const i of g) assert.equal(!!st.plan.items[i].path, !!st.plan.items[i].best, st.items[i].path);
    assert.equal(st.plan.counts.left_out, out.length);
    // the copy left in the same second no longer needs its _2
    const names = namesOf(st);
    assert.equal(names['album/phone/IMG_0006.JPG'], '2026/03/2026-03-04_182000.jpg');
    const dl = await download(page);
    const z = pyZip(dl.path);
    const copied = Object.entries(names).filter(([, n]) => n);
    assert.deepEqual(Object.keys(z).sort(), [...copied.map(([, n]) => n), '정리 목록.csv'].sort());
    for (const [from, to] of copied) assert.equal(z[to][0], golden.sha256[from], to);
    oracleZip(dl.path, album);
    // and back
    await page.click(`button[data-all="${k}"]`);
    await settle(page);
    st = await state(page);
    assert.deepEqual(namesOf(st), def.names);
  });

  await step('writing into a folder: the same files; names already there are skipped', async () => {
    await page.evaluate(() => window.__written.set('2026/03/2026-03-05_091500.jpg', new Uint8Array([1, 2, 3])));
    await page.click('#to-folder');
    await page.waitForFunction(() => /썼어요/.test(document.getElementById('dl-status').textContent), null, { timeout: 60000 });
    const status = await page.textContent('#dl-status');
    const written = await page.evaluate(() => [...window.__written].map(([p, b]) => [p, Array.from(b)]));
    const w = new Map(written.map(([p, b]) => [p, Buffer.from(b)]));
    for (const [from, to] of Object.entries(def.names)) {
      if (!to) continue;
      if (to === '2026/03/2026-03-05_091500.jpg') assert.deepEqual([...w.get(to)], [1, 2, 3], 'not overwritten');
      else assert.equal(sha(w.get(to)), golden.sha256[from], to);
    }
    assert.ok(w.get('정리 목록.csv').toString('utf8').startsWith('﻿원본,'));
    assert.match(status, /건너뛰었어요/);
  });

  // ------------------------------------------------------------ artifact page
  const saved = [];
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
  await art.goto(pathToFileURL(path.join(APP, 'dist', 'photosort.artifact.html')).href);
  await step('artifact page: the sample album through the downloads capability', async () => {
    await art.click('#sample');
    await settle(art);
    const s = await state(art);
    assert.equal(s.items.length, 9);
    assert.equal(s.plan.identical.length, 1);
    assert.ok(s.plan.near.length >= 2, JSON.stringify(sets(s, s.plan.near)));
    await art.click('#download');
    await art.waitForFunction(() => window.__saved, null, { timeout: 30000 });
    const got = await art.evaluate(() => window.__saved);
    assert.match(got.filename, /\.zip$/);
    const p = path.join(TMP, 'artifact.zip');
    fs.writeFileSync(p, Buffer.from(got.bytes));
    const z = pyZip(p);
    assert.equal(Object.keys(z).length, s.plan.counts.copied + 1);
    assert.ok(Object.keys(z).includes('2026/03/2026-03-02_143015.jpg'));
    saved.push(got.filename);
    if (SHOTS) await art.screenshot({ path: path.join(SHOTS, 'photosort-artifact.png'), fullPage: true });
  });

  await step('zero network requests, no console errors', () => {
    assert.deepEqual(external, []);
    assert.deepEqual(errors, []);
  });

  await browser.close();
  fs.rmSync(TMP, { recursive: true, force: true });
  console.log(`photosort e2e: ${ok} steps passed`);
})().catch((e) => {
  console.log('FAIL ' + String(e.stack || e));
  process.exit(1);
});
