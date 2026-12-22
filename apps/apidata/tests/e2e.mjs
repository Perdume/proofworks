// End-to-end in Chromium (Playwright): open each edition of dist/ from file://, drop three
// pages of one request and download both kinds of file, leave a column out and keep one as
// text, lay out arrays inside a record (joined, exploded), pick another record list or the
// whole document, save more columns than Excel has and text Excel would run, paste an answer,
// read an EUC-KR answer and an API error, paste what the browser shows, drop a folder; every
// download is compared with the CLI byte for byte. Fails on any network request, console error
// or page error.
// usage: node e2e.mjs <dist dir> <apidata binary> <fixtures dir> [screenshot dir]
import fs from 'node:fs';
import path from 'node:path';
import os from 'node:os';
import { execFileSync } from 'node:child_process';
import { createRequire } from 'node:module';
import { pathToFileURL } from 'node:url';
const require = createRequire(import.meta.url);
const { chromium } = require('playwright');

const [dist, cliArg, fixtures, shots] = process.argv.slice(2);
const cli = path.resolve(cliArg);
const tmp = fs.mkdtempSync(path.join(os.tmpdir(), 'apidata-e2e-'));
// the page sorts the files it is given like this (page 2 before page 10)
const byPage = new Intl.Collator('ko', { numeric: true }).compare;
const folder = (s) => path.join(fixtures, s, 'in');
const names = (dir) => fs.readdirSync(dir).sort(byPage);
// the CLI in the files' folder, so the names it records match the page's
const cliConvert = (dir, opts, out) => {
  try { execFileSync(cli, ['convert', '--opts', JSON.stringify(opts), '-o', out, ...names(dir)], { cwd: dir, stdio: 'pipe' }); }
  catch (e) { if (e.status !== 1) throw new Error(String(e.stderr)); }
};

// an answer with two record lists, and a pasted one
const twoLists = path.join(tmp, 'two');
fs.mkdirSync(twoLists);
fs.writeFileSync(path.join(twoLists, '두목록.json'), JSON.stringify({
  currentCount: 3,
  data: [{ 시설명: '가 도서관', 좌석: 120 }, { 시설명: '나 도서관', 좌석: 80 }, { 시설명: '다 도서관', 좌석: 45 }],
  codes: [{ code: '01', name: '공공' }, { code: '02', name: '작은' }],
  page: 1, perPage: 10, totalCount: 3,
}));
// one library and its opening hours: a list, and values beside it
const library = path.join(tmp, 'library');
fs.mkdirSync(library);
fs.writeFileSync(path.join(library, '도서관.json'), JSON.stringify({
  id: '0001', name: '가 도서관', hours: [{ day: '월', open: '0900' }, { day: '화', open: '1000' }], tel: '02-0000-0000',
}));
// text that Excel runs as a formula when it opens a CSV
const formula = path.join(tmp, 'formula');
fs.mkdirSync(formula);
fs.writeFileSync(path.join(formula, '연락처.json'), JSON.stringify([{ 기관: '가 도서관', 전화: '+82-2-0000-0000', 메모: '=1+1' }]));
// more columns than an Excel sheet has (16,384)
const wide = path.join(tmp, 'wide');
fs.mkdirSync(wide);
fs.writeFileSync(path.join(wide, '넓은 표.json'), JSON.stringify([Object.fromEntries(Array.from({ length: 16390 }, (_, i) => [`f${i}`, `가${i}`]))]));
const pasteText = fs.readFileSync(path.join(folder('weather'), names(folder('weather'))[0]), 'utf8').replace(/\r\n?/g, '\n');
const pasted = path.join(tmp, 'pasted');
fs.mkdirSync(pasted);
fs.writeFileSync(path.join(pasted, '붙여넣기 1.json'), pasteText);

