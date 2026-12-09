// End-to-end in Chromium (Playwright): open each edition of dist/ from file://, drop CSV
// files in, read the diagnosis and the marked cells, download every kind of output and
// compare it with the CLI's byte for byte; switch a column to text and the encoding by
// hand; paste a table. Fails on any network request, console error or page error.
// usage: node e2e.mjs <dist dir> <csvfix binary> <fixtures dir> [screenshot dir]
import fs from 'node:fs';
import path from 'node:path';
import os from 'node:os';
import { execFileSync } from 'node:child_process';
import { createRequire } from 'node:module';
const require = createRequire(import.meta.url);
const { chromium } = require('playwright');

const [dist, cliArg, fixtures, shots] = process.argv.slice(2);
const cli = path.resolve(cliArg);
const tmp = fs.mkdtempSync(path.join(os.tmpdir(), 'csvfix-e2e-'));
const run = (args, cwd) => { try { execFileSync(cli, args, { stdio: 'pipe', cwd }); } catch (e) { if (e.status !== 1) throw new Error(String(e.stderr)); } };
// a UTF-8 locale, or Chromium on Linux names Korean downloads "download"
const browser = await chromium.launch({ env: { ...process.env, LANG: 'C.UTF-8', LC_ALL: 'C.UTF-8' } });
const results = [];
for (const edition of ['csvfix.html', 'csvfix.artifact.html']) {
  const ctx = await browser.newContext({ acceptDownloads: true, viewport: { width: 1200, height: 900 }, deviceScaleFactor: shots ? 2 : 1 });
  const page = await ctx.newPage();
  const requests = [], errors = [];
  page.on('request', (r) => { const u = r.url(); if (!u.startsWith('file:') && !u.startsWith('blob:') && !u.startsWith('data:')) requests.push(u); });
  page.on('console', (m) => { if (m.type() === 'error') errors.push(m.text()); });
  page.on('pageerror', (e) => errors.push(String(e)));
  await page.goto('file://' + path.resolve(dist, edition));
  const fx = (n) => path.join(fixtures, n);
  const download = async (want, args) => {
    const [dl] = await Promise.all([page.waitForEvent('download'), page.click('#get')]);
    const got = path.join(tmp, 'got');
    await dl.saveAs(got);
    const ref = path.join(tmp, 'want');
    run([...args, '-o', ref], fixtures);
    if (Buffer.compare(fs.readFileSync(got), fs.readFileSync(ref)) !== 0) throw new Error(`${edition} ${args.join(' ')}: download differs from the CLI`);
    if (dl.suggestedFilename() !== want) throw new Error(`file name ${dl.suggestedFilename()}, want ${want}`);
  };
  // 1. a UTF-8 file without BOM: Korean breaks, zeros and long numbers change
  await page.setInputFiles('#in', fx('customers-utf8.csv'));
  await page.waitForSelector('#out:not([hidden])');
  await page.waitForFunction(() => document.querySelector('#headline').textContent.length > 0);
  const headline = await page.textContent('#headline');
  if (!headline.includes('한글이 깨지고')) throw new Error('headline: ' + headline);
  const marked = await page.$$eval('#sheet td.chg-b', (t) => t.length);
  if (marked < 20) throw new Error('marked cells: ' + marked);
  if (shots && edition === 'csvfix.html') await page.screenshot({ path: path.join(shots, 'before.png'), fullPage: true });
  await download('customers-utf8.xlsx', ['convert', 'customers-utf8.csv']);
  for (const [t, name] of [['excel-csv', 'customers-utf8 (엑셀용).csv'], ['legacy-csv', 'customers-utf8 (옛 프로그램용).csv'], ['web-csv', 'customers-utf8 (UTF-8).csv']]) {
    await page.check(`input[name=target][value=${t}]`);
    await page.waitForFunction((n) => document.querySelector('#get-name').textContent.includes(n), name);
    await download(name, ['convert', '--to', t, 'customers-utf8.csv']);
  }
  // formula guard on the Excel CSV
  await page.check('input[name=target][value=excel-csv]');
  await page.check('#opt-guard');
  await page.waitForFunction(() => document.querySelector('#facts').textContent.includes("'를 붙여"));
  await download('customers-utf8 (엑셀용).csv', ['convert', '--to', 'excel-csv', '--formula-guard', 'customers-utf8.csv']);
  await page.uncheck('#opt-guard');
  // after view, then keep column F as text by hand
  await page.check('input[name=target][value=xlsx]');
  await page.click('#view-after');
  await page.waitForSelector('#sheet td.chg-a');
  if (shots && edition === 'csvfix.html') await page.screenshot({ path: path.join(shots, 'after.png'), fullPage: true });
  await page.click('#view-before');
  await page.click('.colbtn[data-c="5"]');
  await page.waitForSelector('.colbtn[data-c="5"][aria-pressed="true"]');
  await download('customers-utf8.xlsx', ['convert', '--text-cols', 'B,C,D,E,F', 'customers-utf8.csv']);
  // 2. several files: one workbook
  await page.setInputFiles('#in', [fx('customers-cp949.csv'), fx('tabs.tsv'), fx('semicolon.csv')]);
  await page.waitForFunction(() => document.querySelectorAll('#files button').length === 3);
  await page.click('#files button[data-i="1"]');
  await page.waitForFunction(() => document.querySelector('#file-line').textContent.startsWith('tabs.tsv'));
  await download('customers-cp949 외 2개.xlsx', ['convert', 'customers-cp949.csv', 'tabs.tsv', 'semicolon.csv']);
  // 3. reading options by hand: read the CP949 file as UTF-8 (broken), then back
  await page.setInputFiles('#in', fx('customers-cp949.csv'));
  await page.waitForFunction(() => document.querySelector('#file-line').textContent.startsWith('customers-cp949'));
  await page.click('details.tech summary');
  await page.selectOption('#f-encoding', 'utf-8');
  await page.waitForFunction(() => document.querySelector('#facts').textContent.includes('읽을 수 없는 글자'));
  await download('customers-cp949.xlsx', ['convert', '--encoding', 'utf-8', 'customers-cp949.csv']);
  await page.selectOption('#f-encoding', '');
  // 4. pasted from Excel (tab-separated)
  await page.click('#paste-open');
  await page.fill('#paste', '이름\t전화번호\n김\t01012345678\n');
  await page.click('#paste-go');
  await page.waitForFunction(() => document.querySelector('#file-line').textContent.startsWith('붙여넣은 표.csv'));
  const pasted = await page.textContent('#facts');
  if (!pasted.includes('맨 앞의 0이 사라져요')) throw new Error('paste: ' + pasted);
  if (requests.length) throw new Error(`${edition}: network requests: ${requests.join(' ')}`);
  if (errors.length) throw new Error(`${edition}: console errors: ${errors.join(' | ')}`);
  results.push(`${edition}: ${marked} cells marked, 9 downloads = CLI bytes`);
  await ctx.close();
}
await browser.close();
fs.rmSync(tmp, { recursive: true });
console.log(`csvfix app e2e (Chromium, file://): ${results.join('; ')}; several files, hand-picked columns and encoding, paste ok; 0 network requests, 0 console errors`);
