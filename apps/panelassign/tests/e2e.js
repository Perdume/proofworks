// End-to-end in Chromium (Playwright): open each edition of dist/ from file://, assign the
// P35 case (400 applicants, 40 reviewers, 3 each, .xlsx files), download the Excel and
// Hangul files and compare them byte for byte with the CLI given the same tables, check the
// Excel file with openpyxl (research/panelassign/check_result.py: exclusions, quotas, three
// different reviewers, score total = P35 flow), run the certificate check; then the
// unsolvable case (the applicant and why on screen), then 60 Google Forms checkbox answers
// over 40 times (without a time = P31 flow, Excel checked the same way), then both sample
// buttons. Fails on any network request, console error or page error.
//
//   node apps/panelassign/tests/e2e.js [screenshot dir]
'use strict';
const fs = require('node:fs');
const os = require('node:os');
const path = require('node:path');
const { execFileSync } = require('node:child_process');
const { chromium } = require('playwright');

const APP = path.join(__dirname, '..');
const ROOT = path.join(APP, '..', '..');
const DATA = path.join(ROOT, 'crates', 'panelassign', 'tests', 'data');
const CLI = path.join(ROOT, 'target', 'release', 'panelassign');
const CHECK = path.join(ROOT, 'research', 'panelassign', 'check_result.py');
const EXPECTED = path.join(DATA, 'expected.json');
const expected = JSON.parse(fs.readFileSync(EXPECTED, 'utf8'));
const shots = process.argv[2];
const tmp = fs.mkdtempSync(path.join(os.tmpdir(), 'panelassign-e2e-'));
const must = (ok, msg) => { if (!ok) throw new Error(msg); };
const d = (...p) => path.join(DATA, ...p);

function cli(args) {
  try { execFileSync(CLI, args, { stdio: ['ignore', 'ignore', 'inherit'] }); } catch (e) { if (e.status !== 1) throw e; }
}

