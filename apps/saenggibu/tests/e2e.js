// Browser test of the committed pages, opened from disk (file://) in Chromium:
// one student (paste -> bytes, findings underlined, over-limit cut and copy,
// line break 2 bytes, school level and year, the school's own names, kept
// text across a reload only when asked), and a class file (the fixture
// through the picker, the table, a cell's detail, a column switched off,
// the report downloaded and compared byte for byte with the engine run in
// Node, a CSV by drag and drop, the sample). Zero network requests and no
// console errors throughout; the engine runs in a Web Worker.
//
//   node apps/saenggibu/tests/e2e.js        (needs require('playwright'))
'use strict';
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const { pathToFileURL } = require('node:url');
const { chromium } = require('playwright');

const APP = path.join(__dirname, '..');
const FIX = path.join(__dirname, 'fixtures');
const enc = new TextEncoder();
const SHOTS = process.env.SAENGGIBU_SHOTS; // directory for screenshots, optional

async function nodeEngine() {
  const html = fs.readFileSync(path.join(APP, 'dist', 'saenggibu.html'), 'utf8');
  const b64 = /const SAENGGIBU_WASM_B64 = "([A-Za-z0-9+/=]*)";/.exec(html)[1];
  const glue = /<script id="glue">([\s\S]*?)<\/script>/.exec(html)[1];
  const g = new Function(glue + '\nreturn saenggibuGlue;')();
  const { instance } = await WebAssembly.instantiate(Buffer.from(b64, 'base64'), {});
  return g(instance);
}

async function download(page, selector) {
  const [dl] = await Promise.all([page.waitForEvent('download'), page.click(selector)]);
  return { name: dl.suggestedFilename(), bytes: fs.readFileSync(await dl.path()) };
}
const textIs = (page, sel, want) => page.waitForFunction(([s, t]) => document.querySelector(s).textContent.includes(t), [sel, want]);

