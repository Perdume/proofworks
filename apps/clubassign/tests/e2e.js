// End-to-end in Chromium (Playwright): open each edition of dist/ from file://, assign the
// P31 case (600 students, 25 clubs, spelling slips) from the Google Forms CSV, download the
// Excel, Hangul and CSV files and compare them byte for byte with the CLI given the same
// files, check the Excel file with openpyxl (research/clubassign/check_result.py: caps, no
// club outside the choices, counts = P31 flow, summary and club sheets), hand the workbook
// back ("최선"), hand back a copy with one student moved ("바뀐 결과") and one sorted by name
// ("최선"); the other policy; the Excel and CP949 surveys give the same workbook; the
// conditions case (fixed places, last year's clubs, 3학년 first) checked the same way; the
// sample button. Fails on any network request, console error or page error.
//
//   LANG=C.UTF-8 node apps/clubassign/tests/e2e.js [screenshot dir]
'use strict';
const fs = require('node:fs');
const os = require('node:os');
const path = require('node:path');
const { execFileSync } = require('node:child_process');
const { chromium } = require('playwright');

const APP = path.join(__dirname, '..');
const ROOT = path.join(APP, '..', '..');
const DATA = path.join(ROOT, 'crates', 'clubassign', 'tests', 'data');
const CLI = path.join(ROOT, 'target', 'release', 'clubassign');
const CHECK = path.join(ROOT, 'research', 'clubassign', 'check_result.py');
const EXPECTED = path.join(DATA, 'expected.json');
const expected = JSON.parse(fs.readFileSync(EXPECTED, 'utf8'));
const shots = process.argv[2];
const tmp = fs.mkdtempSync(path.join(os.tmpdir(), 'clubassign-e2e-'));
const must = (ok, msg) => { if (!ok) throw new Error(msg); };
const d = (...p) => path.join(DATA, ...p);
const SEED = '2026-03-05 담당 1234';
const TITLE = '2026 동아리 배정';
const t = (f) => path.join(tmp, f);

function cli(args) {
  try { execFileSync(CLI, args, { stdio: ['ignore', 'ignore', 'inherit'] }); } catch (e) { if (e.status !== 1) throw e; }
}
function check(file, caseDir, policy) {
  return execFileSync('python3', ['-I', CHECK, 'check', file, d(caseDir), EXPECTED, policy], { encoding: 'utf8' }).trim();
}

