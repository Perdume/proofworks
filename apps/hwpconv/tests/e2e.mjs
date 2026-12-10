// End-to-end in Chromium (Playwright): open dist/hwpconv.html (and the artifact
// edition) from file://, and do what a user does:
//   1. pick four .hwp files at once (a readable one, the same document saved
//      uncompressed, a distribution (배포용) document, a damaged file): the list
//      says which can be converted, the preview shows the tables and pictures,
//      the report lists what moves and what does not
//   2. download HWPX, Word, Markdown, text and the pictures zip: each must be
//      the CLI's bytes with the CLI's file name
//   3. the locked file explains itself and offers no download; the damaged one too
//   4. "모두 한 번에 받기" as Word: the zip = the CLI's zip of the same files
//   5. "글만 복사": the clipboard gets `hwpconv text`
//   6. remove files, clear, then drop a file on the page
// Fails on any network request, console error or page error.
// usage: node e2e.mjs <dist dir> <hwpconv binary> <work dir> [screenshot dir]
import fs from 'node:fs';
import path from 'node:path';
import { execFileSync } from 'node:child_process';
import { createRequire } from 'node:module';
import { fileURLToPath } from 'node:url';
const require = createRequire(import.meta.url);
const { chromium } = require('playwright');

const here = path.dirname(fileURLToPath(import.meta.url));
const data = path.join(here, '..', '..', '..', 'crates', 'hwpconv', 'tests', 'data');
const [dist, cli, work, shots] = process.argv.slice(2);
fs.rmSync(work, { recursive: true, force: true });
fs.mkdirSync(work, { recursive: true });
const run = (args) => {
  try { return execFileSync(cli, args, { stdio: 'pipe', maxBuffer: 64 << 20 }); } catch (e) { if (e.status === 1 || e.status === 3) return e.stdout; throw e; }
};
const cliFile = (cmd, files) => { const out = path.join(work, 'want'); fs.rmSync(out, { force: true }); run([cmd, ...files, '-o', out]); return fs.readFileSync(out); };
const fx = (f) => path.join(data, f);
const four = ['보도자료.hwp', '압축 안 함.hwp', '배포용.hwp', '깨짐.hwp'].map(fx);
const report = JSON.parse(run(['report', '--json', fx('보도자료.hwp')]).toString());

