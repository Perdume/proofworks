// Browser test of the committed pages, opened from disk (file://) in Chromium,
// on the 10,000-person P34 files from research/pseudocheck/gen.py:
//
//   .xlsx through the file picker -> suggested roles (identifiers dropped,
//   birth date -> age, sex, address, visit date, diagnosis) -> current risk
//   with the unread addresses reported -> k = 5, l = 2 -> the candidate table
//   equals `pseudocheck --json` -> pick candidate 2, star mode and back ->
//   .xlsx, .hwpx and .docx downloads equal the CLI's bytes; the CP949 CSV gives
//   the same table; a broken file is refused in words. The engine runs in a
//   Web Worker; zero network requests and no console errors throughout; the
//   standalone page carries its Content-Security-Policy.
//
//   LANG=C.UTF-8 node apps/pseudocheck/tests/e2e.js PSEUDOCHECK_BINARY GATEDIR
//
// PSEUDOCHECK_SHOTS=<dir> saves screenshots.
'use strict';
const assert = require('node:assert/strict');
const fs = require('node:fs');
const os = require('node:os');
const path = require('node:path');
const { execFileSync } = require('node:child_process');
const { pathToFileURL } = require('node:url');
const { chromium } = require('playwright');

const APP = path.join(__dirname, '..');
const BIN = process.argv[2];
const GATE = process.argv[3];
const SHOTS = process.env.PSEUDOCHECK_SHOTS;
assert.ok(BIN && GATE, 'usage: e2e.js PSEUDOCHECK_BINARY GATEDIR');
const ARGS = ['--ref-date', '2026-12-01', '--k', '5', '--l', '2', '--suppress', '0.01'];

function cli(file, extra) {
  try {
    return execFileSync(BIN, [file, ...ARGS, ...extra], { encoding: 'utf8', maxBuffer: 1 << 26 });
  } catch (e) {
    if (e.status === 1) return e.stdout;
    throw e;
  }
}

async function download(page, selector) {
  await page.evaluate(() => {
    if (window.__dlHooked) return;
    window.__dlHooked = true;
    const click = HTMLAnchorElement.prototype.click;
    HTMLAnchorElement.prototype.click = function () { window.__dlName = this.download; return click.call(this); };
  });
  const [dl] = await Promise.all([page.waitForEvent('download'), page.click(selector)]);
  const name = await page.evaluate(() => window.__dlName);
  return { name, bytes: fs.readFileSync(await dl.path()) };
}

const idle = (page) => page.waitForFunction(() => {
  const S = window.__pseudocheck && window.__pseudocheck.S;
  return S && S.busy === 0 && document.getElementById('file-status').textContent === '';
}, null, { timeout: 60000 });

async function tableRows(page) {
  return page.$$eval('#cands tbody tr', (trs) => trs.map((tr) => [...tr.querySelectorAll('td')].map((td) => td.textContent)));
}

function expectedRows(search) {
  const n = (x) => Number(x).toLocaleString('ko-KR');
  return search.candidates.map((c, i) => [String(i + 1), ...c.levels, n(c.suppressed), n(c.classes), c.avg_class.toFixed(1), n(c.below_l_classes), c.weighted_loss.toFixed(3)]);
}

