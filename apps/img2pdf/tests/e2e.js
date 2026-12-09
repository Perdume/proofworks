// Browser test of the committed pages, opened from disk (file://) in Chromium.
//
// Standalone page: phone photos, a PNG and a HEIC through the file picker;
// turn, reorder with the buttons and by dragging; the PDF downloaded equals
// what the engine builds from the original files (JPEG byte for byte) and
// research/img2pdf/oracle.py checks it with pypdf and poppler (picture bytes,
// upright pages, no metadata); WebP and a transparent PNG converted in the
// browser; a crop and a four-corner straightening checked by the colours of
// the page picture; black and white; three large photos under a 1 MB limit;
// the sample; zero network requests and no console errors throughout.
// Artifact page: the same engine through the viewer's downloads capability.
//
//   node apps/img2pdf/tests/e2e.js            (needs require('playwright'), python3 with pypdf, poppler)
'use strict';
const assert = require('node:assert/strict');
const fs = require('node:fs');
const os = require('node:os');
const path = require('node:path');
const { execFileSync } = require('node:child_process');
const { pathToFileURL } = require('node:url');
const { chromium } = require('playwright');

const ROOT = path.join(__dirname, '..', '..', '..');
const APP = path.join(__dirname, '..');
const FIX = path.join(__dirname, 'fixtures');
const ORACLE = path.join(ROOT, 'research', 'img2pdf', 'oracle.py');
const SHOTS = process.env.IMG2PDF_SHOTS; // directory for screenshots, optional
const TMP = fs.mkdtempSync(path.join(os.tmpdir(), 'img2pdf-e2e-'));
const fx = (f) => path.join(FIX, f);

function oracle(args) {
  return execFileSync('python3', ['-I', ORACLE, ...args], { encoding: 'utf8', stdio: ['ignore', 'pipe', 'pipe'] });
}
function stats(pdf) {
  return oracle(['--stats', pdf]).trim().split('\n').map((l) => JSON.parse(l));
}
function check(pdf, files, turns, opts, converted) {
  try {
    return oracle(['--pdf', pdf, '--opts', JSON.stringify(opts), '--files', files.map(fx).join(','),
      '--turns', turns.join(','), '--converted', (converted || files.map(() => 0)).join(',')]);
  } catch (e) {
    throw new Error('oracle: ' + (e.stdout || '') + (e.stderr || ''));
  }
}

async function engineFromPage(file) {
  const html = fs.readFileSync(path.join(APP, 'dist', file), 'utf8');
  const wasm = Buffer.from(/const IMG2PDF_WASM_B64 = "([A-Za-z0-9+/=]*)";/.exec(html)[1], 'base64');
  const glue = /<script id="glue">([\s\S]*?)<\/script>/.exec(html)[1];
  const g = new Function(glue + '\nreturn img2pdfGlue;')();
  return g((await WebAssembly.instantiate(wasm, {})).instance);
}
function expected(call, files, turns, opts) {
  const parts = files.map((f) => fs.readFileSync(fx(f)));
  const r = call('build', new Uint8Array(Buffer.concat(parts)), {
    paper: opts.paper, margin_mm: opts.margin_mm, fit: 'contain', orient: 'auto',
    images: parts.map((p, i) => ({ len: p.length, turns: turns[i], exif: true })),
  });
  assert.ok(!r.meta.error, JSON.stringify(r.meta));
  return Buffer.from(r.data);
}

async function download(page, selector) {
  const [dl] = await Promise.all([page.waitForEvent('download'), page.click(selector)]);
  const p = path.join(TMP, 'dl-' + Date.now() + '.pdf');
  await dl.saveAs(p);
  return { name: dl.suggestedFilename(), path: p, bytes: fs.readFileSync(p) };
}
const names = (page) => page.$$eval('#grid .tile .name', (n) => n.map((x) => x.textContent));
async function make(page) {
  await page.click('#make');
  await page.waitForFunction(() => !document.querySelector('#result').hidden && !document.querySelector('#make').disabled, null, { timeout: 120000 });
}
async function tileButton(page, i, label) {
  await page.click(`#grid .tile:nth-child(${i}) button[title="${label}"]`);
}
// drag the crop handles to normalized points
async function dragHandles(page, pts) {
  for (let i = 0; i < 4; i++) {
    const box = await page.locator('#ed-svg').boundingBox();
    const h = await page.locator(`#ed-svg .h[data-i="${i}"]`).boundingBox();
    await page.mouse.move(h.x + h.width / 2, h.y + h.height / 2);
    await page.mouse.down();
    await page.mouse.move(box.x + pts[i][0] * box.width, box.y + pts[i][1] * box.height, { steps: 4 });
    await page.mouse.up();
  }
}

