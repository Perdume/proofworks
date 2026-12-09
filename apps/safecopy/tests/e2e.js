// Browser test of the committed pages, opened from disk (file://) in Chromium,
// with LANG=C.UTF-8 (the renderer stalls without a locale).
//
// Make a copy: the P32-shaped synthetic resident card photo (EXIF thumbnail,
// GPS, camera) through the file picker; four corners dragged onto the card;
// the resident-card template; a watermark from the recipient, purpose and
// date; downloads as JPEG, PNG, PDF and password PDF, each checked in the
// page before saving and then by research/safecopy/oracle.py (Pillow, pypdf):
// no APP1, thumbnail or GPS, covered boxes flat (std <= 1.0), one image and
// no text in the PDF, the locked PDF opens only with its password. A copy
// whose check fails is not saved. EXIF orientation 6 is shown upright; HEIC
// gets the advice.
// Inspect: the P32 trap photos (semi-transparent, mosaic, blur marked by the
// user, a thumbnail from before the cover, bytes after IEND) each raise their
// alarm and the opaque one passes; the 9 P33 trap PDFs raise P33's kinds and
// the 5 correct ones pass; "1234567" never appears in the page text and no
// picture element ever shows a thumbnail. The fix button carries a trap into
// a new copy that passes.
// Both pages: CSP present on the standalone page, zero network requests, no
// console errors; the artifact page saves through the downloads capability.
//
//   node apps/safecopy/tests/e2e.js     (needs require('playwright'), python3 with Pillow, pypdf, cryptography)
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
const DATA = path.join(ROOT, 'crates', 'safecopy', 'tests', 'data');
const PHOTO = (f) => path.join(DATA, 'photo', f);
const PDF = (f) => path.join(DATA, 'pdf', f);
const ORACLE = path.join(ROOT, 'research', 'safecopy', 'oracle.py');
const SHOTS = process.env.SAFECOPY_SHOTS; // directory for screenshots, optional
const TMP = fs.mkdtempSync(path.join(os.tmpdir(), 'safecopy-e2e-'));
const PASSWORD = '열려라-참깨 2026';
const SECRET = '1234567';

function rows(file) {
  return fs.readFileSync(file, 'utf8').split('\n').filter((l) => l && !l.startsWith('#')).map((l) => l.split('\t'));
}
const PHOTOS = rows(PHOTO('photos.tsv'));
const QUAD = PHOTOS.find((r) => r[0] === 'quad').slice(1, 5).map((p) => p.split(',').map(Number));
const TRAPS = PHOTOS.filter((r) => /^(trap|ok)-/.test(r[0])).map((r) => ({ file: r[0], box: r.slice(1, 5).map(Number), alarm: r[5] }));
const VERDICTS = rows(PDF('verdicts.tsv')).map((r) => ({ file: r[0] + '.pdf', trap: r[1] === 'trap', kinds: r[2] === '-' ? [] : r[2].split(';') }));

function oracle(args) {
  try {
    return execFileSync('python3', ['-I', ORACLE, '--tsv', PHOTO('photos.tsv'), ...args], { encoding: 'utf8', stdio: ['ignore', 'pipe', 'pipe'] });
  } catch (e) {
    throw new Error('oracle: ' + (e.stdout || '') + (e.stderr || ''));
  }
}

async function open(browser, file, init) {
  const context = await browser.newContext({ acceptDownloads: true, viewport: { width: 1100, height: 1300 } });
  if (init) await context.addInitScript(init);
  const page = await context.newPage();
  const url = pathToFileURL(path.join(APP, 'dist', file)).href;
  const net = [];
  const errors = [];
  page.on('request', (r) => {
    const u = r.url();
    if (u !== url && !u.startsWith('data:') && !u.startsWith('blob:')) net.push(u);
  });
  page.on('console', (m) => { if (m.type() === 'error') errors.push(m.text()); });
  page.on('pageerror', (e) => errors.push(String(e)));
  await page.goto(url);
  await page.waitForFunction(() => document.body.dataset.engine, null, { timeout: 15000 });
  assert.equal(await page.evaluate(() => document.body.dataset.engine), 'worker');
  return { context, page, net, errors };
}

