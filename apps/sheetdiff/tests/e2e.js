// Browser test of the committed pages, opened from disk (file://) in Chromium:
// two files through the pickers -> comparison -> key and option changes ->
// report and CSV downloads compared byte for byte with the engine run in Node,
// two files dropped at once, the sample, a broken file, the engine in a Web
// Worker, zero network requests and no console errors throughout.
//
//   node apps/sheetdiff/tests/e2e.js     (needs require('playwright') with Chromium)
//
// SHEETDIFF_SHOTS=<dir> saves screenshots.
'use strict';
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const { pathToFileURL } = require('node:url');
const { chromium } = require('playwright');

const APP = path.join(__dirname, '..');
const FIX = path.join(__dirname, 'fixtures');
const golden = JSON.parse(fs.readFileSync(path.join(__dirname, 'golden.json'), 'utf8'));
const G = Object.fromEntries(golden.cases.map((c) => [c.name, c]));
const SHOTS = process.env.SHEETDIFF_SHOTS;

function pack(a, b) {
  const out = new Uint8Array(4 + a.length + b.length);
  new DataView(out.buffer).setUint32(0, a.length, true);
  out.set(a, 4);
  out.set(b, 4 + a.length);
  return out;
}

async function nodeEngine(file) {
  const html = fs.readFileSync(path.join(APP, 'dist', file), 'utf8');
  const b64 = /const SHEETDIFF_WASM_B64 = "([A-Za-z0-9+/=]*)";/.exec(html)[1];
  const glue = /<script id="glue">([\s\S]*?)<\/script>/.exec(html)[1];
  const sheetdiffGlue = new Function(glue + '\nreturn sheetdiffGlue;')();
  const { instance } = await WebAssembly.instantiate(Buffer.from(b64, 'base64'), {});
  return sheetdiffGlue(instance);
}

// The name comes from the link's download attribute: headless Chromium here
// reports a non-ASCII blob download as "download", whatever the attribute says.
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

const tileCounts = (page) => page.$$eval('#tiles .tile .n', (ns) => ns.map((n) => Number(n.textContent.replace(/,/g, ''))));
const waitCounts = async (page, want) => {
  await page.waitForFunction((w) => {
    const ns = [...document.querySelectorAll('#tiles .tile .n')].map((n) => Number(n.textContent.replace(/,/g, '')));
    return JSON.stringify(ns) === JSON.stringify(w);
  }, want, { timeout: 10000 }).catch(async () => assert.deepEqual(await tileCounts(page), want));
};
const countsOf = (s) => [s.added + s.removed + s.changed_rows, s.added, s.removed, s.changed_rows];

