// Browser test of both committed pages (verify-full), opened from disk in the
// preinstalled Chromium. Five generated originals (research/photofit/make_originals.py:
// a 12-megapixel phone JPEG turned by EXIF orientation 6 with GPS, a PNG and a WebP
// with GPS, a small JPEG, a wide JPEG) go through the file picker, then:
//
//   * every spec x every upload limit: each result has exactly the spec's pixels,
//     at most the limit (or says it cannot and used the lowest quality), the
//     highest quality that fits (quality + 1 was tried and was too big), the spec's
//     DPI, and no location or camera data when the engine reads it again;
//   * the phone photo comes out the right way up (red on top, blue at the bottom);
//   * dragging and zooming in the crop view change the result; turning in
//     "크기 그대로" swaps width and height; that mode shrinks until it fits;
//   * the single download and the ZIP of all are byte for byte what the page made;
//   * "화질 그대로": downloads lose the location, keep the orientation, and decode
//     to the same pixels as the originals (Pillow);
//   * zero network requests, no console errors, the engine runs in a Web Worker.
//
//   node apps/photofit/tests/e2e.js
'use strict';
const assert = require('node:assert/strict');
const fs = require('node:fs');
const os = require('node:os');
const path = require('node:path');
const { execFileSync } = require('node:child_process');
const { chromium } = require('playwright');

const ROOT = path.join(__dirname, '..', '..', '..');
const DIST = path.join(__dirname, '..', 'dist');
const TMP = fs.mkdtempSync(path.join(os.tmpdir(), 'photofit-e2e-'));
const ORIG = path.join(TMP, 'orig');
execFileSync('python3', ['-I', path.join(ROOT, 'research', 'photofit', 'make_originals.py'), ORIG], { stdio: 'pipe' });
const NAMES = ['phone_o6.jpg', 'scan.png', 'web.webp', 'small.jpg', 'wide.jpg'];
const MIME = { jpg: 'image/jpeg', png: 'image/png', webp: 'image/webp' };
const files = NAMES.map((n) => ({ name: n, mimeType: MIME[n.split('.').pop()], buffer: fs.readFileSync(path.join(ORIG, n)) }));

// the engine embedded in the page, in Node, to read results independently of the page
async function nodeEngine(html) {
  const b64 = /const PHOTOFIT_WASM_B64 = "([A-Za-z0-9+/=]*)";/.exec(html)[1];
  const glue = /<script id="glue">([\s\S]*?)<\/script>/.exec(html)[1];
  const g = new Function(glue + '\nreturn photofitGlue;')();
  const { instance } = await WebAssembly.instantiate(Buffer.from(b64, 'base64'), {});
  const raw = g(instance);
  return (op, bytes, opts) => raw(op, bytes || new Uint8Array(0), opts || {});
}

function unzip(z) {
  const dv = new DataView(z.buffer, z.byteOffset, z.byteLength);
  let e = z.length - 22;
  while (dv.getUint32(e, true) !== 0x06054b50) e--;
  const n = dv.getUint16(e + 10, true);
  let c = dv.getUint32(e + 16, true);
  const out = [];
  for (let i = 0; i < n; i++) {
    const size = dv.getUint32(c + 20, true);
    const nl = dv.getUint16(c + 28, true);
    const xl = dv.getUint16(c + 30, true);
    const cl = dv.getUint16(c + 32, true);
    const lho = dv.getUint32(c + 42, true);
    const name = new TextDecoder().decode(z.subarray(c + 46, c + 46 + nl));
    const start = lho + 30 + dv.getUint16(lho + 26, true) + dv.getUint16(lho + 28, true);
    out.push({ name, method: dv.getUint16(c + 10, true), data: z.subarray(start, start + size) });
    c += 46 + nl + xl + cl;
  }
  return out;
}

// Pillow decodes both files; equal pixels mean "화질 그대로" kept the picture
function samePixels(a, b) {
  const code = 'import sys\nfrom PIL import Image\nA=Image.open(sys.argv[1]); B=Image.open(sys.argv[2])\n' +
    'print("same" if A.size==B.size and A.mode==B.mode and A.tobytes()==B.tobytes() else "differ")';
  return execFileSync('python3', ['-I', '-c', code, a, b]).toString().trim() === 'same';
}

let checks = 0;
const ok = (c, msg) => { assert.ok(c, msg); checks++; };