// a UTF-8 locale, or Chromium on Linux cannot open Korean file names and names downloads "download"
const browser = await chromium.launch({ env: { ...process.env, LANG: 'C.UTF-8', LC_ALL: 'C.UTF-8' } });
let downloads = 0;
for (const edition of ['apidata.html', 'apidata.artifact.html']) {
  const ctx = await browser.newContext({ acceptDownloads: true, viewport: { width: 1200, height: 900 }, deviceScaleFactor: shots ? 2 : 1 });
  const page = await ctx.newPage();
  const requests = [], errors = [];
  page.on('request', (r) => { const u = r.url(); if (!u.startsWith('file:') && !u.startsWith('blob:') && !u.startsWith('data:')) requests.push(u); });
  page.on('console', (m) => { if (m.type() === 'error') errors.push(m.text()); });
  page.on('pageerror', (e) => errors.push(String(e)));
  await page.goto('file://' + path.resolve(dist, edition));
  const settle = async (sel, text) => page.waitForFunction(([s, t]) => document.querySelector(s).textContent.includes(t), [sel, text], { timeout: 20000 });
  const download = async (dir, opts, want, said = '저장했어요') => {
    const [dl] = await Promise.all([page.waitForEvent('download'), page.click('#get')]);
    const got = path.join(tmp, 'got');
    await dl.saveAs(got);
    const ref = path.join(tmp, 'want');
    fs.rmSync(ref, { force: true });
    cliConvert(dir, { target: 'xlsx', ...opts }, ref);
    if (Buffer.compare(fs.readFileSync(got), fs.readFileSync(ref)) !== 0) throw new Error(`${edition} ${dir} ${JSON.stringify(opts)}: download differs from the CLI`);
    if (dl.suggestedFilename() !== want) throw new Error(`file name ${dl.suggestedFilename()}, want ${want}`);
    await settle('#status', said);
    downloads++;
  };
  const drop = async (dir) => {
    if (await page.isVisible('#clear')) await page.click('#clear');
    await page.setInputFiles('#in', names(dir).map((n) => path.join(dir, n)));
    await page.waitForSelector('#out:not([hidden])');
    await page.waitForFunction(() => document.querySelector('#headline').textContent, null, { timeout: 20000 });
  };
  const card = (name) => page.locator('.col', { has: page.locator('.cname', { hasText: new RegExp(`^${name.replace(/[.[\]]/g, '\\$&')}$`) }) });

  // 1. three XML pages of one request: one table, numbers and codes told apart
  const apt = folder('apt-pages');
  await drop(apt);
  await settle('#headline', '파일 3개에서 8건을 찾았어요');
  await settle('#result-line', '8줄 × 16열');
  if ((await page.locator('#pages tbody tr').count()) !== 3) throw new Error('pages table');
  if (!(await card('sggCd').textContent()).includes('글자')) throw new Error('sggCd should stay text');
  if (!(await card('dealAmount').textContent()).includes('숫자')) throw new Error('dealAmount should be a number');
  if (shots && edition === 'apidata.html') await page.screenshot({ path: path.join(shots, 'pages.png'), fullPage: true });
  await download(apt, {}, '아파트매매_p1 외 2개.xlsx');
  await page.check('input[name=target][value=csv]');
  await settle('#get-name', '.csv');
  await settle('#facts', '앞자리 0이나 긴 번호');
  await download(apt, { target: 'csv' }, '아파트매매_p1 외 2개.csv');
  await page.check('input[name=target][value=xlsx]');
  await settle('#get-name', '.xlsx');
  // leave a column out, keep a number column as text, bring the column back
  await card('rgstDate').locator('[data-act=drop]').click();
  await settle('#result-line', '× 15열');
  await card('buildYear').locator('[data-act=text]').click();
  await page.waitForFunction(() => [...document.querySelectorAll('.col')].some((c) => c.querySelector('.cname').textContent === 'buildYear' && c.querySelector('[data-act=text]').getAttribute('aria-pressed') === 'true'));
  await download(apt, { drops: ['rgstDate'], as_text: ['buildYear'] }, '아파트매매_p1 외 2개.xlsx');
  await page.click('#dropped [data-act=undrop]');
  await settle('#result-line', '× 16열');

  // 2. arrays inside a record: a column per element, joined, a row per element
  const fest = folder('festivals');
  await drop(fest);
  await page.waitForSelector('#arrays-step:not([hidden])');
  await settle('#result-line', '3줄 × 11열');
  await download(fest, {}, '행사목록.xlsx');
  await page.fill('#join-sep', ' | ');
  await settle('#result-line', '3줄 × 8열');
  await download(fest, { arrays: 'join', join: ' | ' }, '행사목록.xlsx');
  await page.check('input[name=arrays][value=explode]');
  await settle('#headline', '7줄로 펼침');
  await download(fest, { arrays: 'explode' }, '행사목록.xlsx');

  // 3. another record list of the same answer
  await drop(twoLists);
  await page.waitForSelector('#path-step:not([hidden])');
  await settle('#result-line', '3줄 × 2열');
  await page.selectOption('#path', 'codes');
  await settle('#result-line', '2줄 × 2열');
  await download(twoLists, { path: 'codes' }, '두목록.xlsx');
  // what the list leaves out is named, and the whole document holds it
  await drop(library);
  await page.waitForSelector('#path-step:not([hidden])', { timeout: 5000 });
  await settle('#facts', 'id, name, tel');
  await page.selectOption('#path', '$');
  await page.check('input[name=arrays][value=explode]');
  await settle('#result-line', '2줄 × 5열');
  if ((await page.textContent('#facts')).includes('목록(')) throw new Error('nothing is left out of the whole document');
  await download(library, { path: '$', arrays: 'explode' }, '도서관.xlsx');

  // more than Excel holds: said before saving and after, and never a plain "saved"
  await drop(wide);
  await settle('#facts', '열 6개(값 6개)');
  await download(wide, {}, '넓은 표.xlsx', '저장했지만');
  await settle('#status', '열 6개(값 6개)');
  await page.check('input[name=target][value=csv]');
  await settle('#get-name', '.csv');
  if ((await page.textContent('#facts')).includes('한도')) throw new Error('a CSV has no such limit');
  await download(wide, { target: 'csv' }, '넓은 표.csv');

  // what a CSV would run is marked, and said before saving; a workbook holds it as written
  await drop(formula);
  await settle('#result-line', '1줄 × 3열');
  if ((await page.textContent('#facts')).includes('수식')) throw new Error('a workbook runs no text');
  await page.check('input[name=target][value=csv]');
  await settle('#facts', '글자 2칸은 앞에');
  await download(formula, { target: 'csv' }, '연락처.csv');
  if (!fs.readFileSync(path.join(tmp, 'got'), 'utf8').endsWith("가 도서관,'+82-2-0000-0000,'=1+1\r\n")) throw new Error('formulas in the CSV');

  // 4. an API error next to a good page: explained, and the good page still converts
  const err = folder('page-error');
  await drop(err);
  await settle('#headline', '읽지 못한 파일 1개');
  await settle('#facts', '1초');
  await settle('#pages', 'API 오류 23');
  if (shots && edition === 'apidata.html') await page.screenshot({ path: path.join(shots, 'error.png'), fullPage: true });
  await download(err, {}, '버스도착_1 외 1개.xlsx');

  // 5. an old-style (EUC-KR) answer
  const euc = folder('euc-kr');
  await drop(euc);
  await settle('#pages', 'EUC-KR');
  await settle('#sheet', '똠');
  await download(euc, {}, '측정소별_실시간.xlsx');

  // 6. an answer copied from the browser and pasted
  await page.click('#clear');
  await page.click('#paste-open');
  await page.fill('#paste', pasteText);
  await page.click('#paste-go');
  await page.waitForSelector('#out:not([hidden])');
  await settle('#file-line', '붙여넣기 1.json');
  await settle('#result-line', '6줄 × 8열');
  await download(pasted, {}, '붙여넣기 1.xlsx');
  // Chromium shows XML rearranged under a line of English: a copy of that is told apart, and
  // a copy of the source view, which the page asks for, is the answer itself
  const view = await ctx.newPage();
  const copy = async (url) => { await view.goto(url); return view.evaluate(() => { getSelection().selectAllChildren(document.documentElement); return getSelection().toString(); }); };
  const [p1, p2] = names(apt).map((n) => path.resolve(apt, n));
  for (const [scheme, where, said] of [['', '#facts', 'Ctrl+U(소스 보기)'], ['view-source:', '#headline', '3건을 찾았어요']]) {
    await page.click('#clear');
    await page.click('#paste-open');
    if (!(await page.textContent('#paste-box')).includes('Ctrl+U')) throw new Error('the paste box should say what to copy');
    await page.fill('#paste', await copy(scheme + pathToFileURL(p1).href));
    await page.click('#paste-go');
    await settle(where, said);
  }
  await view.close();

  // 7. a folder cannot be read: named, and the files dropped with it are read
  const cdp = await ctx.newCDPSession(page);
  for (const [dropped, headline] of [[[p1, twoLists, p2], '파일 2개에서 6건'], [[twoLists], '읽은 파일이 없어요']]) {
    await page.click('#clear');
    await page.locator('#drop').scrollIntoViewIfNeeded();
    const box = await page.locator('#drop').boundingBox();
    const at = { x: box.x + box.width / 2, y: box.y + box.height / 2, data: { items: [], files: dropped, dragOperationsMask: 1 } };
    for (const type of ['dragEnter', 'dragOver', 'drop']) await cdp.send('Input.dispatchDragEvent', { type, ...at });
    await settle('#headline', headline);
    await settle('#facts', '읽지 못해 뺐어요: two.');
  }
  if (await page.isEnabled('#get')) throw new Error('nothing was read, so there is nothing to get');

  if (requests.length) throw new Error(`${edition}: network requests ${requests.join(', ')}`);
  if (errors.length) throw new Error(`${edition}: console errors ${errors.join(' | ')}`);
  await ctx.close();
}
await browser.close();
fs.rmSync(tmp, { recursive: true, force: true });
console.log(`apidata e2e: both editions from file://, ${downloads} downloads = CLI bytes (pages, both targets, drop and text, joined and exploded arrays, another list, the whole document, more columns than Excel has, formulas, an API error, EUC-KR, a paste; a copied browser view and a folder told apart), 0 network requests, 0 console errors`);