async function run(browser, file, call) {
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
  await page.evaluate(() => window.saenggibu.ready);
  assert.equal(await page.evaluate(() => window.saenggibu.engine.mode), 'worker', 'the engine runs in a Web Worker');

  // ---- rules bar: 고등학교, newest year, line break 1 byte
  assert.equal(await page.inputValue('#level'), 'high');
  const years = await page.$$eval('#year option', (o) => o.map((x) => x.value));
  assert.equal(years[0], '2026');
  await textIs(page, '#yearnote', '2026학년도');

  // ---- one student: a clean sentence, then a forbidden one
  const clean = '시의 화자가 처한 상황을 파악하고 비유적 표현의 효과를 탐구함.';
  await page.fill('#text', clean);
  const want = call('check', enc.encode(clean), { level: 'high', year: 2026, newline: 1, area: 'subject_note' }).meta;
  await textIs(page, '#m-bytes', `${want.bytes} / 1,500바이트`);
  await textIs(page, '#verdict', '✓ 기재 금지 의심 표현이 없어요.');
  assert.equal(await page.isHidden('#preview'), true);

  const bad = 'TOEIC 900점을 받았으며 서울대학교 견학을 다녀옴.';
  await page.fill('#text', bad);
  await textIs(page, '#verdict', '기재 금지 의심 표현 2곳');
  assert.deepEqual(await page.$$eval('#preview mark', (m) => m.map((x) => x.textContent)), ['TOEIC', '서울대학교']);
  const items = await page.$$eval('#findings li .what', (l) => l.map((x) => x.textContent));
  assert.ok(items[0].startsWith('공인어학시험') && items[1].startsWith('대학명'), items.join(' | '));
  assert.ok((await page.textContent('#findings')).includes('2026 기재요령 p.18'));

  // ---- over the limit in 행특 (300자 = 900바이트 in 2026): the cut, copy
  await page.selectOption('#area', 'behavior');
  const long = '친구의 어려움을 먼저 살피고 학급 일에 앞장섬. '.repeat(30).trim();
  await page.fill('#text', long);
  await page.waitForSelector('#overbox:not([hidden])');
  const over = call('check', enc.encode(long), { level: 'high', year: 2026, newline: 1, area: 'behavior' }).meta;
  await textIs(page, '#over-text', `한도를 ${over.over_by.toLocaleString('en-US')}바이트 넘었어요.`);
  assert.ok(await page.$('#preview .cut'));
  assert.ok(await page.$('#preview .cutmark'));
  // the clipboard of a file:// page depends on the browser's permissions: catch the write
  await page.evaluate(() => {
    window.__copied = null;
    Object.defineProperty(navigator, 'clipboard', { configurable: true, value: { writeText: async (t) => { window.__copied = t; } } });
  });
  await page.click('#copy-cut');
  await textIs(page, '#cut-status', '복사했어요.');
  assert.equal(await page.evaluate(() => window.__copied), long.slice(0, over.trim.cut));
  assert.equal(await page.isVisible('#bar.over'), true);

  // ---- line breaks at 2 bytes
  await page.fill('#text', '성실함.\n배려심이 깊음.');
  await textIs(page, '#m-bytes', '31 / 900바이트');
  await page.check('input[name=newline][value="2"]');
  await textIs(page, '#m-bytes', '32 / 900바이트');
  await page.check('input[name=newline][value="1"]');

  // ---- 중학교: no school-name field, its own areas; back to 고등학교 2024
  await page.selectOption('#level', 'middle');
  await textIs(page, '#yearnote', '중학교');
  assert.equal(await page.isHidden('#school-field'), true);
  assert.ok((await page.$$eval('#area option', (o) => o.map((x) => x.value))).includes('free_career'));
  await page.selectOption('#level', 'high');
  await page.selectOption('#year', '2024');
  await textIs(page, '#yearnote', '2024학년도');
  await page.selectOption('#area', 'behavior');
  await textIs(page, '#m-bytes', '/ 1,500바이트'); // 2024 행특 500자

  // ---- the school's own names
  await page.selectOption('#year', '2026');
  await page.selectOption('#area', 'club');
  await page.fill('#text', '가람제 공연을 기획함.');
  await textIs(page, '#verdict', '✓');
  await page.fill('#school', '가람고, 가람제');
  await textIs(page, '#verdict', '1곳');
  await page.fill('#school', '');

  // ---- nothing kept unless asked
  await page.fill('#text', '임시 저장 확인용 문장임.');
  await page.reload();
  await page.evaluate(() => window.saenggibu.ready);
  assert.equal(await page.inputValue('#text'), '');
  await page.fill('#text', '임시 저장 확인용 문장임.');
  await page.check('#keep');
  await page.waitForTimeout(150);
  await page.reload();
  await page.evaluate(() => window.saenggibu.ready);
  assert.equal(await page.inputValue('#text'), '임시 저장 확인용 문장임.');
  assert.equal(await page.isChecked('#keep'), true);
  await page.uncheck('#keep');
  await page.reload();
  await page.evaluate(() => window.saenggibu.ready);
  assert.equal(await page.inputValue('#text'), '');

  // ---- class file through the picker
  await page.click('#tab-class');
  await page.setInputFiles('#file', path.join(FIX, 'class-high.xlsx'));
  await textIs(page, '#batch-summary', '학생 5명');
  await textIs(page, '#batch-summary', '한도 초과 1칸');
  assert.equal(await page.$$eval('#res tbody tr', (r) => r.length), 5);
  assert.deepEqual(await page.$$eval('#res thead th', (h) => h.map((x) => x.textContent)), ['학생', '국어 세특', '행동특성 및 종합의견', '진로활동']);
  assert.equal(await page.$$eval('#res td button.over', (b) => b.length), 1);
  await page.click('#res td button.over');
  await textIs(page, '#detail-title', '3 박서준 · 국어 세특');
  assert.ok(await page.$('#detail-preview .cut'));
  await page.click('#res tbody tr:nth-child(2) td:nth-child(2) button');
  await textIs(page, '#detail-title', '2 이도윤');
  assert.deepEqual(await page.$$eval('#detail-preview mark', (m) => m.map((x) => x.textContent)), ['TOEIC']);
  if (SHOTS) await page.screenshot({ path: path.join(SHOTS, file + '.class.png'), fullPage: true });
  // switch 진로활동 off
  await page.selectOption('#cols select[data-col="4"]', '');
  await textIs(page, '#batch-summary', '칸 10개');
  const dl = await download(page, '#download');
  assert.equal(dl.name, 'class-high_점검결과.xlsx');
  const opts = await page.evaluate(() => window.saenggibu.state.lastOpts);
  const wantReport = call('batch', fs.readFileSync(path.join(FIX, 'class-high.xlsx')), opts);
  assert.ok(Buffer.from(wantReport.data).equals(dl.bytes), 'downloaded report = the engine in Node');

  // ---- CSV by drag and drop (CP949)
  const csv = fs.readFileSync(path.join(FIX, 'class-middle.csv'));
  await page.selectOption('#level', 'middle');
  const dt = await page.evaluateHandle((b64) => {
    const bin = atob(b64);
    const u = new Uint8Array(bin.length);
    for (let i = 0; i < bin.length; i++) u[i] = bin.charCodeAt(i);
    const d = new DataTransfer();
    d.items.add(new File([u], 'class-middle.csv', { type: 'text/csv' }));
    return d;
  }, csv.toString('base64'));
  await page.click('#clearfile');
  await page.dispatchEvent('#drop', 'drop', { dataTransfer: dt });
  await textIs(page, '#batch-summary', '학생 3명');
  await textIs(page, '#fname', 'class-middle.csv');
  assert.ok((await page.textContent('#res')).includes('윤시우'));

  // ---- the sample
  await page.selectOption('#level', 'high');
  await page.click('#clearfile');
  await page.click('#sample');
  await textIs(page, '#batch-summary', '학생 4명');
  if (SHOTS) {
    await page.click('#tab-one');
    await page.fill('#text', bad);
    await textIs(page, '#verdict', '2곳');
    await page.screenshot({ path: path.join(SHOTS, file + '.one.png'), fullPage: true });
  }

  assert.deepEqual(requests, [], 'no network requests');
  assert.deepEqual(problems, [], 'no console errors');
  await context.close();
}

(async () => {
  const call = await nodeEngine();
  // Chromium falls back to the name "download" for a Korean file name when the
  // process locale is not UTF-8 (a bare container's C locale)
  const browser = await chromium.launch({ env: { ...process.env, LANG: 'C.UTF-8', LC_ALL: 'C.UTF-8' } });
  let failed = 0;
  for (const file of ['saenggibu.html', 'saenggibu.artifact.html']) {
    try {
      await run(browser, file, call);
      console.log(`e2e ${file}: ok`);
    } catch (e) {
      failed++;
      console.log(`e2e ${file}: FAIL\n  ${String(e.stack || e).split('\n').slice(0, 8).join('\n  ')}`);
    }
  }
  await browser.close();
  process.exit(failed ? 1 : 0);
})();
