// Browser test of the committed pages, opened from disk (file://) in Chromium:
// paste -> underlines and the list -> fix one -> undo -> fix one kind -> fix
// everything -> compare -> copy -> download -> back to the first text; the two
// settings; a document pasted from the Hangul word processor (tabs and
// full-width spaces); a problem left for a person; a new paste starting over;
// the amount and date/time tabs; the sample; the rule table; the engine in a
// Web Worker; zero network requests and no console errors throughout.
// Expected texts come from golden.json (recorded by the native engine).
//
//   node apps/gongmun/tests/e2e.js        (needs require('playwright'))
'use strict';
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const { pathToFileURL } = require('node:url');
const { chromium } = require('playwright');

const APP = path.join(__dirname, '..');
const FIX = path.join(__dirname, 'fixtures');
const golden = JSON.parse(fs.readFileSync(path.join(__dirname, 'golden.json'), 'utf8'));
const G = Object.fromEntries(golden.fixtures.map((f) => [f.file, f]));
const SHOTS = process.env.GONGMUN_SHOTS; // directory for screenshots, optional
// the browser hands the page LF line breaks
const lf = (s) => s.replace(/\r\n/g, '\n');
const fixture = (f) => lf(fs.readFileSync(path.join(FIX, f), 'utf8'));

const srcIs = (page, text) => page.waitForFunction((t) => document.querySelector('#src').value === t, text);
const summaryHas = (page, s) => page.waitForFunction((x) => document.querySelector('#summary').textContent.includes(x), s);

async function paste(page, text) {
  // a paste over the whole box starts a new document
  await page.evaluate(() => {
    const t = document.querySelector('#src');
    t.focus();
    t.select();
    t.dispatchEvent(new ClipboardEvent('paste', { bubbles: true, cancelable: false }));
  });
  await page.fill('#src', text);
}

