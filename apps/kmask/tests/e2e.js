// Browser test of the committed pages, opened from disk (file://) in Chromium:
// paste -> review -> mask (three styles) -> download -> restore, a CP949 CSV
// file through the file picker, the table file saved and loaded again, and
// zero network requests throughout. Expected text comes from golden.json.
//
//   node apps/kmask/tests/e2e.js            (needs require('playwright'))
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
const enc = new TextEncoder();
const BOM = Buffer.from([0xef, 0xbb, 0xbf]);
const SHOTS = process.env.KMASK_SHOTS; // directory for screenshots, optional

// what masking `next` gives after `prev` in the same tab: each kind's numbers
// continue after prev's (no value is shared between the two fixtures)
function continued(prev, next) {
  const rows = (t) => t.trim().split('\n').slice(1).map((l) => l.split('\t'));
  const last = {};
  for (const [kind, n] of rows(prev.tokens)) last[kind] = Math.max(last[kind] || 0, +n);
  const shift = (kind, n) => (last[kind] || 0) + n;
  const LABEL = { name: '이름', phone: '전화번호', rrn: '주민번호', address: '주소', email: '이메일' };
  const byLabel = Object.fromEntries(Object.entries(LABEL).map(([k, v]) => [v, k]));
  const text = next.token.replace(/\[([^\]_]+)_(\d+)\]/g, (m, l, n) => '[' + l + '_' + shift(byLabel[l], +n) + ']');
  const table = prev.tokens + rows(next.tokens).map(([kind, n, v]) => kind + '\t' + shift(kind, +n) + '\t' + v + '\n').join('');
  return { text, table };
}

async function download(page, selector) {
  const [dl] = await Promise.all([page.waitForEvent('download'), page.click(selector)]);
  return { name: dl.suggestedFilename(), bytes: fs.readFileSync(await dl.path()) };
}
// a textarea's value turns CRLF into LF; the downloads keep the bytes
const outIs = (page, sel, text) =>
  page.waitForFunction(([s, t]) => document.querySelector(s).value === t, [sel, text.replace(/\r\n/g, '\n')]);

