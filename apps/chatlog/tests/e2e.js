// Browser test of both committed pages, opened from disk with Playwright and
// Chromium: a file through the picker, the sample, filters (person, words,
// dates, kinds, doubt only, context), the participation view, masking, both
// downloads (hash and masking checked in the saved bytes), a zip and a CP949
// file, a file that is not a chat, the engine in a Web Worker, zero network
// requests, no console errors.
//
//   node apps/chatlog/tests/e2e.js
'use strict';
const assert = require('node:assert/strict');
const crypto = require('node:crypto');
const fs = require('node:fs');
const path = require('node:path');
const { chromium } = require('playwright');

const APP = path.join(__dirname, '..');
const FIX = path.join(__dirname, 'fixtures');
const sha = (b) => crypto.createHash('sha256').update(b).digest('hex');

async function run(browser, file) {
  const page = await browser.newPage({ acceptDownloads: true, locale: 'ko-KR', timezoneId: 'Asia/Seoul' });
  const outside = [];
  const errors = [];
  page.on('request', (r) => {
    const u = r.url();
    if (!u.startsWith('file:') && !u.startsWith('blob:') && !u.startsWith('data:')) outside.push(u);
  });
  page.on('console', (m) => { if (m.type() === 'error') errors.push(m.text()); });
  page.on('pageerror', (e) => errors.push(String(e)));
  await page.goto('file://' + path.join(APP, 'dist', file));
  await page.waitForFunction(() => window.__chatlogEngine && window.__chatlogEngine.mode !== 'starting');
  assert.equal(await page.evaluate(() => window.__chatlogEngine.mode), 'worker', file + ': engine runs in a Web Worker');

  const rows = () => page.$$eval('#result tbody tr:not(.day)', (t) => t.map((r) => r.dataset.line).filter(Boolean).map(Number));
  const settle = () => page.waitForTimeout(350);

  // a file through the picker
  await page.setInputFiles('#file', path.join(FIX, 'pc-ko.txt'));
  await page.waitForSelector('#step-result:not([hidden]) #result tbody tr');
  assert.deepEqual(await rows(), [5, 6, 7, 8, 9, 11, 12, 13, 14, 16, 17, 18, 19, 20, 21, 22, 23, 24, 25]);
  const info = await page.textContent('#fileinfo');
  assert.ok(info.includes(sha(fs.readFileSync(path.join(FIX, 'pc-ko.txt')))), 'file info shows the SHA-256');
  assert.ok(info.includes('확인이 필요한 메시지가 1건'), info);
  assert.equal(await page.$$eval('#result tr.doubt', (t) => t.length), 1);
  assert.ok((await page.textContent('#result tr.doubt')).includes('원본 22번째 줄을 확인하세요'));

  // filters
  await page.check('#people input[value="김민수"]');
  await settle();
  assert.deepEqual(await rows(), [7, 13, 19, 21, 23]);
  await page.fill('#q', '입금');
  await settle();
  assert.deepEqual(await rows(), [13, 23]);
  assert.equal(await page.$$eval('#result mark', (m) => m.length), 2, 'search words are highlighted');
  await page.click('#reset');
  await settle();
  await page.fill('#from', '2024-03-02');
  await page.dispatchEvent('#from', 'change');
  await settle();
  assert.equal((await rows())[0], 16);
  await page.click('#reset');
  await settle();
  await page.check('#kinds input[value="system"]');
  await settle();
  assert.deepEqual(await rows(), [6, 24]);
  await page.click('#reset');
  await settle();
  await page.check('#doubt');
  await page.selectOption('#context', '1');
  await settle();
  assert.deepEqual(await rows(), [21, 22, 23]);
  assert.equal(await page.$$eval('#result tr.ctx', (t) => t.length), 2);
  await page.click('#reset');
  await settle();

  // participation: click a person bar to filter
  await page.click('#tab-stats');
  assert.equal(await page.$$eval('#by-person .bar', (b) => b.length), 4);
  assert.equal(await page.$$eval('#by-hour .col', (b) => b.length), 24);
  await page.click('#by-person .bar[data-who="정하늘"]');
  await settle();
  await page.click('#tab-list');
  assert.deepEqual(await rows(), [14, 18]);
  await page.click('#reset');
  await settle();

  // downloads: the whole chat, then masked
  // The name comes from the link's download attribute: headless Chromium
  // reports a non-ASCII blob download as "download", whatever the attribute says.
  await page.evaluate(() => {
    const click = HTMLAnchorElement.prototype.click;
    HTMLAnchorElement.prototype.click = function () { window.__dlName = this.download; return click.call(this); };
  });
  const bytesOf = async (button) => {
    const [d] = await Promise.all([page.waitForEvent('download'), page.click(button)]);
    return { name: await page.evaluate(() => window.__dlName), data: fs.readFileSync(await d.path()) };
  };
  const original = sha(fs.readFileSync(path.join(FIX, 'pc-ko.txt')));
  let h = await bytesOf('#dl-html');
  assert.ok(h.name.endsWith('.html') && h.name.includes('산악회'), h.name);
  let text = h.data.toString('utf8');
  assert.ok(text.includes(original), 'downloaded html carries the original hash');
  assert.ok(/만든 시각<\/th><td>\d{4}-\d\d-\d\d \d\d:\d\d:\d\d \(UTC\+09:00\)/.test(text), 'made-at time with the zone');
  assert.ok(text.includes('원본 파일 22번째 줄을 확인하세요'));
  // the saved document opens on its own with its style (the CSP hash fits) and no errors
  const doc = path.join(require('node:os').tmpdir(), 'chatlog-e2e-' + process.pid + '.html');
  fs.writeFileSync(doc, h.data);
  const dp = await browser.newPage();
  const docErrors = [];
  dp.on('console', (m) => { if (m.type() === 'error') docErrors.push(m.text()); });
  await dp.goto('file://' + doc);
  assert.equal(await dp.$eval('.log tr.doubt td', (td) => getComputedStyle(td).backgroundColor), 'rgb(255, 241, 191)');
  assert.deepEqual(docErrors, [], 'evidence document console errors');
  await dp.close();
  fs.unlinkSync(doc);
  const x = await bytesOf('#dl-xlsx');
  assert.ok(x.name.endsWith('.xlsx') && x.data.subarray(0, 2).toString() === 'PK');
  await page.check('#mask-people input[value="김민수"]');
  await page.check('#mask-pii');
  await settle();
  assert.ok(!(await page.textContent('#result')).includes('김민수'), 'masked in the table too');
  h = await bytesOf('#dl-html');
  text = h.data.toString('utf8');
  assert.ok(!text.includes('김민수') && !text.includes('민수 님') && !text.includes('2345-6789'), 'masked html');
  assert.ok(text.includes('[이름_1]') && text.includes(original));
  assert.ok(h.name.includes('가림') && !h.name.includes('산악회'), h.name);

  // zip, CP949, not a chat, the sample
  await page.setInputFiles('#file', path.join(FIX, 'android-ko.zip'));
  await page.waitForFunction(() => document.querySelector('#fileinfo').textContent.includes('KakaoTalkChats.txt'));
  assert.deepEqual((await rows()).length, 11);
  await page.setInputFiles('#file', path.join(FIX, 'pc-ko-cp949.txt'));
  await page.waitForFunction(() => document.querySelector('#fileinfo').textContent.includes('옛 한글 형식'));
  assert.ok((await page.textContent('#result')).includes('동아리 모임'));
  await page.setInputFiles('#file', path.join(FIX, 'not-chat.txt'));
  await page.waitForFunction(() => document.querySelector('#file-status').textContent.includes('대화 내보내기'));
  assert.ok(await page.isHidden('#step-result'));
  await page.click('#sample');
  await page.waitForSelector('#step-result:not([hidden]) #result tbody tr');
  assert.equal((await rows()).length, 19);

  assert.deepEqual(outside, [], file + ': network requests');
  assert.deepEqual(errors, [], file + ': console errors');
  await page.close();
}

(async () => {
  const browser = await chromium.launch();
  let failed = 0;
  for (const f of ['chatlog.html', 'chatlog.artifact.html']) {
    try {
      await run(browser, f);
      console.log('e2e ' + f + ': ok');
    } catch (e) {
      failed++;
      console.log('FAIL e2e ' + f + '\n  ' + String(e.stack || e).split('\n').slice(0, 8).join('\n  '));
    }
  }
  await browser.close();
  process.exit(failed ? 1 : 0);
})();
