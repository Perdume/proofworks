// End-to-end in Chromium (Playwright), both editions from file://:
//   1. drop a bank .xls (HTML in euc-kr) and the roster .xlsx: what was read, the totals,
//      8 확인 필요 cards;
//   2. take the suggestion on every card, mark 이수진 as 관계없음; both downloads equal the
//      CLI's files with the same decisions, byte for byte;
//   3. undo 이수진, give it to 이수 with "다른 사람…": the roster copy = CLI (6 names);
//   4. reload, paste the roster as text, drop the CP949 CSV statement: the same totals;
//   5. reload, the example: 13 people, 6 확인 필요;
//   0 network requests, 0 console errors, 0 page errors.
// usage: node e2e.mjs <dist dir> <depositmatch binary> <fixtures dir> [screenshot dir]
import fs from 'node:fs';
import path from 'node:path';
import os from 'node:os';
import { spawnSync } from 'node:child_process';
import { createRequire } from 'node:module';
const require = createRequire(import.meta.url);
const { chromium } = require('playwright');

const [dist, cli, fixtures, shots] = process.argv.slice(2);
const F = (p) => path.join(fixtures, p);
const tmp = fs.mkdtempSync(path.join(os.tmpdir(), 'depositmatch-e2e-'));
const cliFiles = (st, decide, tag) => {
  const o1 = path.join(tmp, `${tag}-out.xlsx`), o2 = path.join(tmp, `${tag}-roster.xlsx`);
  const r = spawnSync(cli, ['--decide', decide, '-o', o1, '--roster-out', o2, st, F('roster.xlsx')], { encoding: 'utf8' });
  if (r.status !== 0 && r.status !== 1) throw new Error('CLI: ' + r.stderr);
  return [fs.readFileSync(o1), fs.readFileSync(o2)];
};
const browser = await chromium.launch({ env: { ...process.env, LANG: 'C.UTF-8', LC_ALL: 'C.UTF-8' } });
const results = [];
for (const edition of ['depositmatch.html', 'depositmatch.artifact.html']) {
  const ctx = await browser.newContext({ acceptDownloads: true, viewport: { width: 1280, height: 1000 } });
  const page = await ctx.newPage();
  const requests = [], errors = [];
  page.on('request', (r) => { const u = r.url(); if (!u.startsWith('file:') && !u.startsWith('blob:') && !u.startsWith('data:')) requests.push(u); });
  page.on('console', (m) => { if (m.type() === 'error') errors.push(m.text()); });
  page.on('pageerror', (e) => errors.push(String(e)));
  await page.goto('file://' + path.resolve(dist, edition));
  const totals = (t) => page.waitForFunction((t) => document.querySelector('#totals')?.textContent.includes(t), t);
  const download = async (sel, name) => {
    const [dl] = await Promise.all([page.waitForEvent('download'), page.click(sel)]);
    const p = path.join(tmp, name);
    await dl.saveAs(p);
    return { bytes: fs.readFileSync(p), name: dl.suggestedFilename() };
  };

  // 1. drop both files
  await page.setInputFiles('#in-st', F('statement-html.xls'));
  await page.setInputFiles('#in-ro', F('roster.xlsx'));
  await totals('확인 필요 8');
  const st = await page.textContent('#st-card');
  if (!st.includes('은행 엑셀(HTML 표)') || !st.includes('CP949') || !st.includes('입금 20건')) throw new Error('statement card: ' + st);
  const ro = await page.textContent('#ro-card');
  if (!ro.includes('22명') || !ro.includes('같은 이름 김민수 2명')) throw new Error('roster card: ' + ro);
  if ((await page.$$('.chk')).length !== 8) throw new Error('check cards');
  if (shots && edition === 'depositmatch.html') await page.screenshot({ path: path.join(shots, 'checks.png'), fullPage: true });

  // 2. every suggestion, 이수진 unrelated
  for (let left = 8; left > 0; left--) {
    const card = await page.$('.chk');
    const row = await card.getAttribute('data-row');
    const who = await card.$eval('.who', (e) => e.textContent);
    await page.click(who === '이수진' ? `.chk[data-row="${row}"] .link[data-to=""]` : `.chk[data-row="${row}"] .primary[data-pick]`);
    await page.waitForFunction((row) => !document.querySelector(`.chk[data-row="${row}"]`), row);
  }
  await totals('확인 필요 0');
  if (!(await page.textContent('#checks')).includes('확인할 입금이 없어요')) throw new Error('checks not done');
  const decide = '12=10,13=11,14=12,16=13,17=14+15,19=17,21=20,22=0';
  const [want1, want2] = cliFiles(F('statement-html.xls'), decide, 'a');
  const got1 = await download('#get', 'out.xlsx');
  if (got1.name !== '입금 대조 결과.xlsx') throw new Error('file name ' + got1.name);
  if (Buffer.compare(got1.bytes, want1) !== 0) throw new Error(edition + ': result workbook differs from the CLI');
  const got2 = await download('#get-roster', 'roster.xlsx');
  if (got2.name !== '명단(입금자명 추가).xlsx') throw new Error('roster name ' + got2.name);
  if (Buffer.compare(got2.bytes, want2) !== 0) throw new Error(edition + ': roster copy differs from the CLI');
  await page.waitForFunction(() => document.querySelector('#status').textContent.includes('입금자명 5개'));

  // 3. undo 이수진 and give it to 이수 (roster row 21) by hand
  await page.click('[data-undo="22"]');
  await totals('확인 필요 1');
  await page.selectOption('.chk[data-row="22"] select[data-other]', '21');
  await totals('확인 필요 0');
  const [, want3] = cliFiles(F('statement-html.xls'), decide.replace('22=0', '22=21'), 'b');
  if (Buffer.compare((await download('#get-roster', 'roster2.xlsx')).bytes, want3) !== 0) throw new Error(edition + ': roster copy after a hand pick differs');
  await page.waitForFunction(() => document.querySelector('#status').textContent.includes('입금자명 6개'));
  await page.selectOption('#p-filter', 'unpaid');
  const unpaid = await page.$$eval('#people tbody tr', (r) => r.map((x) => x.children[1].firstChild.textContent.trim()));
  if (JSON.stringify(unpaid) !== JSON.stringify(['오승민', '정민재'])) throw new Error('unpaid: ' + JSON.stringify(unpaid));
  if (shots && edition === 'depositmatch.html') await page.screenshot({ path: path.join(shots, 'decided.png'), fullPage: true });

  // 4. a pasted roster and a CP949 CSV
  await page.reload();
  await page.click('#paste-ro');
  await page.fill('#ro-text', fs.readFileSync(F('roster-paste.txt'), 'utf8'));
  await page.click('#ro-text-ok');
  await page.setInputFiles('#in-st', F('statement-cp949.csv'));
  await totals('명단 22명');
  await totals('확인 필요 8');

  // 5. the example
  await page.reload();
  await page.click('#example');
  await totals('명단 13명');
  await totals('확인 필요 6');

  if (requests.length) throw new Error(`${edition}: network requests: ${requests.join(' ')}`);
  if (errors.length) throw new Error(`${edition}: console errors: ${errors.join(' | ')}`);
  results.push(`${edition}: bank .xls + roster, 8 choices made = CLI (both files, bytes), undo + hand pick = CLI, pasted roster + CP949 CSV, example`);
  await ctx.close();
}
await browser.close();
fs.rmSync(tmp, { recursive: true });
console.log(`app e2e (Chromium, file://): ${results.join('; ')}; 0 network requests, 0 console errors`);
