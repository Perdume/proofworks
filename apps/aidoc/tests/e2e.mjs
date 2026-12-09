// End-to-end in Chromium (Playwright): open dist/aidoc.html (and the artifact
// edition) from file://, and do what a user does:
//   1. paste a Claude answer copied from the browser (a paste event carrying
//      text/html and text/plain), read the preview, switch to 보고서, and
//      download the .hwpx and .docx: both must be the CLI's bytes
//   2. type a Markdown answer, switch to 공문, rename the document, download
//      the .hwpx (= CLI bytes with --title), see the gongmun panel
//   3. open an .html file through the file picker
//   4. "깨끗한 글로 복사": the clipboard gets `aidoc text`
// Fails on any network request, console error or page error.
// usage: node e2e.mjs <dist dir> <aidoc binary> <answers dir> [screenshot dir]
import fs from 'node:fs';
import path from 'node:path';
import os from 'node:os';
import { execFileSync } from 'node:child_process';
import { createRequire } from 'node:module';
const require = createRequire(import.meta.url);
const { chromium } = require('playwright');

const [dist, cli, answers, shots] = process.argv.slice(2);
const tmp = fs.mkdtempSync(path.join(os.tmpdir(), 'aidoc-e2e-'));
const run = (args) => execFileSync(cli, args, { stdio: 'pipe', maxBuffer: 64 << 20 });
const cliFile = (kind, args) => { const out = path.join(tmp, 'want.' + kind); run([kind, ...args, '-o', out]); return fs.readFileSync(out); };
const fixture = (f) => path.join(answers, f);
const claudeHtml = fs.readFileSync(fixture('claude-guide.html'), 'utf8');
const claudePlain = run(['text', fixture('claude-guide.html'), '--html']).toString();
const planMd = fs.readFileSync(fixture('chatgpt-plan.md'), 'utf8');