(async () => {
  execFileSync('cargo', ['build', '-q', '--release', '-p', 'clubassign', '--bin', 'clubassign'], { cwd: ROOT, stdio: 'inherit' });
  const p31 = [d('p31-600', '희망-구글.csv'), '--cap', d('p31-600', '정원.csv'), '--seed', SEED, '--title', TITLE];
  cli(['solve', ...p31, '--xlsx', t('cli-mu.xlsx'), '--hwpx', t('cli-mu.hwpx'), '--csv', t('cli-mu.csv')]);
  cli(['solve', ...p31, '--policy', 'rank-maximal', '--xlsx', t('cli-rm.xlsx')]);
  cli(['solve', d('cond-120', '희망.xlsx'), '--cap', d('cond-120', '정원.xlsx'), '--fixed', d('cond-120', '고정.csv'), '--forbid', d('cond-120', '작년.xlsx'),
    '--priority', '3,2,1', '--seed', SEED, '--title', '방과후 배정', '--xlsx', t('cli-cond.xlsx')]);
  // a UTF-8 locale, or Chromium on Linux names Korean downloads "download"
  const browser = await chromium.launch({ env: { ...process.env, LANG: 'C.UTF-8', LC_ALL: 'C.UTF-8' } });
  for (const edition of ['clubassign.html', 'clubassign.artifact.html']) {
    const ctx = await browser.newContext({ acceptDownloads: true, viewport: { width: 1200, height: 900 }, deviceScaleFactor: shots ? 2 : 1 });
    const page = await ctx.newPage();
    const requests = [], errors = [];
    page.on('request', (r) => { const u = r.url(); if (!/^(file|blob|data):/.test(u)) requests.push(u); });
    page.on('console', (m) => { if (m.type() === 'error') errors.push(m.text()); });
    page.on('pageerror', (e) => errors.push(String(e)));
    await page.goto('file://' + path.join(APP, 'dist', edition));
    if (edition === 'clubassign.html') {
      const csp = await page.getAttribute('meta[http-equiv="Content-Security-Policy"]', 'content');
      must(csp && csp.includes("default-src 'none'") && csp.includes("connect-src 'none'"), 'CSP meta');
    }
    const text = (sel) => page.textContent(sel);
    const waitText = (sel, part) => page.waitForFunction(([s, p]) => (document.querySelector(s).textContent || '').includes(p), [sel, part], { timeout: 30000 });
    const downloadOf = async (sel, name) => {
      const [dl] = await Promise.all([page.waitForEvent('download'), page.click(sel)]);
      const out = t(`${edition}-${name}`);
      await dl.saveAs(out);
      return { out, suggested: dl.suggestedFilename() };
    };
    const same = (a, b, what) => must(fs.readFileSync(a).equals(fs.readFileSync(b)), `${edition}: ${what} differs from the CLI`);
    const go = async (n) => {
      await page.evaluate(() => { document.getElementById('go-status').textContent = ''; });
      await page.click('#go');
      await waitText('#go-status', `학생 ${n}명 배정을 마쳤어요`);
    };
    const survey = async (file, n) => {
      await page.evaluate(() => { document.getElementById('s-status').textContent = ''; });
      await page.setInputFiles('#s-file', file);
      await waitText('#s-status', `학생 ${n}명`);
    };
    const caps = async (file, clubs) => {
      await page.evaluate(() => { document.getElementById('c-status').textContent = ''; });
      await page.setInputFiles('#c-file', file);
      await waitText('#c-status', `${clubs}곳 정원을 채웠어요`);
    };
    const verdict = async (file, part) => {
      await page.evaluate(() => { document.getElementById('verdict').textContent = ''; });
      await page.setInputFiles('#v-file', file);
      await waitText('#verdict', part);
    };

    // 1. P31: 600 students, 25 clubs, Google Forms CSV with spelling slips
    await survey(d('p31-600', '희망-구글.csv'), 600);
    must((await text('#s-status')).includes('동아리 25곳'), 'spelling slips merged into 25 clubs: ' + (await text('#s-status')));
    must((await page.$$('#merge-list > *')).length >= 15, 'spelling groups shown');
    await caps(d('p31-600', '정원.csv'), 25);
    must((await text('#cap-sum')).includes('600'), 'seats = students');
    await page.fill('#seed', SEED);
    await page.fill('#title', TITLE);
    await go(600);
    const mu = expected['p31-600']['min-unassigned'];
    must((await text('#v-none')) === String(mu.unassigned), 'unassigned card');
    must((await text('#v-first')) === `${mu.by_rank[0]}명`, '1st choice card');
    must((await page.$$('#unassigned li')).length === mu.unassigned, 'unassigned list at the top');
    must((await text('#unassigned')).includes('남은 자리'), 'open seats shown to the unassigned');
    must((await page.$$('#methods .mrow')).length === 4, 'four methods side by side');
    must((await page.$$('#loads .lrow')).length === 25, 'club loads');
    must((await page.$$('#rows tr')).length === 600, 'table rows');
    must((await page.$$('#rows tr.miss')).length === mu.unassigned && (await page.$eval('#rows tr', (r) => r.className)) === 'miss', 'unassigned first in red');
    if (shots) await page.screenshot({ path: path.join(shots, `p31-${edition}.png`), fullPage: true });
    const x = await downloadOf('#xlsx', 'mu.xlsx');
    const h = await downloadOf('#hwpx', 'mu.hwpx');
    const c = await downloadOf('#csv', 'mu.csv');
    same(x.out, t('cli-mu.xlsx'), 'Excel file');
    same(h.out, t('cli-mu.hwpx'), 'Hangul roster');
    same(c.out, t('cli-mu.csv'), 'CSV');
    must(x.suggested === `${TITLE}.xlsx` && h.suggested === `${TITLE} - 동아리별 명단.hwpx` && c.suggested === `${TITLE}.csv`, `file names: ${x.suggested}, ${h.suggested}, ${c.suggested}`);
    const checked = check(x.out, 'p31-600', 'min-unassigned');
    // 2. the certificate: this result, the file handed back, a moved student, a sorted copy
    await page.click('#v-self');
    await waitText('#verdict', '최선이에요');
    await verdict(x.out, '최선이에요');
    must((await page.getAttribute('#verdict', 'class')).includes('good'), 'best in green');
    execFileSync('python3', ['-I', CHECK, 'edit', x.out, t(`${edition}-moved.xlsx`), t(`${edition}-sorted.xlsx`)]);
    await verdict(t(`${edition}-moved.xlsx`), '바뀐 결과');
    must((await page.getAttribute('#verdict', 'class')).includes('bad'), 'changed in red');
    must((await page.$$('#verdict li')).length >= 1, 'who differs');
    await verdict(t(`${edition}-sorted.xlsx`), '최선이에요');
    // 3. the other policy
    await page.check('input[name=policy][value=rank-maximal]');
    await go(600);
    const rm = expected['p31-600']['rank-maximal'];
    must((await text('#v-none')) === String(rm.unassigned) && (await text('#v-first')) === `${rm.by_rank[0]}명`, 'rank-maximal cards');
    same((await downloadOf('#xlsx', 'rm.xlsx')).out, t('cli-rm.xlsx'), 'rank-maximal Excel file');
    // 4. the same survey as an Excel file and as a CP949 CSV: the same workbook
    await page.check('input[name=policy][value=min-unassigned]');
    for (const f of ['희망.xlsx', '희망-cp949.csv']) {
      await survey(d('p31-600', f), 600);
      await caps(d('p31-600', '정원.csv'), 25);
      await go(600);
      same((await downloadOf('#xlsx', `${f}.xlsx`)).out, t('cli-mu.xlsx'), `${f}: Excel file`);
    }
    // 5. conditions: fixed places, last year's clubs, 3학년 first
    await survey(d('cond-120', '희망.xlsx'), 120);
    await caps(d('cond-120', '정원.xlsx'), 8);
    await page.setInputFiles('#f-file', d('cond-120', '고정.csv'));
    await waitText('#f-status', '줄');
    await page.setInputFiles('#l-file', d('cond-120', '작년.xlsx'));
    await waitText('#l-status', '줄');
    await page.check('#prio-on');
    await page.fill('#prio', '3,2,1');
    await page.fill('#title', '방과후 배정');
    await go(120);
    const cm = expected['cond-120']['min-unassigned'];
    must((await text('#v-none')) === String(cm.unassigned), 'conditions: unassigned');
    must((await text('#tech-body')).includes(`작년 동아리 제외 ${expected['cond-120'].forbid}쌍`), 'last year pairs');
    const cx = await downloadOf('#xlsx', 'cond.xlsx');
    same(cx.out, t('cli-cond.xlsx'), 'conditions Excel file');
    const checkedCond = check(cx.out, 'cond-120', 'min-unassigned');
    await verdict(cx.out, '최선이에요');
    if (shots) await page.screenshot({ path: path.join(shots, `cond-${edition}.png`), fullPage: true });
    // 6. the sample button
    await page.reload();
    await page.click('#sample');
    await waitText('#s-status', '학생 36명');
    await go(36);
    must(!(await page.isHidden('#result')), 'sample result shown');

    must(requests.length === 0, `${edition}: network requests ${requests.join(', ')}`);
    must(errors.length === 0, `${edition}: console errors ${errors.join(' | ')}`);
    console.log(`clubassign e2e (${edition}): ${checked.replace(/^check_result: /, '')}; downloads = CLI byte for byte in 3 formats and both policies; verify best, moved = 바뀐 결과, sorted = best; ${checkedCond.replace(/^check_result: /, '')}; sample ok; 0 network requests, 0 console errors`);
    await ctx.close();
  }
  await browser.close();
})().catch((e) => { console.error('clubassign e2e: FAIL', e.message); process.exit(1); });