async function noSecret(page, where) {
  const t = await page.evaluate(() => document.body.innerText);
  assert.ok(!t.includes(SECRET), `${where}: the hidden digits are on the screen`);
  assert.equal(await page.locator('img').count(), 0, `${where}: a picture element appeared`);
}

// drag the corner handles onto the card's corners in the photo (photo pixels)
async function dragCorners(page, quad, w, h) {
  await page.evaluate(() => document.querySelector('#q-stage').scrollIntoView({ block: 'center' }));
  const vp = page.viewportSize();
  const sb = await page.locator('#q-svg').boundingBox();
  assert.ok(sb.y >= 0 && sb.y + sb.height <= vp.height, 'the corner editor does not fit the viewport');
  for (let i = 0; i < 4; i++) {
    const svgBox = await page.locator('#q-svg').boundingBox();
    const hb = await page.locator(`#q-svg circle[data-i="${i}"]`).boundingBox();
    await page.mouse.move(hb.x + hb.width / 2, hb.y + hb.height / 2);
    await page.mouse.down();
    const tx = svgBox.x + quad[i][0] / w * svgBox.width, ty = svgBox.y + quad[i][1] / h * svgBox.height;
    await page.mouse.move(tx, ty, { steps: 6 });
    await page.mouse.up();
  }
  // every handle ended where it was dropped (view pixels; the view is the photo scaled)
  const vb = await page.$eval('#q-svg', (e) => [e.viewBox.baseVal.width, e.viewBox.baseVal.height]);
  const got = await page.$$eval('#q-svg circle', (c) => c.map((x) => [+x.getAttribute('cx'), +x.getAttribute('cy')]));
  got.forEach(([x, y], i) => {
    const err = Math.hypot(x / vb[0] * w - quad[i][0], y / vb[1] * h - quad[i][1]);
    assert.ok(err < 3, `corner ${i} is ${err.toFixed(1)} photo pixels off`);
  });
}

async function download(page, kind) {
  const [dl] = await Promise.all([
    page.waitForEvent('download', { timeout: 60000 }),
    page.click(`[data-out="${kind}"]`),
  ]);
  const p = path.join(TMP, `${kind}-${dl.suggestedFilename()}`);
  await dl.saveAs(p);
  await page.waitForFunction(() => document.querySelector('#check').dataset.ok === 'true');
  const ids = await page.$$eval('#check-list li', (l) => l.map((x) => x.dataset.id + (x.className === 'no' ? '!' : '')));
  return { name: dl.suggestedFilename(), path: p, ids };
}