async function run(browser, file) {
  const html = fs.readFileSync(path.join(DIST, file), 'utf8');
  const call = await nodeEngine(html);
  const page = await browser.newPage({ viewport: { width: 1100, height: 1300 } });
  const net = [];
  const errors = [];
  page.on('request', (r) => { if (!/^(file|blob|data):/.test(r.url())) net.push(r.url()); });
  page.on('console', (m) => { if (m.type() === 'error') errors.push(m.text()); });
  page.on('pageerror', (e) => errors.push(e.message));
  await page.goto('file://' + path.join(DIST, file));
  await page.waitForFunction(() => document.body.dataset.engine, null, { timeout: 15000 });
  ok(await page.evaluate(() => document.body.dataset.engine) === 'worker', 'engine in a Web Worker');

  await page.setInputFiles('#file', files);
  await page.waitForFunction((n) => window.photofit.S.photos.length === n, NAMES.length, { timeout: 60000 });
  const loaded = await page.evaluate(() => window.photofit.S.photos.map((p) => ({ name: p.name, err: p.error || null, gps: p.summary.gps, W: p.W, H: p.H })));
  for (const p of loaded) ok(!p.err, p.name + ': ' + p.err);
  ok(loaded[0].W === 3024 && loaded[0].H === 4032, 'phone photo upright after EXIF orientation 6: ' + loaded[0].W + 'x' + loaded[0].H);
  ok(loaded.filter((p) => p.gps).map((p) => p.name).join() === 'phone_o6.jpg,scan.png,web.webp', 'location found in the three phone-like files');

  const results = async () => {
    await page.evaluate(() => window.photofit.allDone());
    return page.evaluate(() => window.photofit.S.photos.map((p) => ({
      name: p.name, w: p.res.w, h: p.res.h, q: p.res.q, fits: p.res.fits, tries: p.res.tries, rounds: p.res.rounds,
      err: p.res.error || null, data: p.res.data ? Array.from(p.res.data) : null,
    })));
  };
  const setSpec = async (id, kb) => {
    await page.check(`input[name="spec"][value="${id}"]`);
    if (kb != null) await page.fill('#kb', String(kb));
  };

  // ------------------------------------------------ every spec x every limit
  const specs = call('specs', null, {}).meta.specs;
  let fits = 0;
  let cannot = 0;
  const t0 = Date.now();
  for (const id of ['passport', 'half', 'usvisa', 'card']) {
    const t = specs.find((s) => s.id === id);
    for (const kb of [30, 60, 100, 200]) {
      await setSpec(id, kb);
      const rs = await results();
      for (const r of rs) {
        const tag = `${file} ${id} ${kb}KB ${r.name}`;
        ok(!r.err, tag + ': ' + r.err);
        const bytes = Uint8Array.from(r.data);
        ok(r.w === t.w && r.h === t.h, tag + ' size');
        const info = call('inspect', bytes, {}).meta.summary;
        ok(info.format === 'jpeg' && info.width === t.w && info.height === t.h, tag + ' engine reads the size');
        ok(info.dpi === t.dpi, tag + ' dpi ' + info.dpi);
        ok(!info.gps && !info.exif && !info.xmp && info.meta_bytes === 0, tag + ' nothing but the picture');
        if (r.fits) {
          fits++;
          ok(bytes.length <= kb * 1000, tag + ' ' + bytes.length + ' bytes');
          if (r.q < 95) {
            const next = r.tries.find((x) => x[0] === r.q + 1);
            ok(next && next[1] > kb * 1000, tag + ' q' + r.q + ' is the highest that fits ' + JSON.stringify(r.tries));
          }
        } else {
          cannot++;
          ok(r.tries.some((x) => x[0] === 5) && bytes.length > kb * 1000, tag + ' says it cannot only after the lowest quality');
        }
        ok(r.tries.length <= 8, tag + ' encodes');
      }
    }
  }
  const matrixMs = Date.now() - t0;

  // ------------------------------------------------ a limit no quality can meet
  await page.check('input[name="spec"][value="custom"]');
  await page.selectOption('#cunit', 'px');
  await page.fill('#cw', '3000');
  await page.fill('#ch', '4000');
  await page.fill('#kb', '10');
  let rs = await results();
  ok(!rs[0].fits && rs[0].w === 3000 && rs[0].tries.some((x) => x[0] === 5), 'a 12 MP picture cannot be 10 KB: ' + JSON.stringify(rs[0].tries));
  await page.click('.photo:nth-child(1) .pick');
  ok((await page.textContent('#fit-status')).includes('용량 상한을 늘리거나'), 'the page says what to do');
  ok(await page.isEnabled('#save'), 'the closest result can still be saved');

  // ------------------------------------------------ right way up
  await setSpec('passport', 200);
  rs = await results();
  const updown = await page.evaluate(async (arr) => {
    const bmp = await createImageBitmap(new Blob([Uint8Array.from(arr)], { type: 'image/jpeg' }));
    const c = new OffscreenCanvas(bmp.width, bmp.height);
    const g = c.getContext('2d');
    g.drawImage(bmp, 0, 0);
    const px = (x, y) => Array.from(g.getImageData(x, y, 1, 1).data);
    return { top: px(bmp.width >> 1, 4), bottom: px(bmp.width >> 1, bmp.height - 4) };
  }, rs[0].data);
  ok(updown.top[0] > updown.top[2] + 80 && updown.bottom[2] > updown.bottom[0] + 80, 'phone photo red on top, blue at the bottom: ' + JSON.stringify(updown));

  // ------------------------------------------------ crop view: drag, zoom
  const before = rs[0].data.length;
  await page.locator('#stage').scrollIntoViewIfNeeded();
  const box = await page.locator('#stage').boundingBox();
  await page.mouse.move(box.x + box.width / 2, box.y + box.height / 2);
  await page.mouse.down();
  await page.mouse.move(box.x + box.width / 2, box.y + box.height / 2 + 60, { steps: 5 });
  await page.mouse.up();
  await page.mouse.move(box.x + box.width / 2, box.y + box.height / 2);
  await page.mouse.wheel(0, -400);
  rs = await results();
  const st = await page.evaluate(() => window.photofit.S.photos[0].st);
  ok(st.zoom > 1.5 && st.uy < 0.5, 'drag up-down and wheel moved and zoomed: ' + JSON.stringify(st));
  ok(rs[0].data.length !== before && rs[0].w === 413, 'the result follows the crop');
  await page.click('#reset');

  // ------------------------------------------------ single download, ZIP of all
  rs = await results();
  let [dl] = await Promise.all([page.waitForEvent('download'), page.click('#save')]);
  let got = fs.readFileSync(await dl.path());
  ok(dl.suggestedFilename() === 'phone_o6_여권_413x531.jpg', 'file name ' + dl.suggestedFilename());
  ok(Buffer.from(rs[0].data).equals(got), 'download is the result byte for byte');
  [dl] = await Promise.all([page.waitForEvent('download'), page.click('#saveall')]);
  ok(dl.suggestedFilename() === '증명사진_여권_5장.zip', 'zip name ' + dl.suggestedFilename());
  const z = unzip(new Uint8Array(fs.readFileSync(await dl.path())));
  ok(z.length === 5 && z.every((e, i) => e.method === 0 && Buffer.from(rs[i].data).equals(Buffer.from(e.data))), 'zip holds every result');
  ok(z.map((e) => e.name).join() === 'phone_o6_여권_413x531.jpg,scan_여권_413x531.jpg,web_여권_413x531.jpg,small_여권_413x531.jpg,wide_여권_413x531.jpg', 'zip names');

  // ------------------------------------------------ 크기 그대로: shrink to fit, turn
  await setSpec('original', 300);
  rs = await results();
  for (const r of rs) {
    ok(r.fits && r.data.length <= 300000 && r.q >= 60, `original ${r.name}: ${r.w}x${r.h} q${r.q} ${r.data.length}`);
  }
  ok(rs[0].w < rs[0].h && Math.abs(rs[0].w / rs[0].h - 0.75) < 0.01 && rs[0].rounds > 1, 'phone photo shrunk, upright: ' + rs[0].w + 'x' + rs[0].h);
  await page.click('.photo:nth-child(5) .pick');
  await page.click('#rotr');
  rs = await results();
  ok(rs[4].w < rs[4].h, 'turned wide photo is tall: ' + rs[4].w + 'x' + rs[4].h);

  // ------------------------------------------------ 화질 그대로 위치정보만 지우기
  await page.click('#tab-clean');
  await page.waitForFunction(() => document.querySelectorAll('#clean-list .row').length === 5);
  const rows = await page.locator('#clean-list .row').allTextContents();
  ok(rows.filter((r) => r.includes('위치정보 지움')).length === 3 && rows.every((r) => r.includes('바이트 단위로 같아요')), 'clean rows: ' + rows.join(' | '));
  for (const [i, n] of NAMES.entries()) {
    [dl] = await Promise.all([page.waitForEvent('download'), page.locator('#clean-list .row').nth(i).locator('button').click()]);
    const out = path.join(TMP, 'clean-' + n);
    fs.copyFileSync(await dl.path(), out);
    const s = call('inspect', new Uint8Array(fs.readFileSync(out)), {}).meta.summary;
    ok(!s.gps, n + ' location gone');
    if (n === 'phone_o6.jpg') ok(s.orientation === 6 && s.exif, 'orientation and camera data kept');
    ok(samePixels(path.join(ORIG, n), out), n + ' decodes to the same pixels (Pillow)');
  }
  await page.check('input[name="cmode"][value="all"]');
  [dl] = await Promise.all([page.waitForEvent('download'), page.click('#cleanall')]);
  const cz = unzip(new Uint8Array(fs.readFileSync(await dl.path())));
  ok(cz.length === 5 && cz[0].name === 'phone_o6_정보삭제.jpg' && cz[1].name === 'scan_정보삭제.png', 'clean zip names ' + cz.map((e) => e.name));
  const s0 = call('inspect', cz[0].data, {}).meta.summary;
  ok(!s0.gps && s0.orientation === 6 && !s0.xmp && s0.meta_bytes < 64, 'all mode keeps only the orientation: ' + JSON.stringify(s0));

  ok(net.length === 0, 'network requests: ' + net.join(', '));
  ok(errors.length === 0, 'console errors: ' + errors.join(' | '));
  await page.close();
  return { fits, cannot, matrixMs };
}

