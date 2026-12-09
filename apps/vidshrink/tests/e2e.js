// Browser test of the committed pages, opened from disk (file://) in Chromium,
// on phone-sized videos made by research/vidshrink/make_fixtures.sh (1080p 30 s
// H.264 + AAC, a portrait video with a rotation tag, a QuickTime video with
// uneven frame times, a video without sound) and the small committed clips.
//
// Every result is downloaded through the page and judged by
// research/vidshrink/oracle.py with ffprobe and ffmpeg: H.264, the sound's
// packets byte for byte (MD5 each), the length within one frame, every frame
// decoded, the rotation kept, at most the size asked for, no decode error.
// Also: WebCodecs is on in a file:// page (secure context), HEVC is refused
// with the iPhone setting named, a goal the original already meets and one
// that is too small say so, sound removal, cancelling, the engine in the page
// where workers are not allowed (the read-on-miss path), the artifact page
// through the viewer's downloads capability, zero network requests and no
// console errors throughout.
//
//   node apps/vidshrink/tests/e2e.js [WORKDIR]   (default target/vidshrink-work; needs
//                                                 require('playwright'), ffmpeg, ffprobe)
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
const WORK = path.resolve(process.argv[2] || path.join(ROOT, 'target', 'vidshrink-work'));
const ORACLE = path.join(ROOT, 'research', 'vidshrink', 'oracle.py');
const TMP = fs.mkdtempSync(path.join(os.tmpdir(), 'vidshrink-e2e-'));
const MB = 1000000;

function bigFixtures() {
  const want = ['big-1080.mp4', 'big-portrait.mp4', 'big-vfr.mov', 'big-silent.mp4'];
  if (!want.every((f) => fs.existsSync(path.join(WORK, f)))) {
    execFileSync(path.join(ROOT, 'research', 'vidshrink', 'make_fixtures.sh'), ['big', WORK], { stdio: 'inherit' });
  }
  return Object.fromEntries(want.map((f) => [f, path.join(WORK, f)]));
}

function oracle(orig, res, opts = {}) {
  const args = ['-I', ORACLE, '--result', orig, res];
  if (opts.limit) args.push('--limit', String(opts.limit));
  if (opts.mute) args.push('--mute');
  try {
    return JSON.parse(execFileSync('python3', args, { encoding: 'utf8' }).trim().split('\n').pop());
  } catch (e) {
    throw new Error('oracle: ' + (e.stdout || '') + (e.stderr || ''));
  }
}

const problems = [];
const requests = [];
function watch(page) {
  page.on('request', (r) => { if (!/^(file|data|blob):/.test(r.url())) requests.push(r.url()); });
  page.on('console', (m) => { if (m.type() === 'error') problems.push('console: ' + m.text()); });
  page.on('pageerror', (e) => problems.push('pageerror: ' + e.message));
  return page;
}

async function open(context, file, init) {
  const page = watch(await context.newPage());
  if (init) await page.addInitScript(init);
  await page.goto(pathToFileURL(path.join(APP, 'dist', file)).href);
  await page.evaluate(() => window.vidshrink.engine.ready);
  return page;
}

async function add(page, files) {
  await page.setInputFiles('#file', files);
  await page.waitForFunction((n) => {
    const it = window.vidshrink.S.items;
    return it.length >= n && it.every((i) => i.state !== 'reading' && (i.plan || i.state === 'bad'));
  }, files.length);
}

async function target(page, mb) {
  const preset = ['10', '20', '25', '50', '100'].includes(String(mb));
  await page.selectOption('#target', preset ? String(mb) : 'custom');
  if (!preset) {
    await page.fill('#target-custom', String(mb));
    await page.dispatchEvent('#target-custom', 'input');
  }
  await page.waitForTimeout(150);
}

