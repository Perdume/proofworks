// End-to-end in Chromium (Playwright), both editions from file://:
//   1. drop a bank .xls (HTML in euc-kr) and the roster .xlsx: what was read, the totals,
//      8 확인 필요 cards;
//   2. take the suggestion on every card, mark 이수진 as 관계없음; both downloads equal the
//      CLI's files with the same decisions, byte for byte;
//   3. undo 이수진, give it to 이수 with "다른 사람…": the roster copy = CLI (6 names);
//   4. reload, paste the roster as text, drop the CP949 CSV statement: the same totals;
//   5. reload, the example: 13 people, 6 확인 필요;
//   6. reload, a statement with an amount and a roster with a due that are no numbers, and a
//      row there twice: the cards name them, the person is 모름 once the deposit is taken;
//   7. open a 확실 deposit with 바꾸기 and leave it, then give it to somebody else, and a
//      모르는 입금 too: both downloads = CLI;
//   8. reload, 모두가 낼 돈 as `3만원` is refused, as `50,000원` it is 50,000;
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
const cliFiles = (st, decide, tag, ro = F('roster.xlsx')) => {
  const o1 = path.join(tmp, `${tag}-out.xlsx`), o2 = path.join(tmp, `${tag}-roster.xlsx`);
  const r = spawnSync(cli, ['--decide', decide, '-o', o1, '--roster-out', o2, st, ro], { encoding: 'utf8' });
  if (r.status !== 0 && r.status !== 1) throw new Error('CLI: ' + r.stderr);
  return [fs.readFileSync(o1), fs.readFileSync(o2)];
};
const ST6 = path.join(tmp, '거래내역.csv'), RO6 = path.join(tmp, '명단.csv');
fs.writeFileSync(ST6, `거래일시,보낸분,메모,출금액,입금액,잔액
2026-03-02 09:12:00,김철수,,0,30000,130000
2026-03-03 10:00:00,이영희,,0,30000,160000
2026-03-03 10:00:00,이영희,,0,30000,160000
2026-03-04 11:00:00,박민준,,0,3만원,190000
2026-03-05 11:00:00,홍길동,,0,30000,220000
합계,,,0,120000,
`);
fs.writeFileSync(RO6, `이름,회비
김철수,30000
이영희,3만원
박민준,30000
강도윤,30000
`);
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

  // 6. what could not be read is on the page
  const says = async (sel, ...parts) => {
    const t = await page.textContent(sel);
    for (const p of parts) if (!t.includes(p)) throw new Error(`${edition} ${sel}: no '${p}' in: ${t}`);
  };
  const named = () => page.$$eval('#people tbody tr', (r) => r.map((x) => `${x.children[1].firstChild.textContent.trim()} ${x.children[5].textContent.trim()}`));
  await page.reload();
  await page.setInputFiles('#in-st', ST6);
  await page.setInputFiles('#in-ro', RO6);
  await totals('명단 4명');
  await says('#st-card', '입금 3건', '5행', '박민준', "입금액('3만원')을 읽지 못했어요", '똑같은 줄 1개');
  if ((await page.textContent('#st-card')).includes('날짜 없는 줄')) throw new Error(`${edition}: 합계 called a row without a date`);
  await says('#ro-card', '이영희(3행)', "'3만원'", '숫자로');
  await says('#totals', '읽지 못한 줄 1');
  if (shots && edition === 'depositmatch.html') await page.screenshot({ path: path.join(shots, 'unread.png'), fullPage: true });
  await page.click('.chk[data-row="3"] .primary[data-pick]');
  await totals('모름 1');
  await page.selectOption('#p-filter', 'unknown');
  if (JSON.stringify(await named()) !== '["이영희 모름"]') throw new Error(`${edition}: 모름: ${JSON.stringify(await named())}`);

  // 7. any deposit can be changed: a 확실 one and one nobody on the roster made
  const open = async (row) => {
    await page.click(`#deposits [data-open="${row}"]`);
    const seen = await page.$eval(`.chk[data-row="${row}"]`, (e) => { const b = e.getBoundingClientRect(); return b.top >= 0 && b.bottom <= innerHeight && e.contains(document.activeElement); });
    if (!seen) throw new Error(`${edition}: the card of ${row} is not in view`);
  };
  await open(2);
  await says('.chk[data-row="2"]', '김철수(2행)');
  await says('#n-check', '0건');
  await page.click('.chk[data-row="2"] [data-close]');
  if (await page.$('.chk')) throw new Error(`${edition}: the card stays`);
  await totals('확실 2');
  await open(2);
  if (shots && edition === 'depositmatch.html') await page.screenshot({ path: path.join(shots, 'change.png'), fullPage: true });
  await page.selectOption('.chk[data-row="2"] select[data-other]', '5');
  await totals('안 냄 2');
  await open(6);
  await page.selectOption('.chk[data-row="6"] select[data-other]', '4');
  await totals('모르는 입금 0');
  await page.selectOption('#p-filter', 'unpaid');
  if (JSON.stringify(await named()) !== '["김철수 안 냄"]') throw new Error(`${edition}: 안 냄: ${JSON.stringify(await named())}`);
  const [want6, want7] = cliFiles(ST6, '3=3,2=5,6=4', 'c', RO6);
  if (Buffer.compare((await download('#get', 'out3.xlsx')).bytes, want6) !== 0) throw new Error(`${edition}: result workbook after a change differs`);
  if (Buffer.compare((await download('#get-roster', 'roster3.xlsx')).bytes, want7) !== 0) throw new Error(`${edition}: roster copy after a change differs`);

  // 8. 모두가 낼 돈 is a number or nothing
  await page.reload();
  await page.setInputFiles('#in-st', F('statement.xlsx'));
  await page.setInputFiles('#in-ro', F('roster-names.txt'));
  await totals('명단 21명');
  await page.fill('#amount', '3만원');
  await page.press('#amount', 'Tab');
  await page.waitForFunction(() => document.querySelector('#status.err')?.textContent.includes('숫자'), undefined, { timeout: 5000 })
    .catch(async () => { throw new Error(`${edition}: 3만원 taken as ${await page.inputValue('#amount')}`); });
  await says('#totals', '받을 돈 0원');
  await page.fill('#amount', '50,000원');
  await page.press('#amount', 'Tab');
  await totals('받을 돈 1,050,000원');
  if (await page.inputValue('#amount') !== '50,000' || await page.textContent('#status')) throw new Error(`${edition}: amount ${await page.inputValue('#amount')}, ${await page.textContent('#status')}`);

  if (requests.length) throw new Error(`${edition}: network requests: ${requests.join(' ')}`);
  if (errors.length) throw new Error(`${edition}: console errors: ${errors.join(' | ')}`);
  results.push(`${edition}: bank .xls + roster, 8 choices made = CLI (both files, bytes), undo + hand pick = CLI, pasted roster + CP949 CSV, example, unread rows and dues named, changed 확실 = CLI`);
  await ctx.close();
}
await browser.close();
fs.rmSync(tmp, { recursive: true });
console.log(`app e2e (Chromium, file://): ${results.join('; ')}; 0 network requests, 0 console errors`);