async function run(browser, file) {
  const url = pathToFileURL(path.join(APP, 'dist', file)).href;
  const call = await nodeEngine(file);
  const context = await browser.newContext({ acceptDownloads: true, locale: 'ko-KR' });
  const requests = [];
  const problems = [];
  context.on('request', (r) => { if (r.url() !== url && !/^(blob|data):/.test(r.url())) requests.push(r.url()); });
  const page = await context.newPage();
  page.on('pageerror', (e) => problems.push('pageerror: ' + e.message));
  page.on('console', (m) => { if (m.type() === 'error' || m.type() === 'warning') problems.push(m.type() + ': ' + m.text()); });
  await page.goto(url);
  await page.evaluate(() => window.__sheetdiffEngine.ready);
  assert.equal(await page.evaluate(() => window.__sheetdiffEngine.mode), 'worker', 'the engine runs in a Web Worker');
  assert.equal(await page.isVisible('#step-result'), false);

  // roster: two .xlsx through the file pickers; hidden sheet and title row skipped, 사번 recommended
  const roster = G.roster;
  await page.setInputFiles('#file-a', path.join(FIX, roster.old));
  await page.setInputFiles('#file-b', path.join(FIX, roster.new));
  await waitCounts(page, countsOf(roster.compare.summary));
  assert.equal(await page.$eval('#key', (s) => s.options[s.selectedIndex].textContent), '사번 (추천)');
  assert.equal(await page.$eval('#info-a [data-act="sheet"]', (s) => s.options[s.selectedIndex].textContent.startsWith('명단')), true);
  assert.equal(await page.$eval('#info-a [data-act="header"]', (s) => s.value), '2');
  const shownRows = await page.$$eval('#result tbody tr', (rs) => rs.map((r) => r.className));
  assert.deepEqual(shownRows, roster.compare.rows.map((r) => r.t));
  const changedCell = await page.$eval('#result tr.chg td.changed', (td) => td.textContent);
  assert.equal(changedCell, '개발팀플랫폼팀');
  if (SHOTS) await page.screenshot({ path: path.join(SHOTS, file + '-roster.png'), fullPage: true });

  // downloads: the report and CSV are exactly what the engine gives for the page's options
  const opts = {
    sheet_a: 1, header_a: 2, sheet_b: 0, header_b: 2, key: null, trim: true, commas: true, case: false, order: false,
    name_a: roster.old, name_b: roster.new,
  };
  const input = pack(fs.readFileSync(path.join(FIX, roster.old)), fs.readFileSync(path.join(FIX, roster.new)));
  const rep = await download(page, '#dl-xlsx');
  assert.equal(rep.name, '비교_roster-old_roster-new.xlsx');
  assert.ok(Buffer.from(call('report', input, opts).data).equals(rep.bytes), 'report bytes');
  const csv = await download(page, '#dl-csv');
  assert.equal(csv.name, '비교_roster-old_roster-new.csv');
  assert.ok(Buffer.from(call('csv', input, opts).data).equals(csv.bytes), 'csv bytes');
  await page.waitForFunction(() => document.querySelector('#save-status').textContent.includes('저장했어요'));

  // option: spaces count -> 강하은's trailing space becomes a change
  await page.uncheck('#opt-trim');
  await waitCounts(page, countsOf(G['roster-exact'].compare.summary));
  await page.check('#opt-trim');
  // key: by name, then row order; filter tiles and search
  await page.selectOption('#key', JSON.stringify(['이름']));
  await waitCounts(page, countsOf(G['roster-by-name'].compare.summary));
  await page.selectOption('#key', '[]');
  await page.waitForFunction(() => document.querySelector('#key-note').textContent.includes('줄 순서'));
  await page.selectOption('#key', JSON.stringify(['사번']));
  await waitCounts(page, countsOf(roster.compare.summary));
  await page.click('#tiles .tile.add');
  assert.deepEqual(await page.$$eval('#result tbody tr', (rs) => rs.map((r) => r.className)), ['add', 'add']);
  await page.click('#tiles .tile.all');
  await page.fill('#search', '조도윤');
  await page.waitForFunction(() => document.querySelectorAll('#result tbody tr').length === 1);
  assert.equal(await page.$eval('#result tbody tr', (r) => r.className), 'del');
  await page.fill('#search', '');

  // vendors: header order differs, renamed column noted, 1,000 = 1000
  const v = G.vendors;
  await page.setInputFiles('#file-a', path.join(FIX, v.old));
  await page.setInputFiles('#file-b', path.join(FIX, v.new));
  await waitCounts(page, countsOf(v.compare.summary));
  const notes = await page.$eval('#notes', (n) => n.textContent);
  assert.ok(notes.includes('단가(원) → 단가') && notes.includes('이메일') && notes.includes('팩스'), notes);
  await page.uncheck('#opt-commas');
  // (vendors-commas also ignores case, which changes nothing in these files)
  await waitCounts(page, countsOf(G['vendors-commas'].compare.summary));
  await page.check('#opt-commas');

  // stock: duplicate key warning when 품번 is chosen
  const st = G['stock-dup-key'];
  await page.setInputFiles('#file-a', path.join(FIX, st.old));
  await page.setInputFiles('#file-b', path.join(FIX, st.new));
  await page.waitForFunction(() => document.querySelectorAll('#tiles .tile').length === 4);
  await page.selectOption('#key', JSON.stringify(['품번']));
  await waitCounts(page, countsOf(st.compare.summary));
  await page.waitForFunction(() => document.querySelector('#notes').textContent.includes("'A-103'가 2번"));

  // CP949 CSV against the same list kept as .xlsx; then swap old and new
  const m = G['mixed-csv-xlsx'];
  await page.setInputFiles('#file-a', path.join(FIX, m.old));
  await page.setInputFiles('#file-b', path.join(FIX, m.new));
  await waitCounts(page, countsOf(m.compare.summary));
  assert.ok((await page.$eval('#info-a', (n) => n.textContent)).includes('옛 한글 형식'));
  await page.click('#swap');
  const s = m.compare.summary;
  await waitCounts(page, [s.added + s.removed + s.changed_rows, s.removed, s.added, s.changed_rows]);
  if (SHOTS) await page.screenshot({ path: path.join(SHOTS, file + '-mixed.png'), fullPage: true });

  // two files dropped at once on the old slot: the older file becomes the old version
  const memo = G.memo;
  const pair = await page.evaluateHandle(async ([a, b]) => {
    const dt = new DataTransfer();
    dt.items.add(new File([Uint8Array.from(atob(a[1]), (c) => c.charCodeAt(0))], a[0], { lastModified: 2000 }));
    dt.items.add(new File([Uint8Array.from(atob(b[1]), (c) => c.charCodeAt(0))], b[0], { lastModified: 1000 }));
    return dt;
  }, [[memo.new, fs.readFileSync(path.join(FIX, memo.new)).toString('base64')], [memo.old, fs.readFileSync(path.join(FIX, memo.old)).toString('base64')]]);
  await page.dispatchEvent('#slot-a', 'drop', { dataTransfer: pair });
  await waitCounts(page, countsOf(memo.compare.summary));
  assert.ok((await page.$eval('#info-a .fname', (n) => n.textContent)) === memo.old);

  // a file that is not a spreadsheet is explained, not a crash
  await page.setInputFiles('#file-b', { name: 'broken.xlsx', mimeType: 'application/octet-stream', buffer: Buffer.from('PK\x03\x04 not really') });
  await page.waitForFunction(() => document.querySelector('#info-b .err') !== null);
  assert.equal(await page.isVisible('#step-result'), false);

  // the sample
  await page.click('#sample');
  await waitCounts(page, [5, 1, 1, 3]); // 한지민 added, 조도윤 removed; 직급, 부서, 내선 changed
  if (SHOTS) await page.screenshot({ path: path.join(SHOTS, file + '-sample.png'), fullPage: true });

  assert.deepEqual(requests, [], 'network requests');
  assert.deepEqual(problems, [], 'console errors');
  await context.close();
}

(async () => {
  const browser = await chromium.launch();
  let failed = 0;
  for (const file of ['sheetdiff.html', 'sheetdiff.artifact.html']) {
    try {
      await run(browser, file);
      console.log('e2e ' + file + ': ok');
    } catch (e) {
      failed++;
      console.log('FAIL e2e ' + file + '\n  ' + String(e.stack || e).split('\n').slice(0, 8).join('\n  '));
    }
  }
  await browser.close();
  process.exit(failed ? 1 : 0);
})();
