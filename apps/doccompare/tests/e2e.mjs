// End-to-end in Chromium (Playwright): open both editions of the page from file://, drop two
// files on it (a Word file and a Hangul .hwp file), read the verdict and the change list, step
// to the next change, switch views, turn an option off, download the report and the change list
// and compare both with the CLI byte for byte, then paste text into a box, drop a PDF of the new
// version (small pages, header and page numbers), refuse a scanned PDF and run the example. Fails on any network request, console error or page error.
// usage: node e2e.mjs <dist dir> <doccompare binary> <fixtures dir> [screenshot dir]
import fs from 'node:fs';
import path from 'node:path';
import os from 'node:os';
import { execFileSync } from 'node:child_process';
import { createRequire } from 'node:module';
const require = createRequire(import.meta.url);
const { chromium } = require('playwright');

const [dist, cli, fixtures, shots] = process.argv.slice(2);
const tmp = fs.mkdtempSync(path.join(os.tmpdir(), 'doccompare-e2e-'));
const A = 'contract-v1.docx', B = 'contract-v2.hwp';
const cliBytes = (args) => {
  const out = path.join(tmp, 'cli.out');
  execFileSync(cli, [...args, '-o', out], { stdio: 'pipe' });
  return fs.readFileSync(out);
};
// a UTF-8 locale, or Chromium on Linux names Korean downloads "download"
const browser = await chromium.launch({ env: { ...process.env, LANG: 'C.UTF-8', LC_ALL: 'C.UTF-8' } });
const results = [];
for (const edition of ['doccompare.html', 'doccompare.artifact.html']) {
  const ctx = await browser.newContext({ acceptDownloads: true, viewport: { width: 1280, height: 900 } });
  const page = await ctx.newPage();
  const requests = [], errors = [];
  page.on('request', (r) => { const u = r.url(); if (!u.startsWith('file:') && !u.startsWith('blob:') && !u.startsWith('data:')) requests.push(u); });
  page.on('console', (m) => { if (m.type() === 'error') errors.push(m.text()); });
  page.on('pageerror', (e) => errors.push(String(e)));
  await page.goto('file://' + path.resolve(dist, edition));
  const headline = async (want) => {
    await page.waitForFunction((w) => !document.querySelector('#result').classList.contains('hidden') &&
      document.querySelector('#headline').textContent.includes(w), want);
  };

  // drop both files on the page at once: the older one becomes the old version
  const files = [[B, 1767225600000], [A, 1764547200000]].map(([f, t]) => ({ name: f, t, data: [...fs.readFileSync(path.join(fixtures, f))] }));
  const dt = await page.evaluateHandle((fs) => {
    const dt = new DataTransfer();
    for (const f of fs) dt.items.add(new File([new Uint8Array(f.data)], f.name, { lastModified: f.t }));
    return dt;
  }, files);
  await page.dispatchEvent('body', 'drop', { dataTransfer: dt });
  await headline('바뀐 곳 16곳, 그중 꼭 확인할 곳 12곳');
  const names = [await page.textContent('#fname-a'), await page.textContent('#fname-b')];
  if (!names[0].startsWith(A) || !names[1].startsWith(B)) throw new Error('drop order: ' + names.join(' | '));
  const listed = await page.$$eval('#all-list li[data-n]', (l) => l.length);
  const key = await page.$$eval('#key-list li[data-n]', (l) => l.length);
  if (listed !== 16 || key !== 12) throw new Error(`${listed} changes listed, ${key} key`);
  const amount = await page.textContent('#key-list li[data-n="4"]');
  if (!amount.includes('금액') || !amount.includes('제4조(계약 금액)') || !amount.includes('9,400,000원') || !amount.includes('9,900,000원')) throw new Error('change 4: ' + amount);
  const facts = await page.textContent('#facts');
  if (!facts.includes('표 안 5곳') || !facts.includes('이동 1')) throw new Error('facts: ' + facts);
  // side by side: both columns, a table row, the change marks
  if (!(await page.$('#view .sv .row.chg .col.a del.d')) || !(await page.$('#view .sv .col.b ins.i')) || !(await page.$('#view .tr .td'))) throw new Error('side-by-side view incomplete');
  // next change: position, highlight in the document and in the list
  await page.click('#next');
  await page.click('#next');
  if ((await page.textContent('#pos')).trim() !== '2 / 16') throw new Error('pos ' + await page.textContent('#pos'));
  const marked = await page.$$eval('#view .cur', (e) => e.map((x) => x.dataset.c));
  if (!marked.length || marked.some((c) => c !== '2') || !(await page.$('#all-list li.cur[data-n="2"]'))) throw new Error('change 2 not marked: ' + marked);
  if (shots && edition === 'doccompare.html') await page.screenshot({ path: path.join(shots, 'side.png') });
  // inline view keeps the current change
  await page.click('.seg button[data-view=inline]');
  await page.waitForSelector('#view .iv');
  if (!(await page.$('#view .iv .cur[data-c="2"]'))) throw new Error('inline view lost the current change');
  if (shots && edition === 'doccompare.html') await page.screenshot({ path: path.join(shots, 'inline.png') });
  await page.click('.seg button[data-view=side]');
  await page.waitForSelector('#view .sv');

  // downloads = the CLI's bytes (the report carries the time the page put in it)
  const pa = path.join(fixtures, A), pb = path.join(fixtures, B);
  const [dl] = await Promise.all([page.waitForEvent('download'), page.click('#get-report')]);
  const got = path.join(tmp, 'got.html');
  await dl.saveAs(got);
  if (dl.suggestedFilename() !== '문서 비교 보고서 - contract-v2.html') throw new Error('report name ' + dl.suggestedFilename());
  const report = fs.readFileSync(got);
  const date = report.toString('utf8').match(/<th>만든 때<\/th><td>([^<]*)<\/td>/)[1];
  if (Buffer.compare(report, cliBytes(['report', '--date', date, pa, pb])) !== 0) throw new Error(edition + ': report differs from the CLI');
  // moves off: the moved paragraph is a deletion and an insertion; the CSV follows the option
  await page.uncheck('#o-moves');
  await page.waitForFunction(() => !document.querySelector('#facts').textContent.includes('이동'));
  const [dl2] = await Promise.all([page.waitForEvent('download'), page.click('#get-csv')]);
  const gotCsv = path.join(tmp, 'got.csv');
  await dl2.saveAs(gotCsv);
  if (dl2.suggestedFilename() !== '바뀐 곳 목록 - contract-v2.csv') throw new Error('csv name ' + dl2.suggestedFilename());
  if (Buffer.compare(fs.readFileSync(gotCsv), cliBytes(['csv', '--no-moves', pa, pb])) !== 0) throw new Error(edition + ': CSV differs from the CLI');
  await page.check('#o-moves');
  await page.waitForFunction(() => document.querySelector('#facts').textContent.includes('이동 1'));

  // paste the old version as text
  await page.click('.mode button[data-side=a][data-mode=paste]');
  await page.fill('#paste-a', fs.readFileSync(path.join(fixtures, 'contract-v1.txt'), 'utf8'));
  await page.waitForFunction(() => document.querySelector('#files').textContent.includes('붙여넣은 글'));
  await headline('바뀐 곳 16곳');
  // a PDF of the new version: the same 16 changes
  await page.setInputFiles('#file-b', path.join(fixtures, 'contract-v2-paged.pdf'));
  await page.waitForFunction(() => document.querySelector('#files').textContent.includes('contract-v2-paged.pdf'));
  await headline('바뀐 곳 16곳, 그중 꼭 확인할 곳 12곳');
  // a scanned PDF on the new side: the reason, on that side
  await page.setInputFiles('#file-b', path.join(fixtures, 'contract-scan.pdf'));
  await page.waitForFunction(() => !document.querySelector('#error').classList.contains('hidden'));
  const err = await page.textContent('#error');
  if (!err.includes('쪽이 모두 그림인 PDF') || !(await page.$('#slot-b.bad')) || !(await page.$('#result.hidden'))) throw new Error('pdf refusal: ' + err);
  if (shots && edition === 'doccompare.html') await page.screenshot({ path: path.join(shots, 'pdf.png') });
  // the example (Word with automatic article numbers -> .hwp), from a fresh page
  await page.reload();
  await page.click('#try');
  await headline('바뀐 곳 16곳, 그중 꼭 확인할 곳 12곳');
  if (shots && edition === 'doccompare.html') await page.screenshot({ path: path.join(shots, 'example.png'), fullPage: true });

  if (requests.length) throw new Error(`${edition}: network requests: ${requests.join(' ')}`);
  if (errors.length) throw new Error(`${edition}: console errors: ${errors.join(' | ')}`);
  results.push(`${edition}: 16 changes (12 key), report and CSV = CLI bytes`);
  await ctx.close();
}
// the downloaded report opened on its own: nothing loads from anywhere
{
  const ctx = await browser.newContext();
  const page = await ctx.newPage();
  const requests = [];
  page.on('request', (r) => { if (!r.url().startsWith('file:')) requests.push(r.url()); });
  const rep = path.join(tmp, 'report.html');
  execFileSync(cli, ['report', '--date', '2026. 12. 9. 09:00', path.join(fixtures, A), path.join(fixtures, B), '-o', rep]);
  await page.goto('file://' + rep);
  const h1 = await page.textContent('h1');
  if (!h1.includes('바뀐 곳 16곳') || requests.length) throw new Error(`report page: ${h1} ${requests}`);
  await page.emulateMedia({ media: 'print' });
  const pdf = await page.pdf({ format: 'A4' });
  if (pdf.length < 10000) throw new Error('report does not print');
  results.push(`report page prints (${Math.round(pdf.length / 1024)} KB PDF), 0 requests`);
  await ctx.close();
}
await browser.close();
fs.rmSync(tmp, { recursive: true });
console.log(`app e2e (Chromium, file://): ${results.join('; ')}; drop, next change, views, options, paste, PDF, scanned PDF refusal, example ok; 0 network requests, 0 console errors`);
