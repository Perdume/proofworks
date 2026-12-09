// End-to-end in Chromium (Playwright): open each edition of dist/ from file://, read a class
// list from an Excel file, seat it, add clashing rules and drop one, reshuffle, swap two
// seats by hand, form groups, download the Excel chart and the record file and compare them
// byte for byte with the CLI given the same problem, then load the record back as "last
// time". Fails on any network request, console error or page error.
//
//   node apps/seatplan/tests/e2e.js [screenshot dir]
'use strict';
const fs = require('node:fs');
const os = require('node:os');
const path = require('node:path');
const { execFileSync } = require('node:child_process');
const { chromium } = require('playwright');

const APP = path.join(__dirname, '..');
const ROOT = path.join(APP, '..', '..');
const CLI = path.join(ROOT, 'target', 'release', 'seatplan');
const shots = process.argv[2];
const tmp = fs.mkdtempSync(path.join(os.tmpdir(), 'seatplan-e2e-'));
const must = (ok, msg) => { if (!ok) throw new Error(msg); };

(async () => {
  execFileSync('cargo', ['build', '-q', '--release', '-p', 'seatplan', '--bin', 'seatplan'], { cwd: ROOT, stdio: 'inherit' });
  // a UTF-8 locale, or Chromium on Linux names Korean downloads "download"
  const browser = await chromium.launch({ env: { ...process.env, LANG: 'C.UTF-8', LC_ALL: 'C.UTF-8' } });
  let steps = 0;
  for (const edition of ['seatplan.html', 'seatplan.artifact.html']) {
    const ctx = await browser.newContext({ acceptDownloads: true, viewport: { width: 1200, height: 900 }, deviceScaleFactor: shots ? 2 : 1 });
    const page = await ctx.newPage();
    const requests = [], errors = [];
    page.on('request', (r) => { const u = r.url(); if (!/^(file|blob|data):/.test(u)) requests.push(u); });
    page.on('console', (m) => { if (m.type() === 'error') errors.push(m.text()); });
    page.on('pageerror', (e) => errors.push(String(e)));
    await page.goto('file://' + path.join(APP, 'dist', edition));
    // click something that solves, and wait for that answer (not the one on screen)
    const solveBy = async (sel) => {
      const n = await page.evaluate(() => +document.querySelector('#out').dataset.runs || 0);
      await page.click(sel);
      await page.waitForFunction((k) => (+document.querySelector('#out').dataset.runs || 0) > k, n, { timeout: 30000 });
    };
    const headline = async (part) => {
      await page.waitForFunction((p) => !document.querySelector('#out').hidden && document.querySelector('#headline').textContent.includes(p), part, { timeout: 30000 });
      steps++;
    };
    // 1. an Excel class list (written by openpyxl)
    await page.setInputFiles('#in', path.join(__dirname, 'fixtures', 'roster-openpyxl.xlsx'));
    await page.waitForFunction(() => document.querySelector('#roster-summary').textContent.startsWith('학생 12명'));
    must((await page.textContent('#roster-summary')).includes('남 6 · 여 6'), 'roster summary');
    must((await page.textContent('#roster-status')).includes('상·중·하'), 'scores note');
    // 2. a room of 3 x 6 with one unused seat; rules
    await page.fill('#rows', '3'); await page.press('#rows', 'Tab');
    await page.click('#room-editor .seat[data-r="2"][data-c="5"]');
    must((await page.textContent('#room-count')).includes('자리 17개'), 'room count');
    const addRule = async (type, a, b) => {
      await page.selectOption('#r-type', type);
      await page.selectOption('#r-a', String(a));
      if (b !== undefined) await page.selectOption('#r-b', String(b));
      await page.click('#r-add');
    };
    await addRule('together', 0, 1);
    await addRule('together', 0, 2);
    await addRule('apart', 3, 4);
    await solveBy('#go');
    await headline('함께 지킬 수 없어요');
    const clash = await page.$$eval('#facts li.bad', (l) => l.map((x) => x.textContent));
    must(clash.length === 2 && clash.every((t) => t.includes('짝으로')), 'clash: ' + clash);
    must((await page.$$('#rules li.clash')).length === 2, 'clashing rules marked');
    if (shots && edition === 'seatplan.html') await page.screenshot({ path: path.join(shots, 'clash.png'), fullPage: true });
    // drop one of them from the clash list: it solves
    await solveBy('#facts [data-drop-rule]');
    await headline('조건 3개를 모두 지킨 배치예요');
    const seats1 = await page.$$eval('#chart .seat[data-r] .nm', (l) => l.map((x) => x.textContent).join());
    // 3. reshuffle: same rules, another arrangement
    await solveBy('#shuffle');
    await page.waitForFunction((s) => [...document.querySelectorAll('#chart .seat[data-r] .nm')].map((x) => x.textContent).join() !== s, seats1);
    await headline('모두 지킨');
    if (shots && edition === 'seatplan.html') await page.screenshot({ path: path.join(shots, 'seats.png'), fullPage: true });
    // 4. downloads, compared with the CLI on the same problem (the record holds it)
    const download = async (button) => {
      const [dl] = await Promise.all([page.waitForEvent('download'), page.click(button)]);
      const p = path.join(tmp, dl.suggestedFilename());
      await dl.saveAs(p);
      return p;
    };
    await page.fill('#title', '2학기 자리');
    const rec = await download('#get-record');
    must(path.basename(rec) === '2학기 자리.seatplan.json', 'record name ' + rec);
    const record = JSON.parse(fs.readFileSync(rec, 'utf8'));
    const pfile = path.join(tmp, 'problem.json');
    fs.writeFileSync(pfile, JSON.stringify(record.problem));
    const xlsx = await download('#get-xlsx');
    const ref = path.join(tmp, 'ref.xlsx'), refRec = path.join(tmp, 'ref.json');
    execFileSync(CLI, ['solve', pfile, '--xlsx', ref, '--record', refRec, '--title', '2학기 자리', '--desk', 'top', '--saved', record.saved], { stdio: 'pipe' });
    must(Buffer.compare(fs.readFileSync(xlsx), fs.readFileSync(ref)) === 0, 'Excel download differs from the CLI');
    must(Buffer.compare(fs.readFileSync(rec), fs.readFileSync(refRec)) === 0, 'record download differs from the CLI');
    steps++;
    // 5. swap two seats by hand: the rules are checked again
    const before = await page.$$eval('#chart .seat[data-r] .nm', (l) => l.map((x) => x.textContent).join());
    const occupied = await page.$$eval('#chart .seat[data-r]:not(.empty)', (l) => l.map((b) => '[data-r="' + b.dataset.r + '"][data-c="' + b.dataset.c + '"]'));
    await page.click('#chart .seat' + occupied[0]);
    await page.click('#chart .seat' + occupied[occupied.length - 1]);
    await headline('손으로 바꾼 배치');
    must(before !== await page.$$eval('#chart .seat[data-r] .nm', (l) => l.map((x) => x.textContent).join()), 'swap did nothing');
    // 6. groups: balanced, the teacher's-desk switch does not break anything
    await page.click('[data-desk=bottom]');
    await page.click('[data-mode=groups]');
    await page.fill('#gcount', '3'); await page.press('#gcount', 'Tab');
    await page.check('#o-level');
    await solveBy('#go');
    await headline('모두 지킨');
    must((await page.$$('.card')).length === 3, 'three group cards');
    must((await page.textContent('#facts')).includes('3모둠 중 3모둠이 남녀 고르게'), 'gender balance: ' + await page.textContent('#facts'));
    if (shots && edition === 'seatplan.html') await page.screenshot({ path: path.join(shots, 'groups.png'), fullPage: true });
    // 7. the record back in step 1: class, room and rules restored, the old seating as last time
    await page.setInputFiles('#in', rec);
    await page.waitForFunction(() => document.querySelector('#roster-status').textContent.includes('기록을 불러왔어요'));
    must((await page.textContent('#prev-list')).includes('2학기 자리'), 'previous record listed');
    // "together as partners" and "not last time's partners" clash for that pair: reported,
    // and resolved by making last time a preference
    await solveBy('#go');
    await headline('함께 지킬 수 없어요');
    const both = await page.textContent('#facts');
    must(both.includes('짝으로') && both.includes('지난번 짝'), 'previous clash: ' + both);
    await solveBy('#facts [data-soften]');
    await headline('모두 지킨');
    await page.click('[data-avoid=hard]');
    await page.click('#rules [data-rule]');
    await solveBy('#go');
    await headline('모두 지킨');
    const prevChecks = await page.$$eval('#facts li', (l) => l.filter((x) => x.textContent.includes('지난번 짝')).length);
    must(prevChecks >= 5, 'previous partners checked: ' + prevChecks);
    // 8. a pasted list
    await page.click('#paste-open');
    await page.fill('#paste', '김하나\n이두리\n박세찬\n최네모');
    await page.click('#paste-go');
    await page.waitForFunction(() => document.querySelector('#roster-summary').textContent.startsWith('학생 4명'));
    must(requests.length === 0, `${edition}: network requests: ${requests.join(' ')}`);
    must(errors.length === 0, `${edition}: console errors: ${errors.join(' | ')}`);
    await ctx.close();
  }
  await browser.close();
  console.log(`seatplan e2e: both pages, ${steps} checks, downloads equal the CLI byte for byte, 0 network requests, 0 console errors`);
})().catch((e) => { console.error('FAIL ' + (e.stack || e)); process.exit(1); });