async function makeFlow(browser) {
  const { context, page, net, errors } = await open(browser, 'safecopy.html');
  const csp = await page.evaluate(() => (document.querySelector('meta[http-equiv="Content-Security-Policy"]') || {}).content || '');
  assert.match(csp, /default-src 'none'/);
  assert.doesNotMatch(csp, /connect-src(?! 'none')/);

  // HEIC: advice, no editor
  await page.setInputFiles('#file', path.join(ROOT, 'crates', 'jpegmeta', 'tests', 'data', 'fixtures', 'iphone.heic'));
  await page.waitForSelector('#heic-note:not([hidden])');
  assert.equal(await page.isHidden('#step-corners'), true);

  // EXIF orientation 6 is shown upright
  await page.setInputFiles('#file', PHOTO('card-photo-rot6.jpg'));
  await page.waitForSelector('#step-corners:not([hidden])');
  await page.waitForFunction(() => document.querySelector('#q-canvas').dataset.w === '1024');
  assert.equal(await page.evaluate(() => document.querySelector('#q-canvas').dataset.h), '720');
  assert.match(await page.textContent('#in-note'), /바로 세웠어요/);

  await page.setInputFiles('#file', PHOTO('card-photo.jpg'));
  await page.waitForFunction(() => /card-photo\.jpg/.test(document.querySelector('#in-note').textContent));
  assert.match(await page.textContent('#in-note'), /위치정보·미리보기\(썸네일\)·촬영 정보/);
  await dragCorners(page, QUAD, 1024, 720);
  await page.fill('#wm-to', '○○은행');
  await page.fill('#wm-use', '계좌 개설용');
  await page.fill('#wm-date', '2026.12.09');
  assert.equal(await page.inputValue('#wm-text'), '○○은행 계좌 개설용 · 2026.12.09 · 다른 용도 사용 금지');
  assert.equal(await page.inputValue('#fname'), '신분증 사본_○○은행_20261209');
  assert.deepEqual(await page.$$eval('#box-list li', (l) => l.map((x) => x.firstChild.textContent)), ['주민번호 뒷자리', '주소']);
  if (SHOTS) await page.screenshot({ path: path.join(SHOTS, 'make.png'), fullPage: true });

  const jpeg = await download(page, 'jpeg');
  assert.equal(jpeg.name, '신분증 사본_○○은행_20261209.jpg');
  assert.deepEqual(jpeg.ids, ['format', 'metadata', 'gps', 'thumbnail', 'trailer', 'box', 'box']);
  const png = await download(page, 'png');
  assert.equal(png.name.endsWith('.png'), true);
  const pdf = await download(page, 'pdf');
  assert.deepEqual(pdf.ids, ['pdf-open', 'pdf-pages', 'pdf-text', 'pdf-info', 'pdf-image', 'format', 'metadata', 'gps', 'thumbnail', 'trailer', 'box', 'box']);
  // password PDF: two fields must agree
  await page.fill('#pw1', PASSWORD);
  await page.fill('#pw2', PASSWORD + '!');
  await page.click('[data-out="lock"]');
  assert.match(await page.textContent('#out-status'), /같지 않아요/);
  await page.fill('#pw2', PASSWORD);
  const locked = await download(page, 'lock');
  assert.equal(locked.ids[0], 'lock');
  assert.match(await page.textContent('#out-status'), /다른 길/);
  const out = oracle(['--jpeg', jpeg.path, '--png', png.path, '--pdf', pdf.path, '--locked', locked.path, '--password', PASSWORD]);
  assert.match(out, /oracle: ok/);
  console.log(out.trim().split('\n').map((l) => '  ' + l.trim()).join('\n'));
  if (SHOTS) {
    await page.screenshot({ path: path.join(SHOTS, 'saved.png'), fullPage: true });
    fs.copyFileSync(jpeg.path, path.join(SHOTS, 'copy.jpg')); // research/safecopy/figure.py draws the README picture from it
  }

  // a copy that fails its check is not saved: an encoder that appends bytes after EOI
  await page.evaluate(() => {
    const orig = HTMLCanvasElement.prototype.toBlob;
    window.__restore = () => { HTMLCanvasElement.prototype.toBlob = orig; };
    HTMLCanvasElement.prototype.toBlob = function (cb, type, q) {
      return orig.call(this, (b) => cb(type === 'image/jpeg' && b ? new Blob([b, 'ORIGINAL PICTURE']) : b), type, q);
    };
  });
  let saved = false;
  const onDl = () => { saved = true; };
  page.on('download', onDl);
  await page.click('[data-out="jpeg"]');
  await page.waitForFunction(() => document.querySelector('#check').dataset.ok === 'false', null, { timeout: 30000 });
  await page.waitForTimeout(1500);
  page.off('download', onDl);
  assert.equal(saved, false, 'a copy that failed its check was saved');
  assert.deepEqual(await page.$$eval('#check-list li.no', (l) => l.map((x) => x.dataset.id)), ['trailer']);
  await page.evaluate(() => window.__restore());

  // passport: 125 x 88 mm, three covers including the MRZ
  await page.check('input[name=kind][value=passport]');
  assert.deepEqual(await page.$$eval('#box-list li', (l) => l.map((x) => x.firstChild.textContent)), ['여권번호', '생년월일', '기계판독 영역(MRZ) 두 줄']);
  assert.match(await page.textContent('#q-size'), /125 × 88 mm/);
  await page.check('input[name=kind][value=rrc]');

  assert.deepEqual(net, [], 'network requests');
  assert.deepEqual(errors, [], 'console errors');
  await context.close();
  console.log('make: 4 downloads (JPEG, PNG, PDF, password PDF) checked in the page and by the oracle; failed check blocks saving; HEIC advice; EXIF orientation');
}