async function run(browser, file, full) {
  const url = pathToFileURL(path.join(APP, 'dist', file)).href;
  const context = await browser.newContext({ acceptDownloads: true, locale: 'ko-KR' });
  const requests = [];
  const problems = [];
  context.on('request', (r) => { if (r.url() !== url && !/^(blob|data):/.test(r.url())) requests.push(r.url()); });
  const watch = (p) => {
    p.on('pageerror', (e) => problems.push('pageerror: ' + e.message));
    p.on('console', (m) => { if (m.type() === 'error' || m.type() === 'warning') problems.push(m.type() + ': ' + m.text()); });
  };
  // record what the page copies (the real clipboard call still runs)
  await context.addInitScript(() => {
    window.__copied = [];
    const real = navigator.clipboard && navigator.clipboard.writeText.bind(navigator.clipboard);
    if (navigator.clipboard) {
      navigator.clipboard.writeText = (t) => { window.__copied.push(t); return real(t).catch(() => {}); };
    }
  });
  if (!full) {
    // the artifact viewer: <a download> is blocked, claude.use('downloads') saves
    await context.addInitScript(() => {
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
  }
  const page = await context.newPage();
  watch(page);
  await page.goto(url);
  await page.evaluate(() => window.gongmun.engine.ready);
  const mode = await page.evaluate(() => window.gongmun.engine.mode);
  assert.equal(mode, 'worker', 'the engine runs in a Web Worker');

  // paste the meeting notice
  const g = G['01-meeting.txt'];
  const text = fixture('01-meeting.txt');
  await paste(page, text);
  await summaryHas(page, '문제 9건을 찾았어요. 바로 고칠 수 있는 것 9건.');
  assert.equal(await page.$$eval('#preview mark', (m) => m.length), 9);
  assert.equal(await page.$$eval('#preview mark.gap', (m) => m.length), 1, 'the missing 끝 is a gap mark');
  assert.equal(await page.$$eval('#groups .item', (m) => m.length), 9);
  const groups = await page.$$eval('#groups .group > header b', (b) => b.map((x) => x.textContent));
  assert.deepEqual(groups, ['날짜 표기', '요일', '시각 표기', '끝 표시 없음', '쌍점 띄어쓰기']);
  assert.equal(await page.textContent('#fixall'), '전부 고치기 (9건)');
  assert.ok((await page.textContent('#result-summary')).startsWith('아직 고친 곳이 없어요.'));
  // an underline leads to its reason
  await page.click('#preview mark.lv-error >> nth=3');
  await page.waitForSelector('#groups .item.flash');
  const flashed = await page.textContent('#groups .item.flash');
  assert.ok(flashed.includes('2027년 1월 13일은 수요일입니다') && flashed.includes('근거: 달력 계산'), flashed);
  if (full && SHOTS) await page.screenshot({ path: path.join(SHOTS, 'gongmun-check.png'), fullPage: true });

  // fix one: the weekday
  await page.click('#groups .group:has(b:text-is("요일")) button.fixone');
  await srcIs(page, text.replace('2027.1.13(목)', '2027.1.13(수)'));
  await summaryHas(page, '문제 8건');
  await page.waitForFunction(() => !document.querySelector('#diff').hidden);
  assert.equal(await page.textContent('#result-summary'), '처음 글과 비교해 1곳이 바뀌었어요.');
  assert.deepEqual(await page.$$eval('#diff del, #diff ins', (x) => x.map((e) => e.tagName + ':' + e.textContent)), ['DEL:목', 'INS:수']);
  // undo
  await page.click('#undo');
  await srcIs(page, text);
  await summaryHas(page, '문제 9건');
  assert.equal(await page.isDisabled('#undo'), true);
  // one kind: the colons
  await page.click('#groups .group:has(b:text-is("쌍점 띄어쓰기")) button.fixgroup');
  await srcIs(page, text.replace(/ :/g, ':'));
  assert.ok(!(await page.$$eval('#groups .group > header b', (b) => b.map((x) => x.textContent))).includes('쌍점 띄어쓰기'));
  // everything
  await page.click('#fixall');
  await srcIs(page, g.fixed);
  await summaryHas(page, '남은 문제가 없어요.');
  assert.equal(await page.isDisabled('#fixall'), true);
  await page.waitForFunction(() => document.querySelector('#result-summary').textContent.includes('곳이 바뀌었어요'));
  const ins = await page.$$eval('#diff ins', (x) => x.map((e) => e.textContent));
  assert.ok(ins.includes('  끝.') && ins.some((x) => x.includes('14:30')), ins.join('|'));
  // copy
  await page.click('#copy');
  await page.waitForFunction(() => window.__copied.length === 1);
  assert.equal(await page.evaluate(() => window.__copied[0]), g.fixed);
  await page.waitForFunction(() => document.querySelector('#copy-status').textContent === '복사했어요. 한글 프로그램에 붙여 넣으세요.');
  if (full && SHOTS) await page.screenshot({ path: path.join(SHOTS, 'gongmun-fixed.png'), fullPage: true });
  // download: UTF-8 with a byte order mark, as Windows programs expect
  const want = Buffer.concat([Buffer.from([0xef, 0xbb, 0xbf]), Buffer.from(g.fixed, 'utf8')]);
  if (full) {
    const [dl] = await Promise.all([page.waitForEvent('download'), page.click('#download')]);
    assert.equal(dl.suggestedFilename(), '고친공문.txt');
    assert.ok(fs.readFileSync(await dl.path()).equals(want), 'downloaded bytes');
  } else {
    await page.click('#download');
    await page.waitForFunction(() => window.__saved.length === 1);
    const saved = await page.evaluate(() => window.__saved[0]);
    assert.equal(saved.filename, '고친공문.txt');
    assert.ok(Buffer.from(saved.bytes).equals(want), 'saved bytes');
    await page.evaluate(() => { window.__decline = true; });
    await page.click('#download');
    await page.waitForFunction(() => document.querySelector('#copy-status').textContent === '저장을 취소했어요.');
  }
  // back to the first text
  await page.click('#reset');
  await srcIs(page, text);
  await page.waitForFunction(() => document.querySelector('#reset').disabled && document.querySelector('#diff').hidden);
  await summaryHas(page, '문제 9건');

  if (full) {
    // a new paste after fixing starts over
    await page.click('#fixall');
    await srcIs(page, g.fixed);
    const pet = fixture('05-petition.txt');
    await paste(page, pet);
    await summaryHas(page, '문제 1건');
    assert.equal(await page.isDisabled('#reset'), true, 'a new document has nothing to go back to');
    // 민원 문서 모드
    assert.ok((await page.textContent('#groups')).includes('극존칭'));
    await page.check('#petition');
    await summaryHas(page, '고칠 곳을 찾지 못했어요.');
    await page.uncheck('#petition');
    await summaryHas(page, '문제 1건');
    // 쌍점 양쪽 띄움 허용
    await paste(page, fixture('10-colon-both.txt'));
    await summaryHas(page, '문제 5건');
    await page.check('#colon');
    await summaryHas(page, '고칠 곳을 찾지 못했어요.');
    await page.uncheck('#colon');
    // 본문 일부만 점검: no missing-끝 report
    await paste(page, '일시: 2026. 12. 9.(수) 15:00');
    await summaryHas(page, '문제 1건');
    await page.check('#fragment');
    await summaryHas(page, '고칠 곳을 찾지 못했어요.');
    await page.uncheck('#fragment');

    // pasted from the Hangul word processor: tabs and full-width spaces kept
    const hwp = fixture('09-hwp-paste.txt');
    assert.ok(hwp.includes('\t') && hwp.includes('　'));
    await paste(page, hwp);
    await summaryHas(page, '문제 9건');
    await page.click('#fixall');
    await srcIs(page, lf(G['09-hwp-paste.txt'].fixed));
    await page.click('#copy');
    await page.waitForFunction(() => window.__copied.length === 2);
    assert.equal(await page.evaluate(() => window.__copied[1]), lf(G['09-hwp-paste.txt'].fixed));

    // a problem left for a person
    await paste(page, fixture('03-items.txt'));
    await summaryHas(page, '문제 4건');
    await page.click('#fixall');
    await srcIs(page, G['03-items.txt'].fixed);
    await summaryHas(page, '문제 1건을 찾았어요. 읽어 보고 판단할 것 1건.');
    assert.equal(await page.textContent('#groups .item .manual'), '직접 판단');
    assert.ok((await page.textContent('#fix-status')).includes('직접 판단할 것 1건이 남았어요.'));

    // the sample
    await page.click('#sample');
    await summaryHas(page, '문제 20건');

    // amounts
    await page.click('#tab-amount');
    assert.equal(await page.isVisible('#panel-check'), false);
    await page.fill('#amt', '113,560');
    await page.waitForFunction(() => document.querySelector('#amt-text').textContent === '금113,560원(금일십일만삼천오백육십원)');
    await page.fill('#amt', '일억일만');
    await page.waitForFunction(() => document.querySelector('#amt-text').textContent === '금100,010,000원(금일억일만원)');
    assert.equal(await page.textContent('#amt-digits'), '100,010,000원');
    await page.click('#amt-copy');
    await page.waitForFunction(() => window.__copied.length === 3);
    assert.equal(await page.evaluate(() => window.__copied[2]), '금100,010,000원(금일억일만원)');
    await page.fill('#amt', '열 냥');
    await page.waitForSelector('#amt-error:not([hidden])');
    assert.ok((await page.textContent('#amt-error')).includes('금액으로 읽을 수 없어요'));
    if (SHOTS) await page.screenshot({ path: path.join(SHOTS, 'gongmun-amount.png') });

    // dates and times
    await page.click('#tab-datetime');
    await page.fill('#dt-in', '2026-12-09 오후 3시\n9시 30분 ~ 6:00 PM\n3시부터');
    await page.waitForFunction(() => document.querySelector('#dt-out').value === '2026. 12. 9.(수) 15:00\n09:30~18:00\n3시부터');
    const notes = await page.$$eval('#dt-notes li', (l) => l.map((x) => x.textContent));
    assert.ok(notes.some((n) => n.startsWith('‘3시’: ')) && notes.includes('요일 1개를 붙였어요.'), notes.join(' | '));
    await page.uncheck('#dt-weekday');
    await page.waitForFunction(() => document.querySelector('#dt-out').value.startsWith('2026. 12. 9. 15:00\n'));
    if (SHOTS) await page.screenshot({ path: path.join(SHOTS, 'gongmun-datetime.png') });
    // keyboard: arrows move between tabs
    await page.focus('#tab-datetime');
    await page.keyboard.press('ArrowRight');
    assert.equal(await page.getAttribute('#tab-check', 'aria-selected'), 'true');

    // the rule table
    assert.equal(await page.$$eval('#rules tr', (r) => r.length), 26);
    assert.ok((await page.textContent('#edition')).includes('2025 행정업무운영 편람'));
  }

  await context.close();
  assert.deepEqual(problems, [], 'console errors');
  assert.deepEqual(requests, [], 'network requests');
  return mode;
}

(async () => {
  // Chromium falls back to the name "download" for a Korean file name when the
  // process locale is not UTF-8 (a bare container's C locale)
  const browser = await chromium.launch({ env: { ...process.env, LANG: 'C.UTF-8', LC_ALL: 'C.UTF-8' } });
  let failed = 0;
  for (const [file, full] of [['gongmun.html', true], ['gongmun.artifact.html', false]]) {
    try {
      const t = Date.now();
      const mode = await run(browser, file, full);
      console.log(`e2e ${file}: ok (${full ? 'full' : 'paste, fix all, copy and viewer-save'} flow, engine in ${mode}, 0 network requests, ${Date.now() - t} ms)`);
    } catch (e) {
      failed++;
      console.log(`FAIL e2e ${file}\n  ` + String(e.stack || e).split('\n').slice(0, 8).join('\n  '));
    }
  }
  await browser.close();
  process.exit(failed ? 1 : 0);
})();