async function standalone(browser, call) {
  const file = 'img2pdf.html';
  const url = pathToFileURL(path.join(APP, 'dist', file)).href;
  const context = await browser.newContext({ acceptDownloads: true, locale: 'ko-KR', viewport: { width: 1100, height: 900 } });
  const requests = [];
  const problems = [];
  context.on('request', (r) => { if (r.url() !== url && !/^(blob|data):/.test(r.url())) requests.push(r.url()); });
  const page = await context.newPage();
  page.on('pageerror', (e) => problems.push('pageerror: ' + e.message));
  page.on('console', (m) => { if (m.type() === 'error' || m.type() === 'warning') problems.push(m.type() + ': ' + m.text()); });
  await page.goto(url);
  await page.evaluate(() => window.img2pdf.engine.ready);
  assert.equal(await page.evaluate(() => window.img2pdf.engine.mode), 'worker', 'the engine runs in a Web Worker');
  const t0 = Date.now();

  // 1. phone photos, a PNG, a HEIC
  await page.setInputFiles('#file', ['orient-6.jpg', 'phone-samsung.jpg', 'rgb.png', 'phone-iphone.jpg', 'header-only.heic'].map(fx));
  await page.waitForFunction(() => document.querySelectorAll('#grid .tile').length === 4);
  assert.ok(await page.isVisible('#heic-note'), 'HEIC: how to get a JPEG from an iPhone');
  assert.match(await page.textContent('#summary'), /사진 4장 → PDF 4쪽\. 위치정보가 든 사진 2장/);
  assert.match(await page.textContent('#estimate'), /모든 사진을 원본 화질 그대로/);
  // turn rgb.png right, then reorder: phone-iphone to the front with the buttons, then drag
  await tileButton(page, 3, '오른쪽으로 돌리기');
  for (let i = 4; i > 1; i--) await tileButton(page, i, '앞으로');
  assert.deepEqual(await names(page), ['phone-iphone.jpg', 'orient-6.jpg', 'phone-samsung.jpg', 'rgb.png']);
  const t2 = page.locator('#grid .tile:nth-child(2)');
  const t3box = await page.locator('#grid .tile:nth-child(3)').boundingBox();
  await t2.dragTo(page.locator('#grid .tile:nth-child(3)'), { targetPosition: { x: t3box.width - 10, y: 40 } });
  assert.deepEqual(await names(page), ['phone-iphone.jpg', 'phone-samsung.jpg', 'orient-6.jpg', 'rgb.png']);
  if (SHOTS) await page.screenshot({ path: path.join(SHOTS, 'arranged.png'), fullPage: true });
  await make(page);
  assert.match(await page.textContent('#result-summary'), /4쪽 PDF/);
  const notes = await page.$$eval('#result-notes li', (l) => l.map((x) => x.textContent).join('\n'));
  assert.match(notes, /모든 사진을 원본 화질 그대로/);
  assert.match(notes, /위치정보\(GPS\)가 있던 사진 2장/);
  const files1 = ['phone-iphone.jpg', 'phone-samsung.jpg', 'orient-6.jpg', 'rgb.png'];
  const turns1 = [0, 0, 0, 1];
  const d1 = await download(page, '#download');
  assert.equal(d1.name, 'phone-iphone 외 3장.pdf');
  assert.ok(d1.bytes.equals(expected(call, files1, turns1, { paper: 'a4', margin_mm: 5 })), 'download = engine on the original files');
  check(d1.path, files1, turns1, { paper: 'a4', margin_mm: 5 });

  // 2. pictures the browser converts: a transparent PNG and a WebP, on Letter with no margin
  await page.setInputFiles('#file', [fx('shot-rgba.png'), fx('lossy.webp')]);
  await page.waitForFunction(() => document.querySelectorAll('#grid .tile').length === 6);
  const badges = await page.$$eval('#grid .tile .badges', (b) => b.map((x) => x.textContent));
  assert.match(badges[4], /다시 저장/);
  assert.match(badges[5], /다시 저장/);
  assert.match(badges[0], /원본 그대로/);
  await page.check('input[name=paper][value=letter]');
  await page.check('input[name=margin][value="0"]');
  await make(page);
  const d2 = await download(page, '#download');
  check(d2.path, [...files1, 'shot-rgba.png', 'lossy.webp'], [...turns1, 0, 0], { paper: 'letter', margin_mm: 0 }, [0, 0, 0, 0, 1, 1]);
  const s2 = stats(d2.path);
  assert.equal(s2[4].filter, '/FlateDecode', 'the transparent PNG stays lossless (drawn on white)');
  assert.equal(s2[5].filter, '/DCTDecode');

  // 3. crop orient-6 (third) to its bottom-right quarter: yellow only
  await page.click('#clear');
  await page.setInputFiles('#file', [fx('orient-6.jpg')]);
  await page.waitForFunction(() => document.querySelectorAll('#grid .tile').length === 1);
  await tileButton(page, 1, '자르기');
  await page.waitForSelector('#editor[open]');
  await dragHandles(page, [[0.55, 0.55], [1, 0.55], [1, 1], [0.55, 1]]);
  await page.click('#ed-apply');
  await page.waitForFunction(() => document.querySelector('#grid .tile .badges').textContent.includes('잘림'));
  await make(page);
  const s3 = stats((await download(page, '#download')).path)[0];
  assert.ok(Math.abs(s3.size[0] - 27) <= 2 && Math.abs(s3.size[1] - 18) <= 2, 'cropped size ' + s3.size);
  assert.ok(s3.mean[0] > 200 && s3.mean[1] > 170 && s3.mean[2] < 90, 'cropped to yellow: ' + s3.mean);

  // 4. straighten a tilted red quad on white with four free corners
  await page.click('#clear');
  const Q = [[0.2, 0.15], [0.85, 0.1], [0.9, 0.8], [0.1, 0.9]];
  const quadJpeg = await page.evaluate(async (Q) => {
    const c = document.createElement('canvas');
    c.width = 400; c.height = 300;
    const x = c.getContext('2d');
    x.fillStyle = '#fff'; x.fillRect(0, 0, 400, 300);
    x.fillStyle = '#d01010';
    x.beginPath();
    Q.forEach(([u, v], i) => (i ? x.lineTo(u * 400, v * 300) : x.moveTo(u * 400, v * 300)));
    x.closePath(); x.fill();
    const b = await new Promise((r) => c.toBlob(r, 'image/jpeg', 0.95));
    return Array.from(new Uint8Array(await b.arrayBuffer()));
  }, Q);
  await page.setInputFiles('#file', { name: 'tilted.jpg', mimeType: 'image/jpeg', buffer: Buffer.from(quadJpeg) });
  await page.waitForFunction(() => document.querySelectorAll('#grid .tile').length === 1);
  await tileButton(page, 1, '자르기');
  await page.waitForSelector('#editor[open]');
  await page.check('#ed-free');
  // a hair inside the red corners
  const inset = Q.map(([u, v]) => [u + (0.5 - u) * 0.03, v + (0.5 - v) * 0.03]);
  await dragHandles(page, inset);
  if (SHOTS) await page.screenshot({ path: path.join(SHOTS, 'straighten.png') });
  await page.click('#ed-apply');
  await page.waitForFunction(() => document.querySelector('#grid .tile .badges').textContent.includes('잘림'));
  await make(page);
  const s4 = stats((await download(page, '#download')).path)[0];
  assert.ok(s4.mean[0] > 185 && s4.mean[1] < 60 && s4.mean[2] < 60, 'straightened to red only: ' + s4.mean);

  // 5. black and white
  await page.click('#clear');
  await page.setInputFiles('#file', [fx('orient-1.jpg'), fx('rgb.png')]);
  await page.waitForFunction(() => document.querySelectorAll('#grid .tile').length === 2);
  await page.check('input[name=color][value=gray]');
  assert.match(await page.textContent('#estimate'), /2장은 브라우저에서 다시 저장/);
  await make(page);
  for (const s of stats((await download(page, '#download')).path)) assert.ok(s.sat <= 3, 'grey page: ' + JSON.stringify(s));
  await page.check('input[name=color][value=color]');

  // 6. three large photos under a 1 MB limit
  await page.click('#clear');
  const big = await page.evaluate(async () => {
    const out = [];
    for (let k = 0; k < 3; k++) {
      const c = document.createElement('canvas');
      c.width = 2400; c.height = 3200;
      const x = c.getContext('2d');
      const g = x.createLinearGradient(0, 0, 2400, 3200);
      g.addColorStop(0, `hsl(${k * 120},70%,60%)`); g.addColorStop(1, '#203040');
      x.fillStyle = g; x.fillRect(0, 0, 2400, 3200);
      const img = x.getImageData(0, 0, 2400, 3200);
      let s = 12345 + k;
      for (let i = 0; i < img.data.length; i += 4) {
        s = (s * 1103515245 + 12345) >>> 0;
        const n = (s >>> 24) - 128;
        img.data[i] += n >> 2; img.data[i + 1] += n >> 2; img.data[i + 2] += n >> 2;
      }
      x.putImageData(img, 0, 0);
      const b = await new Promise((r) => c.toBlob(r, 'image/jpeg', 0.95));
      out.push(new File([b], `big-${k + 1}.jpg`, { type: 'image/jpeg' }));
    }
    // hand them to the file input as a picker would (megabytes stay in the page)
    const dt = new DataTransfer();
    out.forEach((f) => dt.items.add(f));
    const input = document.getElementById('file');
    input.files = dt.files;
    input.dispatchEvent(new Event('change'));
    return out.map((f) => f.size);
  });
  const bigTotal = big.reduce((a, b) => a + b, 0);
  assert.ok(bigTotal > 3e6, 'large photos: ' + bigTotal);
  await page.waitForFunction(() => document.querySelectorAll('#grid .tile').length === 3, null, { timeout: 30000 });
  await page.selectOption('#cap', '1');
  assert.match(await page.textContent('#estimate'), /상한 1\.00 MB보다 커서/);
  const tc = Date.now();
  await make(page);
  const capMs = Date.now() - tc;
  assert.match(await page.$$eval('#result-notes li', (l) => l.map((x) => x.textContent).join('\n')), /용량 상한에 맞추려고/);
  const d6 = await download(page, '#download');
  assert.ok(d6.bytes.length <= 1000000, 'under 1 MB: ' + d6.bytes.length);
  assert.ok(d6.bytes.length > 600000, 'uses the room it has: ' + d6.bytes.length);
  const s6 = stats(d6.path);
  assert.equal(s6.length, 3);
  // a limit the originals already meet changes nothing
  await page.selectOption('#cap', '20');
  await make(page);
  assert.match(await page.$$eval('#result-notes li', (l) => l.map((x) => x.textContent).join('\n')), /상한 20\.0 MB 안이라 줄이지 않았어요/);
  const d6b = await download(page, '#download');
  assert.ok(d6b.bytes.length > bigTotal, 'originals kept');
  if (SHOTS) await page.screenshot({ path: path.join(SHOTS, 'cap.png'), fullPage: true });

  // 7. the sample
  await page.selectOption('#cap', '0');
  await page.click('#clear');
  await page.click('#sample');
  await page.waitForFunction(() => document.querySelectorAll('#grid .tile').length === 2);
  await make(page);
  assert.equal(stats((await download(page, '#download')).path).length, 2);

  assert.deepEqual(requests, [], 'network requests');
  assert.deepEqual(problems, [], 'console');
  await context.close();
  return `ok (pass-through bytes, upright, converted, crop, straighten, grey, 1 MB limit in ${capMs} ms, worker, 0 network requests, ${Date.now() - t0} ms)`;
}

