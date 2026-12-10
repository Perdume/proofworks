// Browser test of the committed pages, opened from disk (file://) in Chromium,
// on the three 300-person surveys from research/surveyreport/gen.py, each as
// UTF-8 CSV, CP949 CSV and .xlsx:
//
//   file through the picker -> questions step: kinds = `surveyreport --json`,
//   이름 and 연락처 left out, the comma options shown -> 학년 picked as the cross
//   question by itself -> title typed -> preview (every question, the cross
//   tables, the masked count) -> .hwpx, .docx and .xlsx downloads named
//   설문결과_제목_날짜 equal the CLI's bytes. Then on survey 1: options pasted
//   for a checkbox question and a kind changed (downloads = CLI with --options
//   and --type), 응답자 구분 as the cross question shows '응답 적음' for the
//   3-person group and hides its numbers on request; an .xls and a broken
//   .xlsx are refused in words. The engine runs in a Web Worker; zero network
//   requests and no console errors throughout; the standalone page carries its
//   Content-Security-Policy.
//
//   LANG=C.UTF-8 node apps/surveyreport/tests/e2e.js SURVEYREPORT_BINARY GATEDIR
//
// SURVEYREPORT_SHOTS=<dir> saves screenshots. SURVEYREPORT_KEEP=<dir> keeps the
// downloads of each survey's .xlsx shape (surveyK.hwpx/.docx/.xlsx) and the
// CLI's analysis of them (surveyK.json) for research/surveyreport/office.py.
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
const SHOTS = process.env.SURVEYREPORT_SHOTS;
const KEEP = process.env.SURVEYREPORT_KEEP;
assert.ok(BIN && GATE, 'usage: e2e.js SURVEYREPORT_BINARY GATEDIR');
const truth = JSON.parse(fs.readFileSync(path.join(GATE, 'truth.json'), 'utf8'));

function cli(file, args) {
  try {
    return execFileSync(BIN, [file, ...args], { encoding: 'utf8', maxBuffer: 1 << 26 });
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
  const S = window.__surveyreport && window.__surveyreport.S;
  return S && S.busy === 0 && document.getElementById('file-status').textContent === '';
}, null, { timeout: 60000 });

// the downloads of the current settings = the CLI's files for `args`
async function downloadsEqualCli(page, file, args, title, today, tmp, keep) {
  const out = ['hwpx', 'docx', 'xlsx'].map((x) => path.join(tmp, 'cli.' + x));
  const want = JSON.parse(cli(file, ['--json', '--title', title, '--date', today, ...args, ...out.flatMap((o) => ['-o', o])]));
  for (const [i, x] of ['hwpx', 'docx', 'xlsx'].entries()) {
    const got = await download(page, '#dl-' + x);
    assert.equal(got.name, `설문결과_${title}_${today.replace(/-/g, '')}.${x}`, 'file name');
    assert.ok(got.bytes.equals(fs.readFileSync(out[i])), `${path.basename(file)}: .${x} = CLI ${args.join(' ')}`);
    if (keep) fs.writeFileSync(keep + '.' + x, got.bytes);
  }
  if (keep) fs.writeFileSync(keep + '.json', JSON.stringify(want));
  return want;
}