// a UTF-8 locale, or Chromium on Linux names Korean downloads "download"
const browser = await chromium.launch({ env: { ...process.env, LANG: 'C.UTF-8', LC_ALL: 'C.UTF-8' } });
const results = [];
for (const edition of ['hwpconv.html', 'hwpconv.artifact.html']) {
  const ctx = await browser.newContext({ acceptDownloads: true, viewport: { width: 1280, height: 900 } });
  await ctx.grantPermissions(['clipboard-read', 'clipboard-write']).catch(() => {});
  const page = await ctx.newPage();
  const requests = [], errors = [];
  page.on('request', (r) => { const u = r.url(); if (!u.startsWith('file:') && !u.startsWith('blob:') && !u.startsWith('data:')) requests.push(u); });
  page.on('console', (m) => { if (m.type() === 'error') errors.push(m.text()); });
  page.on('pageerror', (e) => errors.push(String(e)));
  await page.goto('file://' + path.resolve(dist, edition));
  await page.waitForSelector('body[data-ready=yes]');
  if (shots && edition === 'hwpconv.html') await page.screenshot({ path: path.join(shots, 'empty.png') });
  const download = async (button, want, name, statusId = 'status') => {
    const [dl] = await Promise.all([page.waitForEvent('download'), page.click(button)]);
    const got = path.join(work, 'got');
    await dl.saveAs(got);
    if (Buffer.compare(fs.readFileSync(got), want) !== 0) throw new Error(`${edition}: ${button} download differs from the CLI`);
    if (dl.suggestedFilename() !== name) throw new Error(`${edition}: ${button} file name ${dl.suggestedFilename()}, want ${name}`);
    await page.waitForFunction((id) => /ok|warn/.test(document.getElementById(id).className), statusId);
  };

  // 1. four files at once
  await page.setInputFiles('#file', four);
  await page.waitForSelector('body[data-shown="4"]');
  const chips = await page.$$eval('#files .chip', (c) => c.map((x) => x.textContent));
  if (chips.join('|') !== '바꿀 수 있어요|바꿀 수 있어요|잠긴 문서|바꿀 수 없어요') throw new Error(`${edition}: file list ${chips}`);
  if (!(await page.textContent('#diag-title')).includes('보도자료')) throw new Error(`${edition}: the first file is not shown`);
  const tables = await page.$$eval('#preview table', (t) => t.length);
  // the PNG drawn; the fixture's JPEG (a header only) and the non-picture shown as labels
  await page.waitForFunction(() => document.querySelectorAll('#preview img, #preview .pic').length === 3 && [...document.querySelectorAll('#preview img')].every((i) => i.complete));
  const imgs = await page.$$eval('#preview img', (t) => t.filter((i) => i.naturalWidth > 0).length);
  if (tables !== 3 || imgs !== 1) throw new Error(`${edition}: preview has ${tables} tables, ${imgs} pictures drawn`);
  if ((await page.$$eval('#preview td[rowspan="2"]', (t) => t.length)) !== 1) throw new Error(`${edition}: merged cell missing in the preview`);
  const lines = await page.$$eval('#report-lines li', (l) => l.map((x) => x.textContent));
  if (lines.length !== report.lines.length || !lines.every((l, i) => l.endsWith(report.lines[i].text))) throw new Error(`${edition}: report lines differ from the CLI`);
  if (shots && edition === 'hwpconv.html') await page.screenshot({ path: path.join(shots, 'files.png'), fullPage: true });

  // 2. every format of the first file
  for (const [btn, cmd, name] of [
    ['#get-hwpx', 'hwpx', '보도자료.hwpx'], ['#get-docx', 'docx', '보도자료.docx'], ['#get-md', 'md', '보도자료.md'],
    ['#get-txt', 'text', '보도자료.txt'], ['#get-images', 'images', '보도자료-그림.zip'],
  ]) await download(btn, cliFile(cmd, [fx('보도자료.hwp')]), name);

  // 3. the locked and the damaged file
  await page.click('#files li:nth-child(3) .pick-file');
  await page.waitForSelector('#locked:not([hidden])');
  if (!(await page.isHidden('#get-one'))) throw new Error(`${edition}: downloads offered for a locked file`);
  if (!(await page.textContent('#locked')).includes('배포용')) throw new Error(`${edition}: the locked file does not say why`);
  if ((await page.$$eval('#locked-steps li', (l) => l.length)) !== 3) throw new Error(`${edition}: no steps for the locked file`);
  if (shots && edition === 'hwpconv.html') await page.screenshot({ path: path.join(shots, 'locked.png'), fullPage: true });
  await page.click('#files li:nth-child(4) .pick-file');
  await page.waitForSelector('#locked.bad');
  if (!(await page.textContent('#locked-why')).includes('손상')) throw new Error(`${edition}: the damaged file does not say why`);

  // 4. all at once as Word
  await page.check('input[name=all][value=docx]');
  await download('#get-zip', cliFile('docx', four), '한글 변환 2개 (docx).zip', 'status-all');
  if (!(await page.textContent('#status-all')).includes('못 바꾼 2개')) throw new Error(`${edition}: the zip status does not name the files left out`);

  // 5. copy the text of the second file
  await page.click('#files li:nth-child(2) .pick-file');
  await page.waitForSelector('#get-one:not([hidden])');
  await page.evaluate(() => { delete document.body.dataset.copied; });
  await page.click('#copy-text');
  await page.waitForSelector('body[data-copied=yes]');
  const copied = await page.evaluate(() => navigator.clipboard.readText().catch(() => null));
  if (copied !== null && copied !== run(['text', fx('압축 안 함.hwp')]).toString()) throw new Error(`${edition}: copied text differs from \`hwpconv text\``);

  // 6. remove, clear, drop
  await page.click('#files li:nth-child(4) .rm');
  if ((await page.$$eval('#files li', (l) => l.length)) !== 3) throw new Error(`${edition}: remove`);
  await page.click('#clear');
  await page.waitForSelector('#out', { state: 'hidden' });
  const b64 = fs.readFileSync(fx('압축 안 함.hwp')).toString('base64');
  await page.evaluate((b) => {
    const bytes = Uint8Array.from(atob(b), (c) => c.charCodeAt(0));
    const dt = new DataTransfer();
    dt.items.add(new File([bytes], '끌어 놓은 문서.hwp'));
    document.querySelector('#drop').dispatchEvent(new DragEvent('drop', { dataTransfer: dt, bubbles: true, cancelable: true }));
  }, b64);
  await page.waitForSelector('#out:not([hidden]) #get-one:not([hidden])');
  // the CLI names the document by its path: convert a copy under the dropped name
  const dropped = path.join(work, '끌어 놓은 문서.hwp');
  fs.copyFileSync(fx('압축 안 함.hwp'), dropped);
  await download('#get-hwpx', cliFile('hwpx', [dropped]), '끌어 놓은 문서.hwpx');

  if (requests.length) throw new Error(`${edition}: network requests: ${requests.join(' ')}`);
  if (errors.length) throw new Error(`${edition}: console errors: ${errors.join(' | ')}`);
  results.push(`${edition}: 4 files picked, 5 formats + zip of many = CLI bytes, locked and damaged explained, copy ${copied === null ? 'done (clipboard not readable here)' : '= hwpconv text'}, drop`);
  await ctx.close();
}
await browser.close();
console.log(`app e2e (Chromium, file://): ${results.join('; ')}; 0 network requests, 0 console errors`);