async function inspectFlow(browser) {
  const { context, page, net, errors } = await open(browser, 'safecopy.html');
  await page.click('#tab-inspect');
  let n = 0;
  for (const t of TRAPS) {
    await page.evaluate(() => { document.querySelector('#i-verdict').dataset.ok = ''; });
    await page.setInputFiles('#ifile', PHOTO(t.file));
    await page.waitForFunction(() => document.querySelector('#i-verdict').dataset.ok, null, { timeout: 30000 });
    if (t.alarm === 'blurred') {
      // blur has no sharp sides, so find_boxes may miss it or find pieces: the user marks the box,
      // and the marked box gets its own verdict
      const before = await page.locator('#i-list li[data-kind="blurred"]').count();
      const c = await page.evaluate(() => [document.querySelector('#i-canvas').width, document.querySelector('#i-canvas').height]);
      const b = await page.locator('#i-svg').boundingBox();
      const [x, y, w, h] = t.box;
      await page.mouse.move(b.x + x / c[0] * b.width + 1, b.y + y / c[1] * b.height + 1);
      await page.mouse.down();
      await page.mouse.move(b.x + (x + w) / c[0] * b.width - 1, b.y + (y + h) / c[1] * b.height - 1, { steps: 5 });
      await page.mouse.up();
      await page.waitForFunction((n) => document.querySelectorAll('#i-list li[data-kind="blurred"]').length === n + 1, before, { timeout: 30000 });
      assert.equal(await page.locator('#i-svg rect.bad[data-kind="blurred"]').count(), before + 1);
    }
    const kinds = await page.$$eval('#i-list li', (l) => l.filter((x) => x.dataset.tier !== 'info').map((x) => x.dataset.kind));
    const ok = await page.evaluate(() => document.querySelector('#i-verdict').dataset.ok === 'true');
    if (t.alarm === 'none') {
      assert.equal(ok, true, `${t.file}: ${kinds}`);
      assert.ok(await page.locator('#i-svg rect.ok').count() >= 1, `${t.file}: the opaque box is not shown as safe`);
    } else {
      assert.equal(ok, false, `${t.file}`);
      assert.ok(kinds.includes(t.alarm), `${t.file}: ${kinds} lacks ${t.alarm}`);
    }
    await noSecret(page, t.file);
    if (SHOTS) await page.screenshot({ path: path.join(SHOTS, `inspect-${t.file}.png`), fullPage: true });
    n++;
  }
  console.log(`inspect photos: ${n} P32 files, each trap with its alarm, the opaque one passes`);

  let traps = 0, oks = 0;
  for (const v of VERDICTS) {
    await page.evaluate(() => { document.querySelector('#i-verdict').dataset.ok = ''; });
    await page.setInputFiles('#ifile', PDF(v.file));
    await page.waitForFunction(() => document.querySelector('#i-verdict').dataset.ok, null, { timeout: 30000 });
    const ok = await page.evaluate(() => document.querySelector('#i-verdict').dataset.ok === 'true');
    const kinds = [...new Set(await page.$$eval('#i-list li', (l) => l.filter((x) => x.dataset.tier !== 'info').map((x) => x.dataset.kind)))].sort();
    assert.equal(ok, !v.trap, `${v.file}: ${kinds}`);
    assert.deepEqual(kinds, v.kinds, v.file);
    if (v.trap) {
      assert.equal(await page.isVisible('#i-advice'), true);
      assert.ok(await page.locator('#i-pages rect.f').count() + (v.kinds.includes('old-revision') ? 1 : 0) >= 1, `${v.file}: no red outline`);
      traps++;
    } else oks++;
    await noSecret(page, v.file);
    const t = await page.evaluate(() => document.body.innerText);
    assert.ok(!t.includes('GILDONG') && !t.includes('HONG'), `${v.file}: hidden text on the screen`);
    if (SHOTS && /libreoffice|incremental/.test(v.file)) await page.screenshot({ path: path.join(SHOTS, `inspect-${v.file}.png`), fullPage: true });
  }
  assert.equal(traps, 9);
  assert.equal(oks, 5);
  const lo = PDF('trap-libreoffice-shape.pdf');
  await page.setInputFiles('#ifile', lo);
  await page.waitForSelector('#i-list li[data-kind="covered-text"]');
  assert.match(await page.textContent('#i-list'), /글자 12개.*주민등록번호 모양/);
  console.log(`inspect PDFs: ${traps} P33 traps with P33's kinds, ${oks} correct files pass, never the hidden text`);

  // the fix button: a mosaic trap becomes a new copy with an opaque cover
  await page.setInputFiles('#ifile', PHOTO('trap-mosaic-12.jpg'));
  await page.waitForSelector('#i-fix:not([hidden])');
  await page.click('#i-fix');
  await page.waitForSelector('#make:not([hidden]) #step-out:not([hidden])');
  await page.waitForFunction(() => document.querySelectorAll('#box-list li').length === 1);
  const fixed = await download(page, 'jpeg');
  assert.deepEqual(fixed.ids, ['format', 'metadata', 'gps', 'thumbnail', 'trailer', 'box']);
  console.log('fix: the mosaic box became an opaque cover in a copy that passes its check');

  assert.deepEqual(net, [], 'network requests');
  assert.deepEqual(errors, [], 'console errors');
  await context.close();
}