async function artifact(browser, call) {
  const file = 'img2pdf.artifact.html';
  const url = pathToFileURL(path.join(APP, 'dist', file)).href;
  const context = await browser.newContext({ locale: 'ko-KR' });
  const requests = [];
  const problems = [];
  context.on('request', (r) => { if (r.url() !== url && !/^(blob|data):/.test(r.url())) requests.push(r.url()); });
  const page = await context.newPage();
  page.on('pageerror', (e) => problems.push('pageerror: ' + e.message));
  page.on('console', (m) => { if (m.type() === 'error' || m.type() === 'warning') problems.push(m.type() + ': ' + m.text()); });
  // the viewer's downloads capability, as the page sees it
  await page.addInitScript(() => {
    window.claude = { use: async (name) => (name === 'downloads' ? { save: async ({ filename, data }) => {
      window.__saved = { filename, type: data.type, bytes: Array.from(new Uint8Array(await data.arrayBuffer())) };
    } } : null) };
  });
  await page.goto(url);
  await page.evaluate(() => window.img2pdf.engine.ready);
  await page.setInputFiles('#file', [fx('phone-samsung.jpg'), fx('meta.png')]);
  await page.waitForFunction(() => document.querySelectorAll('#grid .tile').length === 2);
  await make(page);
  await page.click('#download');
  await page.waitForFunction(() => window.__saved);
  const saved = await page.evaluate(() => window.__saved);
  assert.equal(saved.filename, 'phone-samsung 외 1장.pdf');
  assert.equal(saved.type, 'application/pdf');
  assert.ok(Buffer.from(saved.bytes).equals(expected(call, ['phone-samsung.jpg', 'meta.png'], [0, 0], { paper: 'a4', margin_mm: 5 })));
  assert.match(await page.textContent('#dl-status'), /저장했어요/);
  assert.deepEqual(requests, [], 'network requests');
  assert.deepEqual(problems, [], 'console');
  await context.close();
  return 'ok (viewer downloads capability, same bytes, 0 network requests)';
}

(async () => {
  // a UTF-8 locale for the browser process, or Chromium names Korean downloads "download"
  const browser = await chromium.launch({ env: { ...process.env, LANG: 'C.UTF-8', LC_ALL: 'C.UTF-8' } });
  let code = 0;
  try {
    const call = await engineFromPage('img2pdf.html');
    console.log('e2e img2pdf.html: ' + (await standalone(browser, call)));
    console.log('e2e img2pdf.artifact.html: ' + (await artifact(browser, call)));
  } catch (e) {
    console.log('FAIL ' + (e.stack || e));
    code = 1;
  } finally {
    await browser.close();
    fs.rmSync(TMP, { recursive: true, force: true });
  }
  process.exit(code);
})();
