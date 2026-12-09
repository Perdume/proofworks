// Browser test of the committed pages, opened from disk (file://) in Chromium:
// paste -> review -> mask (three modes, verdict chips, single items) ->
// download -> restore; a file through the picker continuing the tab's map;
// the map saved and loaded in a new tab; personal data on; the sample button;
// zero network requests and no console errors throughout. Expected text comes
// from golden.json (placeholders expanded by the page's own engine in Node).
//
//   node apps/secretmask/tests/e2e.js        (needs require('playwright'))
'use strict';
const assert = require('node:assert/strict');
const fs = require('node:fs');
const os = require('node:os');
const path = require('node:path');
const { pathToFileURL } = require('node:url');
const { chromium } = require('playwright');

const APP = path.join(__dirname, '..');
const FIX = path.join(__dirname, 'fixtures');
const golden = JSON.parse(fs.readFileSync(path.join(__dirname, 'golden.json'), 'utf8'));
const G = Object.fromEntries(golden.fixtures.map((f) => [f.file, f]));
const enc = new TextEncoder();
const dec = new TextDecoder();
const SHOTS = process.env.SECRETMASK_SHOTS; // directory for screenshots, optional

async function nodeEngine() {
  const html = fs.readFileSync(path.join(APP, 'dist', 'secretmask.html'), 'utf8');
  const b64 = /const SECRETMASK_WASM_B64 = "([A-Za-z0-9+/=]*)";/.exec(html)[1];
  const glue = /<script id="glue">([\s\S]*?)<\/script>/.exec(html)[1];
  const g = new Function(glue + '\nreturn secretmaskGlue;')();
  const { instance } = await WebAssembly.instantiate(Buffer.from(b64, 'base64'), {});
  return g(instance);
}

async function download(page, selector) {
  const [dl] = await Promise.all([page.waitForEvent('download'), page.click(selector)]);
  return { name: dl.suggestedFilename(), bytes: fs.readFileSync(await dl.path()) };
}
const outIs = (page, sel, text) =>
  page.waitForFunction(([s, t]) => document.querySelector(s).value === t, [sel, text.replace(/\r\n/g, '\n')]);
const outHas = (page, sel, text) =>
  page.waitForFunction(([s, t]) => document.querySelector(s).value.includes(t), [sel, text]);