async function run(page) {
  await page.click('#start');
  await page.waitForFunction(() => !window.vidshrink.S.busy && window.vidshrink.S.items.every((i) => i.state !== 'working'),
    null, { timeout: 600000 });
  return page.evaluate(() => window.vidshrink.S.items.map((i) => ({ name: i.name, state: i.state, msg: i.msg,
    plan: i.plan, used: i.used, tries: i.tries,
    result: i.result && Object.fromEntries(Object.entries(i.result).filter(([k]) => k !== 'blob')) })));
}

async function download(page, k, name) {
  const [dl] = await Promise.all([page.waitForEvent('download'), page.click(`#files li:nth-child(${k + 1}) .dl`)]);
  const out = path.join(TMP, `${Date.now()}-${dl.suggestedFilename()}`);
  await dl.saveAs(out);
  if (name) assert.equal(dl.suggestedFilename(), name);
  return out;
}

(async () => {
  const t0 = Date.now();
  const big = bigFixtures();
  // a UTF-8 locale, or Chromium on Linux names every Korean download "download"
  const browser = await chromium.launch({ env: { ...process.env, LANG: 'C.UTF-8' } });
  const context = await browser.newContext({ acceptDownloads: true });
  const log = [];

  // 1. WebCodecs in a file:// page; 1080p 30 s to 10 MB (a preset), resolution chosen
  let page = await open(context, 'vidshrink.html');
  assert.deepEqual(await page.evaluate(() => [isSecureContext, typeof VideoEncoder, typeof VideoDecoder, window.vidshrink.engine.mode]),
    [true, 'function', 'function', 'worker']);
  await add(page, [big['big-1080.mp4']]);
  await target(page, 10);
  let r = await run(page);
  assert.equal(r[0].state, 'done', JSON.stringify(r[0]));
  assert.equal(r[0].result.height, 720, 'auto picks 720p for 10 MB over 30 s');
  let out = await download(page, 0, 'big-1080-줄임.mp4');
  let o = oracle(big['big-1080.mp4'], out, { limit: 10 * MB });
  log.push(`1080p 30 s 45.9 MB -> ${(o.size / MB).toFixed(2)} MB at ${o.width}x${o.height} in ${r[0].result.ms} ms (${r[0].tries} pass)`);
  await page.close();

  // 2. two at once: portrait (rotation tag) and uneven frame times, 4 MB each
  page = await open(context, 'vidshrink.html');
  await add(page, [big['big-portrait.mp4'], big['big-vfr.mov']]);
  await target(page, 4);
  r = await run(page);
  for (const [k, f] of [[0, 'big-portrait.mp4'], [1, 'big-vfr.mov']]) {
    assert.equal(r[k].state, 'done', JSON.stringify(r[k]));
    out = await download(page, k);
    o = oracle(big[f], out, { limit: 4 * MB });
    log.push(`${f} -> ${(o.size / MB).toFixed(2)} MB, ${o.frames}/${o.original_frames} frames, length delta ${o.duration_delta_s} s`);
  }
  assert.match(await page.textContent('#files li:nth-child(1)'), /회전 270° 유지/);
  assert.match(await page.textContent('#files li:nth-child(2)'), /장면 간격 고르지 않음/);
  await page.close();

  // 3. quality goal, 480p, no sound in the original
  page = await open(context, 'vidshrink.html');
  await add(page, [big['big-silent.mp4']]);
  await page.check('input[name=goal][value=quality]');
  await page.selectOption('#quality', 'low');
  await page.check('input[name=res][value="480"]');
  await page.waitForTimeout(150);
  r = await run(page);
  assert.equal(r[0].state, 'done', JSON.stringify(r[0]));
  assert.equal(r[0].result.height, 480);
  out = await download(page, 0);
  o = oracle(big['big-silent.mp4'], out);
  log.push(`no sound, quality low 480p: ${(8429195 / MB).toFixed(1)} MB -> ${(o.size / MB).toFixed(2)} MB`);
  await page.close();

  // 4. HEVC refused with the iPhone setting; 5. already small; 6. too small; 7. sound removed
  page = await open(context, 'vidshrink.html');
  await add(page, [path.join(FIX, 'hevc.mov')]);
  assert.equal(await page.isVisible('#hevc-note'), true);
  assert.match(await page.textContent('#hevc-note'), /설정 → 카메라 → 포맷 → 높은 호환성/);
  assert.equal(await page.isDisabled('#start'), true);
  await page.click('#clear');
  await add(page, [path.join(FIX, 'land.mp4')]);
  r = await run(page);
  assert.equal(r[0].state, 'skip');
  assert.match(r[0].msg, /이미 10 MB보다 작아요/);
  await target(page, 0.02);
  r = await run(page);
  assert.equal(r[0].state, 'failed');
  assert.match(r[0].msg, /목표가 너무 작아요/);
  await target(page, 0.06);
  await page.check('input[name=sound][value=mute]');
  await page.waitForTimeout(150);
  r = await run(page);
  assert.equal(r[0].state, 'done', JSON.stringify(r[0]));
  out = await download(page, 0, 'land-줄임.mp4');
  oracle(path.join(FIX, 'land.mp4'), out, { mute: true, limit: 60000 });
  log.push('HEVC refused, already small, too small, sound removed');
  await page.close();

  // 8. cancel, then the next start works
  page = await open(context, 'vidshrink.html');
  await add(page, [big['big-1080.mp4']]);
  await target(page, 20);
  await page.click('#start');
  await page.waitForFunction(() => window.vidshrink.S.items[0].progress > 0.1, null, { timeout: 60000 });
  await page.click('#cancel');
  await page.waitForFunction(() => !window.vidshrink.S.busy);
  assert.equal(await page.evaluate(() => window.vidshrink.S.items[0].state), 'cancelled');
  assert.match(await page.textContent('#files'), /취소했어요/);
  r = await run(page);
  assert.equal(r[0].state, 'done');
  out = await download(page, 0);
  oracle(big['big-1080.mp4'], out, { limit: 20 * MB });
  log.push(`cancel and restart: 20 MB goal -> ${(r[0].result.size / MB).toFixed(2)} MB at ${r[0].result.width}x${r[0].result.height}`);
  await page.close();

  // 9. no workers allowed: the engine runs in the page and reads the file on misses
  page = await open(context, 'vidshrink.html', () => { delete window.Worker; });
  assert.equal(await page.evaluate(() => window.vidshrink.engine.mode), 'page');
  await add(page, [path.join(FIX, 'vfr.mov')]);
  await target(page, 0.07);
  r = await run(page);
  assert.equal(r[0].state, 'done', JSON.stringify(r[0]));
  out = await download(page, 0);
  oracle(path.join(FIX, 'vfr.mov'), out, { limit: 70000 });
  log.push('engine in the page (no worker): vfr.mov ok');
  await page.close();

  // 10. the artifact page: saved through the viewer's downloads capability
  page = await open(context, 'vidshrink.artifact.html', () => {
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
  await add(page, [big['big-silent.mp4']]);
  await target(page, 2);
  r = await run(page);
  assert.equal(r[0].state, 'done', JSON.stringify(r[0]));
  await page.click('#files li:nth-child(1) .dl');
  await page.waitForFunction(() => window.__saved.length === 1);
  const saved = await page.evaluate(() => window.__saved[0]);
  assert.equal(saved.filename, 'big-silent-줄임.mp4');
  out = path.join(TMP, 'artifact.mp4');
  fs.writeFileSync(out, Buffer.from(saved.bytes));
  oracle(big['big-silent.mp4'], out, { limit: 2 * MB });
  log.push(`artifact page saved ${(saved.bytes.length / MB).toFixed(2)} MB through claude.use('downloads')`);
  await page.close();

  await browser.close();
  assert.deepEqual(problems, [], 'console errors');
  assert.deepEqual(requests, [], 'network requests');
  for (const l of log) console.log('e2e: ' + l);
  console.log(`e2e: 10 cases, every result passed the ffprobe/ffmpeg oracle, 0 network requests (${Math.round((Date.now() - t0) / 1000)} s)`);
  fs.rmSync(TMP, { recursive: true, force: true });
})().catch((e) => { console.error(e); process.exit(1); });
