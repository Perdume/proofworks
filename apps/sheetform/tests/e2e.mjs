// End-to-end in Chromium (Playwright), both editions from file://:
//   1. drop the order sheet (shape a) and the courier's blank form; the suggested matches
//      appear; finish the matching by hand (trim, option joined, fixed value, required
//      columns, a row filter for cancelled orders) the way a person would;
//   2. download: the file equals the CLI's output for the fixture recipe a-invoice, byte
//      for byte; save the recipe in the browser and export it as a file;
//   3. reload, pick the saved recipe, drop only the next day's order sheet, download: equal
//      to the CLI's output with the exported recipe;
//   4. import the b-upload recipe file, drop the CP949 legacy CSV, download the CP949 CSV:
//      equal to the CLI's output;
//   0 network requests, 0 console errors, 0 page errors.
// usage: node e2e.mjs <dist dir> <sheetform binary> <fixtures dir> [screenshot dir]
import fs from 'node:fs';
import path from 'node:path';
import os from 'node:os';
import { execFileSync } from 'node:child_process';
import { createRequire } from 'node:module';
const require = createRequire(import.meta.url);
const { chromium } = require('playwright');

const [dist, cli, fixtures, shots] = process.argv.slice(2);
const F = (p) => path.join(fixtures, p);
const tmp = fs.mkdtempSync(path.join(os.tmpdir(), 'sheetform-e2e-'));
const cliOut = (src, recipe, name) => {
  const out = path.join(tmp, name);
  execFileSync(cli, ['convert', src, recipe, '-o', out], { stdio: 'pipe' });
  return fs.readFileSync(out);
};
const browser = await chromium.launch({ env: { ...process.env, LANG: 'C.UTF-8', LC_ALL: 'C.UTF-8' } });
const results = [];
for (const edition of ['sheetform.html', 'sheetform.artifact.html']) {
  const ctx = await browser.newContext({ acceptDownloads: true, viewport: { width: 1280, height: 1000 } });
  const page = await ctx.newPage();
  const requests = [], errors = [];
  page.on('request', (r) => { const u = r.url(); if (!u.startsWith('file:') && !u.startsWith('blob:') && !u.startsWith('data:')) requests.push(u); });
  page.on('console', (m) => { if (m.type() === 'error') errors.push(m.text()); });
  page.on('pageerror', (e) => errors.push(String(e)));
  const url = 'file://' + path.resolve(dist, edition);
  await page.goto(url);
  const row = (i) => `#map-rows tr[data-i="${i}"]`;
  const rowsText = () => page.textContent('#checks');
  const waitRows = (n) => page.waitForFunction((n) => document.querySelector('#checks')?.textContent.includes(`${n}줄로`), n);
  const download = async (sel, name) => {
    const [dl] = await Promise.all([page.waitForEvent('download'), page.click(sel)]);
    const p = path.join(tmp, name);
    await dl.saveAs(p);
    return { bytes: fs.readFileSync(p), name: dl.suggestedFilename(), path: p };
  };

  // 1. drop source and form, then match
  await page.setInputFiles('#in-src', F('sources/a-mall.xlsx'));
  await page.setInputFiles('#in-form', F('forms/invoice-form.xlsx'));
  await page.waitForSelector(row(8));
  await waitRows(11);
  const suggested = await page.$$eval('#map-rows select[data-k=src]', (s) => s.map((x) => x.value));
  const want = ['수령인', '수령인연락처1', '우편번호', '배송지', '상품명', '수량', '배송메세지', '', '주문번호'];
  if (JSON.stringify(suggested) !== JSON.stringify(want)) throw new Error('suggested: ' + JSON.stringify(suggested));
  await page.selectOption(`${row(0)} select[data-k=add-step]`, 'trim');
  await page.click(`${row(4)} button[data-act=add-join]`);
  await page.selectOption(`${row(4)} select[data-k=join]`, '옵션정보');
  await page.fill(`${row(4)} input[data-k=sep]`, ' / ');
  await page.selectOption(`${row(7)} select[data-k=src]`, '=const');
  await page.fill(`${row(7)} input[data-k=const]`, '선불');
  for (const i of [0, 1, 3]) await page.check(`${row(i)} input[data-k=req]`);
  await page.selectOption('#add-row-step', 'filter');
  await page.selectOption('#row-steps select[data-p=col]', '주문상태');
  await page.fill('#row-steps input[data-p=value]', '취소');
  await waitRows(10);
  await page.waitForFunction(() => document.querySelector('#checks').textContent.includes('꼭 채울 칸이 빔'));
  const firstRow = await page.$$eval('#preview tbody tr:first-child td', (t) => t.map((x) => x.textContent));
  if (firstRow[5] !== '유기농 사과 2kg' || firstRow[8] !== '선불') throw new Error('preview: ' + JSON.stringify(firstRow));
  if (shots && edition === 'sheetform.html') await page.screenshot({ path: path.join(shots, 'match.png'), fullPage: true });

  // 2. download, save, export
  const got = await download('#get', 'a.xlsx');
  if (got.name !== 'a-mall (변환).xlsx') throw new Error('file name ' + got.name);
  const want1 = cliOut(F('sources/a-mall.xlsx'), F('recipes/a-invoice.json'), 'a-cli.xlsx');
  if (Buffer.compare(got.bytes, want1) !== 0) throw new Error(edition + ': download differs from the CLI with recipe a-invoice');
  await page.fill('#recipe-title', '쇼핑몰 주문서 → 택배 송장');
  await page.click('#save-recipe');
  await page.waitForFunction(() => document.querySelector('#recipe-status').textContent.includes('저장했어요'));
  const exp = await download('#export-recipe', 'recipe.json');
  if (exp.name !== '쇼핑몰 주문서 → 택배 송장.레시피.json') throw new Error('recipe file name ' + exp.name);
  const explained = execFileSync(cli, ['explain', exp.path]).toString();
  if (!explained.includes("'주문상태' 값이 '취소'인 줄은 뺌")) throw new Error('exported recipe: ' + explained);
  if (Buffer.compare(cliOut(F('sources/a-mall.xlsx'), exp.path, 'a-exp.xlsx'), want1) !== 0) throw new Error('exported recipe converts differently');

  // 3. next time: pick the saved recipe, drop only the new source
  await page.reload();
  await page.selectOption('#saved', { label: '쇼핑몰 주문서 → 택배 송장' });
  await page.waitForFunction(() => document.querySelector('#recipe-status').textContent.includes('원본 파일만'));
  await page.setInputFiles('#in-src', F('sources/a-mall-next.xlsx'));
  await waitRows(3);
  const next = await download('#get', 'next.xlsx');
  if (Buffer.compare(next.bytes, cliOut(F('sources/a-mall-next.xlsx'), exp.path, 'next-cli.xlsx')) !== 0) throw new Error(edition + ': next-day download differs from the CLI');
  if (shots && edition === 'sheetform.html') await page.screenshot({ path: path.join(shots, 'next.png'), fullPage: true });

  // 4. an imported recipe, a CP949 CSV in and out
  await page.setInputFiles('#in-recipe', F('recipes/b-upload.json'));
  await page.waitForFunction(() => document.querySelector('#recipe-status').textContent.includes('가져옴'));
  await page.setInputFiles('#in-src', F('sources/b-legacy.csv'));
  await waitRows(10);
  if (!(await page.isChecked('input[name=fmt][value=csv-cp949]'))) throw new Error('CP949 output not selected');
  const csv = await download('#get', 'b.csv');
  if (csv.name !== 'b-legacy (변환).csv') throw new Error('csv name ' + csv.name);
  if (Buffer.compare(csv.bytes, cliOut(F('sources/b-legacy.csv'), F('recipes/b-upload.json'), 'b-cli.csv')) !== 0) throw new Error(edition + ': CP949 CSV differs from the CLI');
  const saved = await page.$$eval('#saved option', (o) => o.map((x) => x.textContent));
  if (!saved.includes('b 주문서 → 마켓 업로드')) throw new Error('imported recipe not kept: ' + JSON.stringify(saved));

  if (requests.length) throw new Error(`${edition}: network requests: ${requests.join(' ')}`);
  if (errors.length) throw new Error(`${edition}: console errors: ${errors.join(' | ')}`);
  results.push(`${edition}: matched by hand = recipe a-invoice (bytes), saved recipe + next day's file = CLI, imported recipe + CP949 CSV = CLI`);
  await ctx.close();
}
await browser.close();
fs.rmSync(tmp, { recursive: true });
console.log(`app e2e (Chromium, file://): ${results.join('; ')}; 0 network requests, 0 console errors`);
