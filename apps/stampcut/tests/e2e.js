// Browser gate of the committed pages, opened from disk (file://) in Chromium.
// For every case in cases.json with a `ui` block, the fixture goes in through
// the file picker, the controls are set the way a person would, PNG 받기 is
// pressed, and the downloaded file must be the expected PNG byte for byte: the
// same alpha mask the engine gives natively, the long side equal to
// round(mm x DPI / 25.4), pHYs equal to the DPI. Also: several files at once
// into one ZIP, a JPEG, the sample, a drag crop, the 90-degree buttons, a HEIC
// refused in words, the artifact viewer's save path, the engine in a Web
// Worker, zero network requests, no console errors.
//
//   node apps/stampcut/tests/e2e.js     (needs require('playwright'))
//   STAMPCUT_SHOTS=dir node ...          also writes screenshots
'use strict';
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const { pathToFileURL } = require('node:url');
const { chromium } = require('playwright');
const { decode, alpha } = require('./png.js');

const APP = path.join(__dirname, '..');
const FIX = path.join(__dirname, 'fixtures');
const EXP = path.join(__dirname, 'expected');
const cases = JSON.parse(fs.readFileSync(path.join(__dirname, 'cases.json'), 'utf8')).cases;
const SHOTS = process.env.STAMPCUT_SHOTS;

async function download(page, selector) {
  const [dl] = await Promise.all([page.waitForEvent('download'), page.click(selector)]);
  return { name: dl.suggestedFilename(), bytes: fs.readFileSync(await dl.path()) };
}

const ready = (page) => page.waitForFunction(() => {
  const S = window.stampcut.state;
  return S.cur >= 0 && S.files[S.cur].meta && !document.querySelector('#download').disabled;
}, null, { timeout: 20000 });

async function open(context, url, problems) {
  const page = await context.newPage();
  page.on('pageerror', (e) => problems.push('pageerror: ' + e.message));
  page.on('console', (m) => { if (m.type() === 'error' || m.type() === 'warning') problems.push(m.type() + ': ' + m.text()); });
  await page.goto(url);
  await page.evaluate(() => window.stampcut.engine.ready);
  return page;
}

async function applyUi(page, ui) {
  if (ui.ink) await page.click(`#ink-chips [data-ink="${ui.ink}"]`);
  if (ui.softness != null) await page.fill('#softness', String(ui.softness));
  if (ui.rotate != null) await page.fill('#tilt', String(ui.rotate));
  if (ui.recolor) await page.selectOption('#recolor', ui.recolor);
  if (ui.mode === 'native') await page.check('input[name=mode][value=native]');
  if (ui.mode === 'mm') await page.fill('#mm', String(ui.mm));
  if (ui.dpi) await page.selectOption('#dpi', String(ui.dpi));
}

function checkPng(name, bytes, c) {
  const want = fs.readFileSync(path.join(EXP, c.name + '.png'));
  const got = decode(bytes);
  const exp = decode(want);
  // the gate in words: alpha mask, pixel count for the millimetres, pHYs
  assert.deepEqual([got.width, got.height], [exp.width, exp.height], c.name + ': size');
  assert.ok(Buffer.from(alpha(got.rgba)).equals(Buffer.from(alpha(exp.rgba))), c.name + ': alpha mask differs from the engine');
  if (c.opts.size_mm) assert.equal(Math.max(got.width, got.height), Math.round((c.opts.size_mm * c.opts.dpi) / 25.4), c.name + ': long side');
  assert.equal(got.dpi.ppm, Math.round(c.opts.dpi / 0.0254), c.name + ': pHYs');
  assert.ok(Buffer.from(bytes).equals(want), c.name + ': bytes differ from expected/' + c.name + '.png');
  assert.match(name, /^[^/\\]+_투명_[\d.]+mm_\d+dpi\.png$/, c.name + ': file name ' + name);
}