async function openSurvey(page, file) {
  const before = await page.evaluate(() => window.__surveyreport.S.gen);
  await page.setInputFiles('#file', file);
  await page.waitForFunction((g) => window.__surveyreport.S.gen > g && window.__surveyreport.S.analysis, before);
  await page.waitForSelector('#step-preview:not([hidden])');
  await idle(page);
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
  await page.evaluate(() => window.__surveyreport.engine.ready);
  assert.equal(await page.evaluate(() => window.__surveyreport.engine.mode), 'worker', 'the engine runs in a Web Worker');
  const csp = await page.$('meta[http-equiv="Content-Security-Policy"]');
  assert.equal(!!csp, file === 'surveyreport.html', 'CSP only in the standalone page');
  const today = await page.evaluate(() => { const d = new Date(); return d.getFullYear() + '-' + String(d.getMonth() + 1).padStart(2, '0') + '-' + String(d.getDate()).padStart(2, '0'); });
  let files = 0;

  for (const k of [1, 2, 3]) {
    const tr = truth['survey' + k];
    for (const shape of ['_utf8.csv', '_cp949.csv', '.xlsx']) {
      const f = path.join(GATE, 'survey' + k + shape);
      await openSurvey(page, f);
      const want = JSON.parse(cli(f, ['--json']));
      // the questions step
      const kinds = await page.$$eval('#questions .q', (qs) => qs.map((q) => [Number(q.dataset.col), q.querySelector('select[data-act="kind"]').value, q.querySelector('input[data-act="include"]').checked]));
      kinds.sort((a, b) => a[0] - b[0]);
      assert.deepEqual(kinds.map((x) => x[1]), want.columns.map((c) => c.kind), `survey${k}${shape}: kinds = CLI`);
      assert.deepEqual(kinds.map((x) => x[2]), tr.columns.map((c) => c.kind !== 'personal' && c.kind !== 'timestamp'), `survey${k}${shape}: 이름·연락처 left out`);
      const chips = await page.$$eval('#questions .q[data-col="6"] .chip', (cs) => cs.map((c) => [c.textContent, c.classList.contains('unsure')]));
      assert.deepEqual(chips, [['급식', false], ['방과후', false], ['상담, 진로 지도', true], ['동아리', false]], 'comma option shown and marked');
      // 학년 is the cross question by itself
      assert.equal(await page.inputValue('#group'), '3', `survey${k}${shape}: 학년 picked as the cross question`);
      // the title, then the preview
      await page.fill('#title', tr.title);
      await page.dispatchEvent('#title', 'input');
      await page.dispatchEvent('#title', 'change');
      await page.waitForFunction((t) => document.getElementById('pv-summary').textContent.includes(t), tr.title);
      await idle(page);
      const pv = await page.textContent('#preview');
      for (const c of tr.columns.filter((c) => c.kind !== 'personal' && c.kind !== 'timestamp')) {
        const t = c.kind === 'grid' ? /\[(.+)\]$/.exec(c.title)[1] : c.title.replace(/^\d+\.\s*/, '');
        assert.ok(pv.includes(t), `survey${k}${shape}: preview shows ${t}`);
      }
      assert.ok(pv.includes('학년별') || pv.includes('학년'), 'cross section');
      const notes = await page.textContent('#pv-notes');
      assert.ok(notes.includes(`개인정보 ${want.masked}건`), `survey${k}${shape}: masked count shown: ${notes}`);
      const svg = await page.$$eval('#preview svg.svgbar', (s) => s.length);
      assert.ok(svg > 20, 'SVG bars');
      // downloads = CLI bytes
      const keep = KEEP && shape === '.xlsx' && file === 'surveyreport.html' ? path.join(KEEP, 'survey' + k) : null;
      await downloadsEqualCli(page, f, ['--by', '학년'], tr.title, today, tmp, keep);
      files++;
      if (SHOTS && k === 1 && shape === '_utf8.csv') await page.screenshot({ path: path.join(SHOTS, file + '-1.png'), fullPage: true });
    }
  }

  // survey 1 again: paste options, change a kind
  const f1 = path.join(GATE, 'survey1_utf8.csv');
  const t1 = truth.survey1.title;
  await openSurvey(page, f1);
  await page.fill('#title', t1);
  await page.dispatchEvent('#title', 'change');
  await page.click('#questions .q[data-col="6"] [data-act="paste"]');
  await page.fill('#paste-6', '급식\n방과후\n상담\n진로 지도\n동아리');
  await page.click('#questions .q[data-col="6"] [data-act="apply"]');
  await page.waitForFunction(() => [...document.querySelectorAll('#questions .q[data-col="6"] .chip')].map((c) => c.textContent).join('|') === '급식|방과후|상담|진로 지도|동아리');
  await page.selectOption('#questions .q[data-col="12"] select[data-act="kind"]', 'single');
  await page.waitForFunction(() => window.__surveyreport.S.cols[12].kind === 'single');
  await idle(page);
  await downloadsEqualCli(page, f1, ['--by', '학년', '--options', '4. 필요한 지원을 모두 고르세요=급식|방과후|상담|진로 지도|동아리', '--type', '8. 주당 독서 시간(시간)=single'], t1, today, tmp);

  // 응답자 구분 as the cross question: the 3-person group
  await page.selectOption('#group', '4');
  await page.waitForFunction(() => document.getElementById('pv-notes').textContent.includes('응답 적음'));
  await idle(page);
  const small = await page.$$eval('#preview tr.small', (trs) => trs.map((tr) => tr.textContent));
  assert.ok(small.length > 0 && small.every((t) => t.startsWith('지역 주민') && t.includes('응답 적음')), 'small group tagged: ' + small[0]);
  await page.check('#hide-small');
  await page.waitForFunction(() => document.querySelector('#preview tr.small td.nr') && document.querySelector('#preview tr.small td.nr').textContent === '-');
  await idle(page);
  if (SHOTS) await page.screenshot({ path: path.join(SHOTS, file + '-2.png'), fullPage: true });
  await downloadsEqualCli(page, f1, ['--by', '2. 응답자 구분', '--hide-small', '--options', '4. 필요한 지원을 모두 고르세요=급식|방과후|상담|진로 지도|동아리', '--type', '8. 주당 독서 시간(시간)=single'], t1, today, tmp);
  await page.uncheck('#hide-small');

  // refused in words: an .xls and a broken .xlsx
  const xls = path.join(tmp, 'old.xls');
  fs.writeFileSync(xls, Buffer.concat([Buffer.from([0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1]), Buffer.alloc(1024)]));
  await page.setInputFiles('#file', xls);
  await page.waitForSelector('#fileinfo .err');
  assert.ok((await page.textContent('#fileinfo .err')).includes('.xlsx'), '.xls: save as .xlsx');
  assert.equal(await page.isVisible('#step-questions'), false);
  const bad = path.join(tmp, 'broken.xlsx');
  fs.writeFileSync(bad, fs.readFileSync(path.join(GATE, 'survey1.xlsx')).subarray(0, 3000));
  await page.setInputFiles('#file', bad);
  await page.waitForFunction(() => /\.xlsx|엑셀|파일/.test((document.querySelector('#fileinfo .err') || {}).textContent || '') && !/옛 엑셀/.test(document.querySelector('#fileinfo .err').textContent));
  assert.equal(await page.isVisible('#step-questions'), false);

  assert.deepEqual(requests, [], 'no network requests');
  assert.deepEqual(problems, [], 'no console errors');
  await context.close();
  return files;
}

(async () => {
  const tmp = fs.mkdtempSync(path.join(os.tmpdir(), 'surveyreport-e2e-'));
  if (SHOTS) fs.mkdirSync(SHOTS, { recursive: true });
  if (KEEP) fs.mkdirSync(KEEP, { recursive: true });
  const browser = await chromium.launch();
  try {
    for (const file of ['surveyreport.html', 'surveyreport.artifact.html']) {
      const t0 = Date.now();
      const n = await run(browser, file, tmp);
      console.log(`surveyreport e2e: ${file} from file:// in Chromium: ${n} files (3 surveys × UTF-8 CSV, CP949 CSV, .xlsx), kinds = CLI, ` +
        `이름·연락처 left out, 학년 picked, .hwpx/.docx/.xlsx downloads = CLI bytes, pasted options and a changed kind = CLI, '응답 적음' and hiding, ` +
        `.xls and broken file refused, worker, 0 network requests, 0 console errors (${((Date.now() - t0) / 1000).toFixed(1)} s)`);
    }
  } finally {
    await browser.close();
    fs.rmSync(tmp, { recursive: true, force: true });
  }
})().catch((e) => { console.error(e); process.exit(1); });