async function artifactPage(browser) {
  // the viewer's downloads capability, as the artifact runtime provides it
  const init = () => {
    window.__saved = [];
    window.claude = { use: (cap) => cap === 'downloads' ? { save: async ({ filename, data }) => { window.__saved.push({ filename, size: data.size, type: data.type }); } } : null };
  };
  const { context, page, net, errors } = await open(browser, 'safecopy.artifact.html', init);
  assert.equal(await page.locator('meta[http-equiv="Content-Security-Policy"]').count(), 0);
  await page.setInputFiles('#file', PHOTO('card-photo.jpg'));
  await page.waitForSelector('#step-out:not([hidden])');
  await page.click('[data-out="pdf"]');
  await page.waitForFunction(() => window.__saved.length === 1, null, { timeout: 60000 });
  const s = await page.evaluate(() => window.__saved[0]);
  assert.equal(s.type, 'application/pdf');
  assert.ok(s.filename.endsWith('.pdf') && s.size > 10000, JSON.stringify(s));
  assert.equal(await page.evaluate(() => document.querySelector('#check').dataset.ok), 'true');
  assert.deepEqual(net, []);
  assert.deepEqual(errors, []);
  await context.close();
  console.log('artifact page: saved through the downloads capability after its check');
}

async function cspBlocks(browser) {
  // the standalone page's CSP refuses a request before it reaches the network
  const { context, page, net } = await open(browser, 'safecopy.html');
  const r = await page.evaluate(() => fetch('https://example.com/').then(() => 'sent', () => 'refused'));
  assert.equal(r, 'refused');
  assert.deepEqual(net, [], 'CSP let a request out');
  await context.close();
}

(async () => {
  const t0 = Date.now();
  const browser = await chromium.launch({ env: { ...process.env, LANG: 'C.UTF-8' } });
  try {
    await makeFlow(browser);
    await inspectFlow(browser);
    await artifactPage(browser);
    await cspBlocks(browser);
  } finally {
    await browser.close();
  }
  fs.rmSync(TMP, { recursive: true, force: true });
  console.log(`e2e ok: zero network requests, no console errors (${((Date.now() - t0) / 1000).toFixed(1)} s)`);
})().catch((e) => {
  console.error(e);
  process.exit(1);
});