// The artifact viewer blocks <a download>; the page saves through claude.use('downloads').
async function viewerSave(browser) {
  const page = await browser.newPage();
  await page.addInitScript(() => {
    window.__saved = [];
    window.__decline = false;
    window.claude = {
      use: async (name) => name !== 'downloads' ? null : {
        save: async ({ filename, data }) => {
          if (window.__decline) throw { code: 'declined', message: 'no' };
          window.__saved.push({ filename, bytes: Array.from(new Uint8Array(await data.arrayBuffer())) });
          return { status: 'saved' };
        },
      },
    };
  });
  await page.goto('file://' + path.join(DIST, 'photofit.artifact.html'));
  await page.waitForFunction(() => document.body.dataset.engine);
  await page.setInputFiles('#file', [files[3]]);
  await page.evaluate(() => window.photofit.allDone());
  await page.click('#save');
  await page.waitForFunction(() => window.__saved.length === 1);
  const saved = await page.evaluate(() => window.__saved[0]);
  const made = await page.evaluate(() => Array.from(window.photofit.S.photos[0].res.data));
  ok(saved.filename === 'small_여권_413x531.jpg' && Buffer.from(saved.bytes).equals(Buffer.from(made)), 'viewer save ' + saved.filename);
  await page.evaluate(() => { window.__decline = true; });
  await page.click('#save');
  await page.waitForFunction(() => document.querySelector('#fit-status').textContent === '저장을 취소했어요.');
  checks++;
  await page.close();
}

(async () => {
  // Chromium falls back to the name "download" for a Korean file name when the
  // process locale is not UTF-8 (a bare container's C locale)
  const browser = await chromium.launch({ env: { ...process.env, LANG: 'C.UTF-8', LC_ALL: 'C.UTF-8' } });
  try {
    for (const file of ['photofit.html', 'photofit.artifact.html']) {
      const r = await run(browser, file);
      console.log(`e2e ${file}: 4 specs x 4 limits x 5 photos in ${r.matrixMs} ms (${r.fits} fit, ${r.cannot} cannot at the lowest quality)`);
    }
    await viewerSave(browser);
    console.log('e2e photofit.artifact.html: saves through the viewer\'s downloads capability, decline reported');
    console.log(`e2e ok: ${checks} checks`);
  } catch (e) {
    console.log('FAIL ' + (e.stack || e));
    process.exitCode = 1;
  } finally {
    await browser.close();
    fs.rmSync(TMP, { recursive: true, force: true });
  }
})();