async function run(browser, file, full, expand) {
  const url = pathToFileURL(path.join(APP, 'dist', file)).href;
  const context = await browser.newContext({ acceptDownloads: true, locale: 'ko-KR' });
  const requests = [];
  const problems = [];
  context.on('request', (r) => { if (r.url() !== url && !/^(blob|data):/.test(r.url())) requests.push(r.url()); });
  const watch = (p) => {
    p.on('pageerror', (e) => problems.push('pageerror: ' + e.message));
    p.on('console', (m) => { if (m.type() === 'error' || m.type() === 'warning') problems.push(m.type() + ': ' + m.text()); });
  };
  const page = await context.newPage();
  watch(page);
  await page.goto(url);
  await page.evaluate(() => window.secretmask.engine.ready);
  const mode = await page.evaluate(() => window.secretmask.engine.mode);
  assert.equal(mode, 'worker', 'the engine runs in a Web Worker');

  // paste a log
  const g = G['app.log'];
  const text = expand(fs.readFileSync(path.join(FIX, 'app.log'), 'utf8'));
  const token = expand(g.token);
  await page.fill('#src', text);
  await outIs(page, '#out', token);
  const summary = await page.textContent('#summary');
  assert.ok(summary.includes('모두 13건을 가려요.') && summary.includes('진짜형 4건, 검증 불가 9건, 예시·변조 4건(가리지 않고 표시만 해요)'), summary);
  assert.equal(await page.$$eval('#list li button', (b) => b.length), g.findings.length);
  assert.equal(await page.$$eval('#preview mark.on', (m) => m.length), g.mask.length);
  assert.equal(await page.$$eval('#preview mark.v-invalid.off', (m) => m.length), 4);
  const chips = await page.$$eval('#chips .chip', (cs) => cs.map((c) => c.textContent));
  assert.deepEqual(chips, ['진짜형 4', '검증 불가 9', '예시·변조 4'], chips.join(' | '));
  if (SHOTS) await page.screenshot({ path: path.join(SHOTS, file + '-paste.png'), fullPage: true });

  // modes
  await page.check('input[name=mode][value=partial]');
  await outIs(page, '#out', expand(g.partial));
  await page.check('input[name=mode][value=full]');
  await outIs(page, '#out', expand(g.full));
  await page.check('input[name=mode][value=token]');
  await outIs(page, '#out', token);

  // the examples chip masks examples too, and back
  await page.click('#chips .chip.v-invalid');
  await page.waitForFunction(() => !document.querySelector('#out').value.includes('AKIAIOSFODNN7EXAMPLE'));
  assert.ok((await page.inputValue('#out')).includes('[GITHUB_TOKEN_2]'));
  await page.click('#chips .chip.v-invalid');
  await outIs(page, '#out', token);
  // one item off from the list, on from the preview
  const ghp = expand('{{github:1}}');
  await page.click('#list li:nth-child(2) button');
  await outHas(page, '#out', 'GITHUB_TOKEN=' + ghp);
  await page.click('#preview mark.v-valid.off');
  await outIs(page, '#out', token);

  // restore a chat answer with this tab's map
  await page.fill('#reply', 'Rotate \\[GITHUB_TOKEN_1\\] and `[SLACK_TOKEN 1]`, then retry.');
  await page.waitForFunction((t) => document.querySelector('#restored').value.startsWith('Rotate ' + t + ' and `xoxb-'), ghp);
  assert.ok((await page.textContent('#restore-summary')).includes('2곳을 원래 값으로 되돌렸어요.'));
  await page.fill('#reply', token);
  await outIs(page, '#restored', text);

  if (full) {
    const masked = await download(page, '#download');
    assert.equal(masked.name, '가린글.txt');
    assert.ok(masked.bytes.equals(Buffer.from(enc.encode(token))), 'masked download bytes');
    const back = await download(page, '#download2');
    assert.ok(back.bytes.equals(Buffer.from(enc.encode(text))), 'restored download bytes');
    const map1 = await download(page, '#savemap');
    assert.equal(map1.name, '대응표.secretmask.json');
    // 13 masked by default and the 4 examples masked for a moment: the tab's
    // map keeps every token it handed out
    assert.equal(JSON.parse(map1.bytes.toString('utf8')).secrets.length, 17);
    if (SHOTS) await page.screenshot({ path: path.join(SHOTS, file + '-restore.png'), fullPage: true });

    // a file through the picker continues the tab's map (GitHub tokens 1 and 2
    // are taken by the log's real and edited tokens)
    const env = expand(fs.readFileSync(path.join(FIX, 'deploy.env'), 'utf8'));
    const envFile = path.join(os.tmpdir(), 'deploy.env');
    fs.writeFileSync(envFile, env);
    await page.setInputFiles('#file', envFile);
    await outHas(page, '#out', 'GITHUB_TOKEN=[GITHUB_TOKEN_3]');
    const envOut = await page.inputValue('#out');
    assert.ok(envOut.includes('postgres://app:[URL_PASSWORD_2]@') && envOut.includes('redis://:[URL_PASSWORD_3]@'), envOut);
    assert.equal(await page.textContent('#fname'), 'deploy.env');
    await page.fill('#reply', token);
    await outIs(page, '#restored', text); // an answer about the first text still restores
    const envMasked = await download(page, '#download');
    assert.equal(envMasked.name, 'deploy_가림.env');
    assert.ok(envMasked.bytes.equals(Buffer.from(enc.encode(envOut))), 'env download bytes');
    const map2 = await download(page, '#savemap');
    assert.equal(map2.name, '대응표_deploy.secretmask.json');

    // a new tab: the map lives only in memory, so load the saved file
    const fresh = await context.newPage();
    watch(fresh);
    await fresh.goto(url);
    await fresh.evaluate(() => window.secretmask.engine.ready);
    const mfile = path.join(os.tmpdir(), 'secretmask-e2e-map.json');
    fs.writeFileSync(mfile, map2.bytes);
    await fresh.setInputFiles('#mapfile', mfile);
    await fresh.waitForFunction(() => document.querySelector('#map-status').textContent.includes('불러온 대응표(23개)'));
    await fresh.fill('#reply', envOut + token);
    await outIs(fresh, '#restored', env + text);

    // personal data with the switch on
    const tb = G['traceback.txt'];
    await fresh.check('#pii');
    await fresh.fill('#src', expand(fs.readFileSync(path.join(FIX, 'traceback.txt'), 'utf8')));
    await fresh.waitForFunction(() => document.querySelector('#out').value.includes('[이름_1]'));
    // the loaded map is continued, so compare the personal data part only
    const pii = await fresh.inputValue('#out');
    assert.ok(pii.includes('담당자: [이름_1] 과장 ([전화번호_1], [이메일_1])'), pii);
    assert.ok(expand(tb.token).includes('담당자: [이름_1] 과장 ([전화번호_1], [이메일_1])'));
    assert.ok((await fresh.textContent('#summary')).includes('개인정보 5건.'));

    // the sample button: a template the engine fills in
    await fresh.uncheck('#pii');
    await fresh.click('#sample');
    await fresh.waitForFunction(() => document.querySelector('#summary').textContent.includes('예시·변조 2건'));
    const s = await fresh.textContent('#summary');
    assert.ok(s.includes('진짜형 3건, 검증 불가 3건'), s);
    if (SHOTS) await fresh.screenshot({ path: path.join(SHOTS, file + '-sample.png'), fullPage: true });
  } else {
    // the artifact viewer: <a download> is blocked, claude.use('downloads') saves
    const viewer = await context.newPage();
    watch(viewer);
    await viewer.addInitScript(() => {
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
    await viewer.goto(url);
    await viewer.evaluate(() => window.secretmask.engine.ready);
    await viewer.fill('#src', text);
    await outIs(viewer, '#out', token);
    await viewer.click('#download');
    await viewer.waitForFunction(() => window.__saved.length === 1);
    const saved = await viewer.evaluate(() => window.__saved[0]);
    assert.equal(saved.filename, '가린글.txt');
    assert.ok(Buffer.from(saved.bytes).equals(Buffer.from(enc.encode(token))), 'saved bytes');
    await viewer.click('#savemap');
    await viewer.waitForFunction(() => window.__saved.length === 2);
    assert.equal(await viewer.evaluate(() => window.__saved[1].filename), '대응표.secretmask.json');
    await viewer.evaluate(() => { window.__decline = true; });
    await viewer.click('#download');
    await viewer.waitForFunction(() => document.querySelector('#mask-status').textContent === '저장을 취소했어요.');
  }

  await context.close();
  assert.deepEqual(problems, [], 'console errors');
  assert.deepEqual(requests, [], 'network requests');
  return mode;
}

(async () => {
  const call = await nodeEngine();
  const expand = (t) => dec.decode(call('expand', enc.encode(t), {}).data);
  // Chromium falls back to the name "download" for a Korean file name when the
  // process locale is not UTF-8 (a bare container's C locale)
  const browser = await chromium.launch({ env: { ...process.env, LANG: 'C.UTF-8', LC_ALL: 'C.UTF-8' } });
  let failed = 0;
  for (const [file, full] of [['secretmask.html', true], ['secretmask.artifact.html', false]]) {
    try {
      const t = Date.now();
      const mode = await run(browser, file, full, expand);
      console.log(`e2e ${file}: ok (${full ? 'full' : 'paste and viewer-save'} flow, engine in ${mode}, 0 network requests, ${Date.now() - t} ms)`);
    } catch (e) {
      failed++;
      console.log(`FAIL e2e ${file}\n  ` + String(e.stack || e).split('\n').slice(0, 8).join('\n  '));
    }
  }
  await browser.close();
  process.exit(failed ? 1 : 0);
})();