async function run(browser, file, tmp) {
  const url = pathToFileURL(path.join(APP, 'dist', file)).href;
  const context = await browser.newContext({ acceptDownloads: true, locale: 'ko-KR' });
  const requests = [];
  const problems = [];
  context.on('request', (r) => { if (r.url() !== url && !/^(blob|data):/.test(r.url())) requests.push(r.url()); });
  const page = await context.newPage();
  page.on('pageerror', (e) => problems.push('pageerror: ' + e.message));
  page.on('console', (m) => { if (m.type() === 'error' || m.type() === 'warning') problems.push(m.type() + ': ' + m.text()); });
  await page.goto(url);
  await page.evaluate(() => window.__pseudocheck.engine.ready);
  assert.equal(await page.evaluate(() => window.__pseudocheck.engine.mode), 'worker', 'the engine runs in a Web Worker');
  const csp = await page.$('meta[http-equiv="Content-Security-Policy"]');
  assert.equal(!!csp, file === 'pseudocheck.html', 'CSP only in the standalone page');

  // 1. the .xlsx through the picker
  const xlsx = path.join(GATE, 'records.xlsx');
  await page.setInputFiles('#file', xlsx);
  await page.waitForSelector('#step-roles:not([hidden])');
  await idle(page);
  const roles = await page.$$eval('#roles select', (ss) => ss.map((s) => s.value));
  assert.deepEqual(roles, ['id', 'id', 'id', 'qi:birth', 'qi:keep', 'qi:region', 'qi:date', 'sensitive'], 'suggested roles');
  const samples = await page.$$eval('#roles td.sample', (tds) => tds.map((t) => t.textContent));
  assert.ok(samples.slice(0, 3).every((s) => s.includes('*')), 'identifier samples are hidden');
  // 2. the reference date and the target
  await page.fill('#ref-date', '2026-12-01');
  await page.dispatchEvent('#ref-date', 'change');
  await page.selectOption('#l', '2');
  await idle(page);
  const want = JSON.parse(cli(xlsx, ['--json']));
  const tiles = await page.$$eval('#risk-tiles .tile .n', (ns) => ns.map((n) => Number(n.textContent.replace(/,/g, ''))));
  const r = want.risk_report.risk;
  assert.deepEqual(tiles, [r.unique, r.below_k_rows, r.classes, r.below_l_classes], 'risk tiles = CLI');
  const notes = await page.textContent('#risk-notes');
  assert.ok(notes.includes('알 수 없는 지역 ' + want.risk_report.unknown[0].count + '개'), 'unread addresses reported: ' + notes);
  const risky = await page.$$eval('#risky tbody tr', (trs) => trs.length);
  assert.equal(risky, Math.min(10, want.risk_report.risky.groups));
  // 3. the candidate table = CLI
  assert.deepEqual(await tableRows(page), expectedRows(want.search), 'candidate table = CLI');
  if (SHOTS) await page.screenshot({ path: path.join(SHOTS, file + '-1.png'), fullPage: true });
  // sorting by deleted rows, then back by number
  await page.click('#cands th[data-sort="suppressed"]');
  const sorted = (await tableRows(page)).map((x) => Number(x[1 + want.search.qi.length].replace(/,/g, '')));
  assert.deepEqual(sorted, [...sorted].sort((a, b) => a - b), 'sorted by deleted rows');
  await page.click('#cands th[data-sort="n"]');
  // 4. pick candidate 2: preview, star mode and back
  await page.click('#cands tbody tr[data-i="1"]');
  await page.waitForFunction(() => document.querySelector('#cands tbody tr[data-i="1"]').getAttribute('aria-selected') === 'true');
  await page.waitForFunction((t) => document.getElementById('pv-summary').textContent.includes(t), want.search.candidates[1].levels[0]);
  await idle(page);
  const pvRows = await page.$$eval('#pv-rows tbody tr', (trs) => trs.length);
  assert.equal(pvRows, 5);
  await page.check('input[name="mode"][value="star"]');
  await page.waitForFunction(() => document.getElementById('pv-summary').textContent.includes('*로 바꾸는 행'));
  await page.check('input[name="mode"][value="delete"]');
  await page.waitForFunction(() => document.getElementById('pv-summary').textContent.includes('지우는 행'));
  if (SHOTS) await page.screenshot({ path: path.join(SHOTS, file + '-2.png'), fullPage: true });
  // 5. downloads = CLI bytes
  const x = path.join(tmp, 'x.xlsx');
  const h = path.join(tmp, 'x.hwpx');
  const d = path.join(tmp, 'x.docx');
  cli(xlsx, ['--apply', '2', '-o', x, '--report', h]);
  cli(xlsx, ['--apply', '2', '--report', d]);
  const got = {
    xlsx: await download(page, '#dl-xlsx'),
    hwpx: await download(page, '#dl-hwpx'),
    docx: await download(page, '#dl-docx'),
  };
  assert.equal(got.xlsx.name, 'records-가명처리.xlsx');
  assert.equal(got.hwpx.name, 'records-검토보고서.hwpx');
  assert.ok(got.xlsx.bytes.equals(fs.readFileSync(x)), '.xlsx = CLI');
  assert.ok(got.hwpx.bytes.equals(fs.readFileSync(h)), '.hwpx = CLI');
  assert.ok(got.docx.bytes.equals(fs.readFileSync(d)), '.docx = CLI');
  fs.writeFileSync(path.join(tmp, 'page.xlsx'), got.xlsx.bytes);
  fs.writeFileSync(path.join(tmp, 'page.docx'), got.docx.bytes);
  fs.writeFileSync(path.join(tmp, 'page.hwpx'), got.hwpx.bytes);

  // 6. the CP949 CSV: same roles, same table (the reference date and l stay)
  const csv = path.join(GATE, 'records_cp949.csv');
  await page.setInputFiles('#file', csv);
  await page.waitForFunction(() => document.querySelector('#fileinfo').textContent.includes('옛 한글 형식'));
  await idle(page);
  assert.deepEqual(await tableRows(page), expectedRows(JSON.parse(cli(csv, ['--json'])).search), 'CP949 CSV candidate table = CLI');

  // 7. a broken file is refused in words
  const bad = path.join(tmp, 'broken.xlsx');
  fs.writeFileSync(bad, fs.readFileSync(xlsx).subarray(0, 3000));
  await page.setInputFiles('#file', bad);
  await page.waitForSelector('#fileinfo .err');
  assert.equal(await page.isVisible('#step-roles'), false);

  assert.deepEqual(requests, [], 'no network requests');
  assert.deepEqual(problems, [], 'no console errors');
  await context.close();
}

(async () => {
  const tmp = fs.mkdtempSync(path.join(os.tmpdir(), 'pseudocheck-e2e-'));
  if (SHOTS) fs.mkdirSync(SHOTS, { recursive: true });
  const browser = await chromium.launch();
  try {
    for (const file of ['pseudocheck.html', 'pseudocheck.artifact.html']) {
      const t0 = Date.now();
      await run(browser, file, tmp);
      console.log(`pseudocheck e2e: ${file} from file:// in Chromium: 10,000-person .xlsx and CP949 CSV, roles, risk, candidate table = CLI, ` +
        `.xlsx/.hwpx/.docx downloads = CLI bytes, broken file refused, worker, 0 network requests, 0 console errors (${((Date.now() - t0) / 1000).toFixed(1)} s)`);
    }
    // the downloaded files for the office check (verify-full)
    if (process.env.PSEUDOCHECK_KEEP) {
      for (const f of ['page.xlsx', 'page.docx', 'page.hwpx']) fs.copyFileSync(path.join(tmp, f), path.join(process.env.PSEUDOCHECK_KEEP, f));
    }
  } finally {
    await browser.close();
    fs.rmSync(tmp, { recursive: true, force: true });
  }
})().catch((e) => { console.error(e); process.exit(1); });