async function run(browser, file, full) {
  const url = pathToFileURL(path.join(APP, 'dist', file)).href;
  const context = await browser.newContext({ acceptDownloads: true, locale: 'ko-KR' });
  const requests = [];
  const problems = [];
  context.on('request', (r) => { if (r.url() !== url && !/^(blob|data):/.test(r.url())) requests.push(r.url()); });
  const page = await context.newPage();
  page.on('pageerror', (e) => problems.push('pageerror: ' + e.message));
  page.on('console', (m) => { if (m.type() === 'error' || m.type() === 'warning') problems.push(m.type() + ': ' + m.text()); });
  await page.goto(url);
  await page.evaluate(() => window.kmask.engine.ready);
  const mode = await page.evaluate(() => window.kmask.engine.mode);
  assert.equal(mode, 'worker', 'the engine runs in a Web Worker');

  // paste
  const memo = G['memo.txt'];
  await page.fill('#src', memo.text);
  await outIs(page, '#out', memo.token);
  const chips = await page.$$eval('#chips .chip', (cs) => cs.map((c) => c.textContent));
  assert.ok(chips.length >= 10, 'chips: ' + chips.join(' | '));
  assert.equal(await page.isVisible('#filebox'), false, 'no file box for pasted text');
  const marks = await page.$$eval('#preview mark.on', (ms) => ms.length);
  assert.equal(marks, memo.mask.length);
  if (SHOTS) await page.screenshot({ path: path.join(SHOTS, file + '-paste.png'), fullPage: true });

  // styles
  await page.check('input[name=style][value=partial]');
  await outIs(page, '#out', memo.partial);
  await page.check('input[name=style][value=full]');
  await outIs(page, '#out', memo.full);
  await page.check('input[name=style][value=token]');
  await outIs(page, '#out', memo.token);

  // a category off and on, one item off
  await page.click('#chips .chip.k-name');
  await page.waitForFunction(() => document.querySelector('#out').value.includes('예금주 홍길동'));
  await page.click('#chips .chip.k-name');
  await outIs(page, '#out', memo.token);
  await page.click('#preview mark.k-plate');
  await page.waitForFunction(() => document.querySelector('#out').value.includes('차량 12가3456'));
  await page.click('#preview mark.k-plate');
  await outIs(page, '#out', memo.token);

  // restore an AI answer with this tab's table
  const reply = '요약: 【이름_1】 고객님(［주민번호 1］)께 [ 전화번호_1 ]로 연락드리겠습니다.';
  await page.fill('#reply', reply);
  await page.waitForFunction(() => document.querySelector('#restored').value.includes('홍길동 고객님(900101-1234568)께 010-2345-6789로'));
  await page.fill('#reply', memo.token);
  await outIs(page, '#restored', memo.text);
  if (full) {
    const masked = await download(page, '#download');
    assert.equal(masked.name, '가린글.txt');
    assert.ok(masked.bytes.equals(Buffer.from(enc.encode(memo.token))), 'masked download bytes');
    const back = await download(page, '#download2');
    assert.ok(back.bytes.equals(Buffer.from(enc.encode(memo.text))), 'restored download bytes');
  }
  if (SHOTS) await page.screenshot({ path: path.join(SHOTS, file + '-restore.png'), fullPage: true });

  if (full) {
    // a CP949 CSV through the file picker, saved as UTF-8 with BOM for Excel
    const csv = G['customers.cp949.csv'];
    await page.setInputFiles('#file', path.join(FIX, 'customers.cp949.csv'));
    // one table per tab: the CSV continues the memo's numbering
    const csvToken = continued(memo, csv);
    await outIs(page, '#out', csvToken.text);
    // an answer about the memo still restores to the memo's values
    await page.fill('#reply', memo.token);
    await outIs(page, '#restored', memo.text);
    const note = await page.textContent('#fnote');
    assert.ok(note.includes('CP949'), note);
    const masked = await download(page, '#download');
    assert.equal(masked.name, 'customers.cp949_가림.csv');
    assert.ok(masked.bytes.equals(Buffer.concat([BOM, Buffer.from(enc.encode(csvToken.text))])), 'csv download bytes');
    const table = await download(page, '#savetable');
    assert.equal(table.name, '대응표_customers.cp949.kmask.txt');
    assert.equal(table.bytes.toString('utf8'), csvToken.table);
    if (SHOTS) await page.screenshot({ path: path.join(SHOTS, file + '-csv.png'), fullPage: true });

    // UTF-16 TSV
    const tsv = G['contacts.utf16.tsv'];
    await page.click('#clearfile');
    await page.setInputFiles('#file', path.join(FIX, 'contacts.utf16.tsv'));
    await page.waitForFunction(() => document.querySelector('#out').value.startsWith('이름\t연락처'));
    const tsvOut = await page.inputValue('#out');
    assert.ok(!/한수민|010-7777-8888|sumin\.han/.test(tsvOut), tsvOut);

    // a new tab: the table lives only in memory, so load the saved file
    const fresh = await context.newPage();
    fresh.on('pageerror', (e) => problems.push('pageerror: ' + e.message));
    await fresh.goto(url);
    await fresh.evaluate(() => window.kmask.engine.ready);
    const tfile = path.join(require('node:os').tmpdir(), 'kmask-e2e-table.txt');
    fs.writeFileSync(tfile, table.bytes);
    await fresh.setInputFiles('#tablefile', tfile);
    const entries = csvToken.table.trim().split('\n').length - 1;
    await fresh.waitForFunction((n) => document.querySelector('#table-status').textContent.includes('불러온 대응표(' + n + '개)'), entries);
    await fresh.fill('#reply', csvToken.text + memo.token);
    await outIs(fresh, '#restored', csv.text + memo.text);
  }

  if (!full) {
    // the artifact viewer: <a download> is blocked, claude.use('downloads') saves
    const viewer = await context.newPage();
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
    await viewer.evaluate(() => window.kmask.engine.ready);
    await viewer.fill('#src', memo.text);
    await outIs(viewer, '#out', memo.token);
    await viewer.click('#download');
    await viewer.waitForFunction(() => window.__saved.length === 1);
    const saved = await viewer.evaluate(() => window.__saved[0]);
    assert.equal(saved.filename, '가린글.txt');
    assert.ok(Buffer.from(saved.bytes).equals(Buffer.from(enc.encode(memo.token))), 'saved bytes');
    await viewer.evaluate(() => { window.__decline = true; });
    await viewer.click('#savetable');
    await viewer.waitForFunction(() => document.querySelector('#mask-status').textContent === '저장을 취소했어요.');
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
  for (const [file, full] of [['kmask.html', true], ['kmask.artifact.html', false]]) {
    try {
      const t = Date.now();
      const mode = await run(browser, file, full);
      console.log(`e2e ${file}: ok (${full ? 'full' : 'paste and viewer-save'} flow, engine in ${mode}, 0 network requests, ${Date.now() - t} ms)`);
    } catch (e) {
      failed++;
      console.log(`FAIL e2e ${file}\n  ` + String(e.stack || e).split('\n').slice(0, 8).join('\n  '));
    }
  }
  await browser.close();
  process.exit(failed ? 1 : 0);
})();