// a UTF-8 locale, or Chromium on Linux names Korean downloads "download"
const browser = await chromium.launch({ env: { ...process.env, LANG: 'C.UTF-8', LC_ALL: 'C.UTF-8' } });
const results = [];
for (const edition of ['aidoc.html', 'aidoc.artifact.html']) {
  const ctx = await browser.newContext({ acceptDownloads: true, viewport: { width: 1200, height: 900 } });
  await ctx.grantPermissions(['clipboard-read', 'clipboard-write']).catch(() => {});
  const page = await ctx.newPage();
  const requests = [], errors = [];
  page.on('request', (r) => { const u = r.url(); if (!u.startsWith('file:') && !u.startsWith('blob:') && !u.startsWith('data:')) requests.push(u); });
  page.on('console', (m) => { if (m.type() === 'error') errors.push(m.text()); });
  page.on('pageerror', (e) => errors.push(String(e)));
  await page.goto('file://' + path.resolve(dist, edition));
  await page.waitForSelector('body[data-ready=yes]');
  const download = async (kind, want, name) => {
    const [dl] = await Promise.all([page.waitForEvent('download'), page.click('#get-' + kind)]);
    const got = path.join(tmp, 'got.' + kind);
    await dl.saveAs(got);
    if (Buffer.compare(fs.readFileSync(got), want) !== 0) throw new Error(`${edition}: ${kind} download differs from the CLI`);
    if (dl.suggestedFilename() !== name) throw new Error(`${edition}: ${kind} file name ${dl.suggestedFilename()}, want ${name}`);
    await page.waitForFunction(() => document.querySelector('#status').classList.contains('ok'));
  };

  // 1. paste a copied web answer
  await page.focus('#src');
  await page.evaluate(([html, plain]) => {
    const dt = new DataTransfer();
    dt.setData('text/html', html);
    dt.setData('text/plain', plain);
    document.querySelector('#src').dispatchEvent(new ClipboardEvent('paste', { clipboardData: dt, bubbles: true, cancelable: true }));
  }, [claudeHtml, claudePlain]);
  await page.waitForSelector('#out:not([hidden])');
  const shown = JSON.parse(run(['show', '--json', '--html', fixture('claude-guide.html')]).toString());
  const title = await page.textContent('#diag-title');
  if (!title.includes(shown.title)) throw new Error(`${edition}: diagnosis "${title}", want the title ${shown.title}`);
  if (!(await page.textContent('#mode')).includes('웹 화면')) throw new Error(`${edition}: the paste was not read as HTML`);
  const tables = await page.$$eval('#preview table', (t) => t.length);
  const pres = await page.$$eval('#preview pre', (t) => t.length);
  if (tables !== shown.summary.tables || pres !== shown.summary.code_blocks) throw new Error(`${edition}: preview has ${tables} tables, ${pres} code blocks`);
  if (await page.$eval('#preview', (p) => /\*\*|^#+ |\|---/m.test(p.innerText))) throw new Error(`${edition}: Markdown marks in the preview`);
  await page.check('input[name=form][value=report]');
  await page.waitForSelector('#preview .form-report');
  if (shots && edition === 'aidoc.html') await page.screenshot({ path: path.join(shots, 'report.png'), fullPage: true });
  const reportArgs = [fixture('claude-guide.html'), '--html', '--form', 'report'];
  await download('hwpx', cliFile('hwpx', reportArgs), `${shown.file}.hwpx`);
  await download('docx', cliFile('docx', reportArgs), `${shown.file}.docx`);

  // 2. a typed (Markdown) answer as 공문 with its own name
  await page.click('#clear');
  await page.waitForSelector('#out', { state: 'hidden' });
  await page.fill('#src', planMd);
  await page.check('input[name=form][value=gongmun]');
  await page.waitForSelector('#preview .form-gongmun');
  await page.waitForSelector('#gongmun:not([hidden])');
  await page.fill('#title', '2027년 업무 계획');
  await page.waitForFunction(() => document.querySelector('#diag-title').textContent.includes('2027년 업무 계획'));
  const gmArgs = [fixture('chatgpt-plan.md'), '--md', '--form', 'gongmun', '--title', '2027년 업무 계획'];
  const gm = JSON.parse(run(['show', '--json', ...gmArgs]).toString());
  if (!(await page.textContent('#gm-sum')).includes('끝.')) throw new Error(`${edition}: gongmun panel does not mention 끝.`);
  if ((await page.$$eval('#gm-fixes li', (l) => l.length)) !== Math.min(60, gm.fixes.length)) throw new Error(`${edition}: gongmun fixes list`);
  if (shots && edition === 'aidoc.html') await page.screenshot({ path: path.join(shots, 'gongmun.png'), fullPage: true });
  await download('hwpx', cliFile('hwpx', gmArgs), '2027년 업무 계획.hwpx');

  // 3. an .html file through the picker, 기본 form
  await page.check('input[name=form][value=basic]');
  await page.click('#clear');
  await page.setInputFiles('#file', fixture('chatgpt-plan.html'));
  await page.waitForSelector('#out:not([hidden])');
  await page.waitForSelector('#preview .form-basic');
  const planHtml = JSON.parse(run(['show', '--json', '--html', fixture('chatgpt-plan.html')]).toString());
  await download('docx', cliFile('docx', [fixture('chatgpt-plan.html'), '--html']), `${planHtml.file}.docx`);

  // 4. clean copy
  await page.evaluate(() => { delete document.body.dataset.copied; });
  await page.click('#copy-text');
  await page.waitForSelector('body[data-copied=yes]');
  const want = run(['text', fixture('chatgpt-plan.html'), '--html']).toString();
  const copied = await page.evaluate(() => navigator.clipboard.readText().catch(() => null));
  if (copied !== null && copied.replace(/\r\n/g, '\n') !== want) throw new Error(`${edition}: copied text differs from \`aidoc text\``);

  if (requests.length) throw new Error(`${edition}: network requests: ${requests.join(' ')}`);
  if (errors.length) throw new Error(`${edition}: console errors: ${errors.join(' | ')}`);
  results.push(`${edition}: paste→보고서 hwpx+docx, Markdown→공문 hwpx, file→docx = CLI bytes; copy ${copied === null ? 'done (clipboard not readable here)' : '= aidoc text'}`);
  await ctx.close();
}
await browser.close();
fs.rmSync(tmp, { recursive: true });
console.log(`app e2e (Chromium, file://): ${results.join('; ')}; 0 network requests, 0 console errors`);