async function run(browser, file, full) {
  const url = pathToFileURL(path.join(APP, 'dist', file)).href;
  const context = await browser.newContext({ acceptDownloads: true, locale: 'ko-KR', viewport: { width: 1100, height: 1400 } });
  const requests = [];
  const problems = [];
  context.on('request', (r) => { if (r.url() !== url && !/^(blob|data):/.test(r.url())) requests.push(r.url()); });
  const t0 = Date.now();
  let mode, n = 0;

  for (const c of cases.filter((x) => x.ui)) {
    const page = await open(context, url, problems);
    mode = await page.evaluate(() => window.stampcut.engine.mode);
    assert.equal(mode, 'worker', 'the engine runs in a Web Worker');
    await page.setInputFiles('#file', path.join(FIX, c.fixture));
    await ready(page);
    await applyUi(page, c.ui);
    await ready(page);
    const d = await download(page, '#download');
    checkPng(d.name, d.bytes, c);
    n++;
    if (SHOTS && c.name === 'square-red-24mm-300dpi') await page.screenshot({ path: path.join(SHOTS, file + '.png'), fullPage: true });
    await page.close();
    if (!full) break; // the artifact page: one case through the blob link is enough here
  }

  if (full) {
    const page = await open(context, url, problems);
    // several pictures at once, one shared size, one ZIP
    await page.setInputFiles('#file', ['seal-round-scan.png', 'sign-blue-scan.png', 'seal-square-photo.jpg'].map((f) => path.join(FIX, f)));
    await ready(page);
    assert.equal(await page.locator('#files .file').count(), 3);
    assert.ok(await page.isVisible('#download-all'));
    await page.fill('#mm', '18');
    await page.selectOption('#dpi', '300');
    const z = await download(page, '#download-all');
    assert.match(z.name, /\.zip$/);
    const entries = unzipStored(z.bytes);
    assert.equal(entries.length, 3);
    const round = entries.find((e) => e.name.startsWith('seal-round-scan_'));
    assert.equal(round.name, 'seal-round-scan_투명_18mm_300dpi.png');
    assert.ok(round.data.equals(fs.readFileSync(path.join(EXP, 'round-18mm-300dpi.png'))), 'ZIP member equals the expected PNG');
    for (const e of entries) {
      const p = decode(e.data);
      assert.equal(Math.max(p.width, p.height), 213, e.name);
      assert.equal(p.dpi.ppm, 11811, e.name);
    }
    // the JPEG photo: red ink found under the printed text
    await page.click('#files .file:nth-child(3)');
    await ready(page);
    assert.match(await page.textContent('#summary'), /빨간 인주/);

    // drag a crop on the original, then the 90-degree button
    await page.click('#files .file:nth-child(1)');
    await ready(page);
    const before = await page.evaluate(() => window.stampcut.state.files[0].meta.trim_box);
    const box = await page.locator('#src-canvas').boundingBox();
    await page.mouse.move(box.x + box.width * 0.05, box.y + box.height * 0.05);
    await page.mouse.down();
    await page.mouse.move(box.x + box.width * 0.6, box.y + box.height * 0.6, { steps: 5 });
    await page.mouse.up();
    await page.waitForFunction((b) => {
      const m = window.stampcut.state.files[0].meta;
      return window.stampcut.state.files[0].crop && m && m.width < 400 && JSON.stringify(m.trim_box) !== JSON.stringify(b);
    }, before);
    assert.ok(await page.isEnabled('#crop-clear'));
    await page.click('#crop-clear');
    await page.click('#rot-right');
    await page.waitForFunction(() => window.stampcut.state.files[0].quarter === 1);
    await ready(page);
    await page.click('#rot-left');

    // pick the ink colour on the picture
    await page.click('#pick-ink');
    assert.ok(await page.isVisible('#pick-note'));
    await page.locator('#src-canvas').scrollIntoViewIfNeeded();
    const box2 = await page.locator('#src-canvas').boundingBox();
    await page.mouse.click(box2.x + box2.width * 0.5, box2.y + box2.height * (40 + 130 - 5) / 340);
    await page.waitForFunction(() => window.stampcut.state.shared.ink === 'picked');
    assert.match(await page.evaluate(() => window.stampcut.state.shared.picked), /^#[0-9a-f]{6}$/);
    await ready(page);
    await page.close();

    // the sample, and words for what cannot be read
    const p2 = await open(context, url, problems);
    await p2.click('#sample');
    await ready(p2);
    assert.match(await p2.textContent('#final-info'), /22 × 22 mm/);
    const heic = path.join(require('node:os').tmpdir(), 'stampcut-photo.heic');
    fs.writeFileSync(heic, Buffer.concat([Buffer.from([0, 0, 0, 24]), Buffer.from('ftypheic'), Buffer.alloc(4), Buffer.from('mif1heic')]));
    await p2.setInputFiles('#file', heic);
    await p2.waitForFunction(() => /HEIC/.test(document.querySelector('#input-status').textContent));
    await p2.close();
  } else {
    // the artifact viewer: <a download> is blocked, claude.use('downloads') saves
    const viewer = await context.newPage();
    viewer.on('pageerror', (e) => problems.push('pageerror: ' + e.message));
    await viewer.addInitScript(() => {
      window.__saved = [];
      window.claude = {
        use: async (name) => name !== 'downloads' ? null : {
          save: async ({ filename, data }) => {
            window.__saved.push({ filename, bytes: Array.from(new Uint8Array(await data.arrayBuffer())) });
            return { status: 'saved' };
          },
        },
      };
    });
    await viewer.goto(url);
    await viewer.evaluate(() => window.stampcut.engine.ready);
    const c = cases.find((x) => x.name === 'round-18mm-300dpi');
    await viewer.setInputFiles('#file', path.join(FIX, c.fixture));
    await ready(viewer);
    await applyUi(viewer, c.ui);
    await ready(viewer);
    await viewer.click('#download');
    await viewer.waitForFunction(() => window.__saved.length === 1);
    const saved = await viewer.evaluate(() => window.__saved[0]);
    checkPng(saved.filename, Buffer.from(saved.bytes), c);
    n++;
  }

  await context.close();
  assert.deepEqual(problems, [], 'console errors');
  assert.deepEqual(requests, [], 'network requests');
  return { mode, n, ms: Date.now() - t0 };
}

// stored members only (the page's ZIP never compresses PNGs again)
function unzipStored(buf) {
  const out = [];
  let p = 0;
  while (buf.readUInt32LE(p) === 0x04034b50) {
    const method = buf.readUInt16LE(p + 8);
    const size = buf.readUInt32LE(p + 18);
    const nl = buf.readUInt16LE(p + 26), xl = buf.readUInt16LE(p + 28);
    assert.equal(method, 0);
    const name = buf.toString('utf8', p + 30, p + 30 + nl);
    const at = p + 30 + nl + xl;
    out.push({ name, data: buf.subarray(at, at + size) });
    p = at + size;
  }
  return out;
}

(async () => {
  // a UTF-8 locale, or Chromium saves Korean file names as "download"
  const browser = await chromium.launch({ env: { ...process.env, LANG: 'C.UTF-8', LC_ALL: 'C.UTF-8' } });
  try {
    for (const [file, full] of [['stampcut.html', true], ['stampcut.artifact.html', false]]) {
      const r = await run(browser, file, full);
      console.log(`e2e ${file}: ok (${r.n} case${r.n > 1 ? 's' : ''} byte for byte${full ? ', ZIP of 3, JPEG, crop, rotate, colour pick, sample, HEIC' : ', viewer save'}; engine in ${r.mode}, 0 network requests, ${r.ms} ms)`);
    }
  } finally {
    await browser.close();
  }
})().catch((e) => { console.error(e); process.exit(1); });