(async () => {
  execFileSync('cargo', ['build', '-q', '--release', '-p', 'panelassign', '--bin', 'panelassign'], { cwd: ROOT, stdio: 'inherit' });
  const p400 = [d('p35-400', '지원자.xlsx'), d('p35-400', '위원.xlsx'), '--conflicts', d('p35-400', '제척.xlsx'), '--neighbors', d('p35-400', '이웃분야.xlsx')];
  cli(['panel', ...p400, '--xlsx', path.join(tmp, 'cli-panel.xlsx'), '--hwpx', path.join(tmp, 'cli-panel.hwpx')]);
  cli(['slots', d('slots-checkbox', '신청.csv'), d('slots-checkbox', '시간.xlsx'), '--xlsx', path.join(tmp, 'cli-slots.xlsx')]);
  // a UTF-8 locale, or Chromium on Linux names Korean downloads "download"
  const browser = await chromium.launch({ env: { ...process.env, LANG: 'C.UTF-8', LC_ALL: 'C.UTF-8' } });
  for (const edition of ['panelassign.html', 'panelassign.artifact.html']) {
    const ctx = await browser.newContext({ acceptDownloads: true, viewport: { width: 1200, height: 900 }, deviceScaleFactor: shots ? 2 : 1 });
    const page = await ctx.newPage();
    const requests = [], errors = [];
    page.on('request', (r) => { const u = r.url(); if (!/^(file|blob|data):/.test(u)) requests.push(u); });
    page.on('console', (m) => { if (m.type() === 'error') errors.push(m.text()); });
    page.on('pageerror', (e) => errors.push(String(e)));
    await page.goto('file://' + path.join(APP, 'dist', edition));
    if (edition === 'panelassign.html') {
      const csp = await page.getAttribute('meta[http-equiv="Content-Security-Policy"]', 'content');
      must(csp && csp.includes("default-src 'none'"), 'CSP meta');
    }
    const text = (sel) => page.textContent(sel);
    const waitText = (sel, part) => page.waitForFunction(([s, p]) => (document.querySelector(s).textContent || '').includes(p), [sel, part], { timeout: 30000 });
    const downloadOf = async (sel, name) => {
      const [dl] = await Promise.all([page.waitForEvent('download'), page.click(sel)]);
      const out = path.join(tmp, `${edition}-${name}`);
      await dl.saveAs(out);
      return { out, suggested: dl.suggestedFilename() };
    };
    const same = (a, b, what) => must(fs.readFileSync(a).equals(fs.readFileSync(b)), `${edition}: ${what} differs from the CLI`);

    // 1. P35: 400 applicants, 40 reviewers, 3 each
    await page.setInputFiles('#a-file', d('p35-400', '지원자.xlsx'));
    await page.setInputFiles('#r-file', d('p35-400', '위원.xlsx'));
    await page.setInputFiles('#c-file', d('p35-400', '제척.xlsx'));
    await page.setInputFiles('#n-file', d('p35-400', '이웃분야.xlsx'));
    await waitText('#a-status', '지원자 400명');
    await waitText('#r-status', '위원 40명');
    await waitText('#c-status', `제척 ${expected.p35['400'].declared}쌍`);
    await waitText('#n-status', '이웃 분야 8쌍');
    must((await text('#a-status')).includes("번호: '수험번호' 열"), 'applicant columns');
    await page.click('#p-go');
    await page.waitForSelector('#p-result:not([hidden])', { timeout: 30000 });
    must((await text('#p-missing')) === '0', 'empty seats');
    must((await text('#p-zero')) === '0', 'score 0');
    must((await text('#p-load')).includes('30건씩'), 'even loads');
    must((await text('#p-compare')).includes(`빈자리 ${expected.p35['400'].greedy.missing}, 분야 안 맞는 배정 ${expected.p35['400'].greedy.zero}`), 'comparison line');
    must((await page.$$('#p-rows tr')).length === 400, 'table rows');
    if (shots) await page.screenshot({ path: path.join(shots, `panel-${edition}.png`), fullPage: true });
    const x = await downloadOf('#p-xlsx', 'panel.xlsx');
    must(x.suggested === '위원 배정 결과.xlsx', `xlsx name ${x.suggested}`);
    same(x.out, path.join(tmp, 'cli-panel.xlsx'), 'Excel file');
    execFileSync('python3', ['-I', CHECK, 'panel', x.out, d('p35-400'), EXPECTED, '400'], { stdio: 'inherit' });
    const h = await downloadOf('#p-hwpx', 'panel.hwpx');
    same(h.out, path.join(tmp, 'cli-panel.hwpx'), 'Hangul file');
    await page.click('#p-verify');
    await waitText('#p-verify-status', '✓');
    await page.fill('#p-filter', 'A0123');
    must((await page.$$eval('#p-rows tr:not([hidden])', (r) => r.length)) === 1, 'filter');

    // 2. unsolvable: B03 has 2 reviewers left for 3 seats
    await page.click('[data-clear="neighbors"]');
    await page.setInputFiles('#a-file', d('unsolvable', '지원자.csv'));
    await page.setInputFiles('#r-file', d('unsolvable', '위원.csv'));
    await page.setInputFiles('#c-file', d('unsolvable', '제척.csv'));
    await waitText('#a-status', '지원자 8명');
    await waitText('#r-status', '위원 5명');
    await waitText('#c-status', '제척 1쌍');
    await page.click('#p-go');
    await waitText('#p-missing', '1');
    await page.waitForSelector('#p-unfilled:not([hidden])');
    const why = await text('#p-unfilled');
    must(why.includes('B03') && why.includes('2명뿐') && why.includes('같은 소속 2명'), 'unfilled reason: ' + why);

    // 3. time slots: 60 Google Forms checkbox answers over 40 times of 1
    await page.click('#tab-slots');
    await page.setInputFiles('#t-file', d('slots-checkbox', '시간.xlsx'));
    await page.setInputFiles('#q-file', d('slots-checkbox', '신청.csv'));
    await waitText('#q-status', '신청 60명');
    must((await text('#q-status')).includes('가능한 시간 모두 고르기 형식'), 'checkbox format');
    await waitText('#t-status', '시간 40칸');
    await page.click('#s-go');
    await page.waitForSelector('#s-result:not([hidden])', { timeout: 30000 });
    must((await text('#s-none')) === String(expected.slots_checkbox.unassigned), 'without a time');
    must((await text('#s-compare')).includes(`배정 못 받은 사람 ${expected.slots_checkbox.first_come_unassigned}명`), 'first come');
    const notices = (await page.inputValue('#s-notices')).split('\n');
    must(notices.length === 60 - expected.slots_checkbox.unassigned && /^\S+ 학부모님, 상담 시간은 11월 \d+일\(.\) 오후 \d:\d\d입니다\.$/.test(notices[0]), 'notices: ' + notices[0]);
    if (shots) await page.screenshot({ path: path.join(shots, `slots-${edition}.png`), fullPage: true });
    const sx = await downloadOf('#s-xlsx', 'slots.xlsx');
    same(sx.out, path.join(tmp, 'cli-slots.xlsx'), 'time Excel file');
    execFileSync('python3', ['-I', CHECK, 'slots', sx.out, d('slots-checkbox'), EXPECTED], { stdio: 'inherit' });
    await page.click('#s-verify');
    await waitText('#s-verify-status', '✓');

    // 4. the sample buttons
    await page.click('#s-sample');
    await waitText('#q-status', '신청 12명');
    await page.click('#s-go');
    await waitText('#s-status', '');
    await page.click('#tab-panel');
    await page.click('#p-sample');
    await waitText('#a-status', '지원자 24명');
    await waitText('#n-status', '이웃 분야 3쌍');
    await page.click('#p-go');
    await waitText('#p-status', '24명 배정을');
    must((await text('#p-missing')) === '0', 'sample: empty seats');

    must(requests.length === 0, `${edition}: network requests ${requests.join(', ')}`);
    must(errors.length === 0, `${edition}: console errors ${errors.join(' | ')}`);
    console.log(`panelassign e2e: ${edition} ok (P35 400 → Excel = CLI and checked by openpyxl, Hangul = CLI, certificate ✓, unsolvable B03 shown with why, 60 checkbox answers → ${expected.slots_checkbox.unassigned} without a time = P31, samples; 0 network requests)`);
    await ctx.close();
  }
  await browser.close();
})().catch((e) => { console.error('panelassign e2e: FAIL', e.message); process.exit(1); });
