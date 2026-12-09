// End-to-end in Chromium (Playwright): open each edition of dist/ from file://, drop twenty
// files, join the suggested columns, download, and compare with the CLI byte for byte; then
// the other ways to edit columns (the "합치기" list, dragging a card onto another, leaving a
// column out, renaming), the options, another sheet choice and a header row picked by hand.
// Fails on any network request, console error or page error.
// usage: node e2e.mjs <dist dir> <sheetmerge binary> <fixtures dir> [screenshot dir]
import fs from 'node:fs';
import path from 'node:path';
import os from 'node:os';
import { execFileSync } from 'node:child_process';
import { createRequire } from 'node:module';
const require = createRequire(import.meta.url);
const { chromium } = require('playwright');

const [dist, cliArg, fixtures, shots] = process.argv.slice(2);
const cli = path.resolve(cliArg);
const tmp = fs.mkdtempSync(path.join(os.tmpdir(), 'sheetmerge-e2e-'));
const byName = (a, b) => (a < b ? -1 : a > b ? 1 : 0);
const inputs = (s) => fs.readdirSync(path.join(fixtures, s, 'in')).sort(byName).map((n) => path.join(fixtures, s, 'in', n));
const cliMerge = (s, opts, out) => {
  try { execFileSync(cli, ['merge', '--opts', JSON.stringify(opts), '-o', out, ...inputs(s)], { stdio: 'pipe' }); }
  catch (e) { if (e.status !== 1) throw new Error(String(e.stderr)); }
};
// a UTF-8 locale, or Chromium on Linux cannot open Korean file names and names downloads "download"
const browser = await chromium.launch({ env: { ...process.env, LANG: 'C.UTF-8', LC_ALL: 'C.UTF-8' } });
let downloads = 0;
for (const edition of ['sheetmerge.html', 'sheetmerge.artifact.html']) {
  const ctx = await browser.newContext({ acceptDownloads: true, viewport: { width: 1200, height: 900 }, deviceScaleFactor: shots ? 2 : 1 });
  const page = await ctx.newPage();
  const requests = [], errors = [];
  page.on('request', (r) => { const u = r.url(); if (!u.startsWith('file:') && !u.startsWith('blob:') && !u.startsWith('data:')) requests.push(u); });
  page.on('console', (m) => { if (m.type() === 'error') errors.push(m.text()); });
  page.on('pageerror', (e) => errors.push(String(e)));
  await page.goto('file://' + path.resolve(dist, edition));
  const settle = async (text) => page.waitForFunction((t) => document.querySelector('#result-line').textContent.includes(t), text, { timeout: 20000 });
  const download = async (scenario, opts, want) => {
    const [dl] = await Promise.all([page.waitForEvent('download'), page.click('#get')]);
    const got = path.join(tmp, 'got');
    await dl.saveAs(got);
    const ref = path.join(tmp, 'want');
    cliMerge(scenario, opts, ref);
    if (Buffer.compare(fs.readFileSync(got), fs.readFileSync(ref)) !== 0) throw new Error(`${edition} ${scenario} ${JSON.stringify(opts)}: download differs from the CLI`);
    if (dl.suggestedFilename() !== want) throw new Error(`file name ${dl.suggestedFilename()}, want ${want}`);
    downloads++;
  };
  const drop = async (scenario) => {
    if (await page.isVisible('#clear')) await page.click('#clear');
    await page.setInputFiles('#in', inputs(scenario));
    await page.waitForSelector('#out:not([hidden])');
    await page.waitForFunction(() => document.querySelector('#sheet tbody tr'), null, { timeout: 20000 });
  };
  const join = { joins: [['연락처', '전화번호']] };

  // 1. twenty branch files: a title row in some, CP949 and UTF-8, 전화번호 in one, a total row
  await drop('many');
  const headline = await page.textContent('#headline');
  if (!headline.includes('표 20개')) throw new Error('headline: ' + headline);
  await page.waitForSelector('.sug');
  if (shots && edition === 'sheetmerge.html') await page.screenshot({ path: path.join(shots, 'plan.png'), fullPage: true });
  if (edition === 'sheetmerge.html') {
    await page.click('.sug [data-sj="0"]');
  } else {
    // the keyboard way: the 전화번호 card's "합치기" list
    const card = page.locator('.col', { has: page.locator('.cname', { hasText: /^전화번호$/ }) });
    await card.locator('select').selectOption({ label: '→ 연락처' });
  }
  await settle('합치면 61줄 × 7열');
  if (await page.locator('.sug').count()) throw new Error('suggestion still shown after joining');
  if (shots && edition === 'sheetmerge.html') await page.screenshot({ path: path.join(shots, 'result.png'), fullPage: true });
  await download('many', { sheets: 'first', ...join }, '합친 표 (20개 파일).xlsx');
  await page.check('input[name=target][value=legacy-csv]');
  await page.waitForFunction(() => document.querySelector('#get-name').textContent.includes('옛 프로그램용'));
  await download('many', { sheets: 'first', ...join, target: 'legacy-csv' }, '합친 표 (20개 파일) (옛 프로그램용).csv');
  await page.check('input[name=target][value=xlsx]');

  // 2. leave a column out, rename one, no source column, duplicates removed, totals kept
  await page.locator('.col', { has: page.locator('.cname', { hasText: /^수량$/ }) }).locator('[data-drop]').click();
  await page.locator('.col .cname', { hasText: /^금액$/ }).click();
  await page.fill('.col input.rename', '매출');
  await page.press('.col input.rename', 'Enter');
  await page.uncheck('#opt-source');
  await page.check('#opt-dedupe');
  await page.uncheck('#opt-total');
  await settle('× 5열');
  await download('many', { sheets: 'first', ...join, drops: ['수량'], renames: [['금액', '매출']], source_col: false, dedupe: true, skip_total: false }, '합친 표 (20개 파일).xlsx');
  await page.check('#opt-source');
  await page.check('#opt-total');
  await page.uncheck('#opt-dedupe');

  // 3. a card dragged onto another (the drag events a browser sends)
  await drop('branches');
  await page.evaluate(() => {
    const cards = [...document.querySelectorAll('.col')];
    const card = (n) => cards.find((c) => c.querySelector('.cname').textContent === n);
    const dt = new DataTransfer();
    card('전화번호').dispatchEvent(new DragEvent('dragstart', { bubbles: true, cancelable: true, dataTransfer: dt }));
    const over = new DragEvent('dragover', { bubbles: true, cancelable: true, dataTransfer: dt });
    card('연락처').querySelector('.meta').dispatchEvent(over);
    if (!over.defaultPrevented) throw new Error('dragover not accepted');
    card('연락처').querySelector('.meta').dispatchEvent(new DragEvent('drop', { bubbles: true, cancelable: true, dataTransfer: dt }));
  });
  await settle('합치면 9줄 × 9열');
  await download('branches', { sheets: 'first', ...join }, '합친 표 (4개 파일).xlsx');
  // a column dragged onto one a table already has is refused
  const refused = await page.evaluate(() => {
    const cards = [...document.querySelectorAll('.col')];
    const card = (n) => cards.find((c) => c.querySelector('.cname').textContent === n);
    const dt = new DataTransfer();
    card('수량').dispatchEvent(new DragEvent('dragstart', { bubbles: true, cancelable: true, dataTransfer: dt }));
    const over = new DragEvent('dragover', { bubbles: true, cancelable: true, dataTransfer: dt });
    card('금액').querySelector('.meta').dispatchEvent(over);
    card('수량').dispatchEvent(new DragEvent('dragend', { bubbles: true }));
    return !over.defaultPrevented;
  });
  if (!refused) throw new Error('joining two columns of one table was offered');

  // 4. every sheet of a workbook, and a header row picked by hand
  await drop('months');
  await page.check('input[name=sheets][value=all]');
  await settle('합치면 4줄 × 7열');
  await download('months', { sheets: 'all' }, '합친 표 (1개 파일).xlsx');
  await page.selectOption('#picks select[data-s="0"]', '1');
  await settle('합치면 3줄');
  await download('months', { sheets: 'all', header_rows: [[0, 0, 1]] }, '합친 표 (1개 파일).xlsx');

  // 5. the same-name sheets and an archive
  await drop('same-sheet');
  await page.check('input[name=sheets][value=same]');
  await settle('합치면 5줄');
  await download('same-sheet', { sheets: 'same' }, '합친 표 (3개 파일).xlsx');
  await drop('archive');
  await settle('합치면 4줄');
  if (!(await page.textContent('#sheet')).includes('서울.csv')) throw new Error('archive: CP949 name not shown');
  await download('archive', {}, '합친 표 (3개 파일).xlsx');

  if (requests.length) throw new Error(`${edition}: network requests ${requests.join(', ')}`);
  if (errors.length) throw new Error(`${edition}: console errors ${errors.join(' | ')}`);
  await ctx.close();
}
await browser.close();
fs.rmSync(tmp, { recursive: true, force: true });
console.log(`sheetmerge e2e: both editions from file://, 20 files dropped, ${downloads} downloads = CLI bytes, 0 network requests, 0 console errors`);
