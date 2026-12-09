// End-to-end in Chromium (Playwright): open dist/zipfix.html from file://,
// drop a macOS archive in, read the diagnosis, press "고친 압축 받기", and
// compare the download with the CLI's output byte for byte. Then build an
// archive in the second tab. Fails on any network request, console error or
// page error. usage: node e2e.mjs <dist dir> <zipfix binary> <fixtures dir> [screenshot dir]
import fs from 'node:fs';
import path from 'node:path';
import os from 'node:os';
import { execFileSync } from 'node:child_process';
import { createRequire } from 'node:module';
const require = createRequire(import.meta.url);
const { chromium } = require('playwright');

const [dist, cli, fixtures, shots] = process.argv.slice(2);
const tmp = fs.mkdtempSync(path.join(os.tmpdir(), 'zipfix-e2e-'));
// a UTF-8 locale, or Chromium on Linux names Korean downloads "download"
const browser = await chromium.launch({ env: { ...process.env, LANG: 'C.UTF-8', LC_ALL: 'C.UTF-8' } });
const results = [];
for (const edition of ['zipfix.html', 'zipfix.artifact.html']) {
  const ctx = await browser.newContext({ acceptDownloads: true, viewport: { width: 1100, height: 900 } });
  const page = await ctx.newPage();
  const requests = [], errors = [];
  page.on('request', (r) => { const u = r.url(); if (!u.startsWith('file:') && !u.startsWith('blob:') && !u.startsWith('data:')) requests.push(u); });
  page.on('console', (m) => { if (m.type() === 'error') errors.push(m.text()); });
  page.on('pageerror', (e) => errors.push(String(e)));
  await page.goto('file://' + path.resolve(dist, edition));
  // fix tab
  await page.setInputFiles('#in-fix', path.join(fixtures, 'mac-finder.zip'));
  await page.waitForSelector('#fix-out:not([hidden])');
  const title = await page.textContent('#diag-title');
  const rows = await page.$$eval('#rows tr', (t) => t.length);
  if (!title.includes('맥')) throw new Error('diagnosis: ' + title);
  if (shots && edition === 'zipfix.html') await page.screenshot({ path: path.join(shots, 'fix.png'), fullPage: true });
  const [dl] = await Promise.all([page.waitForEvent('download'), page.click('#get-fix')]);
  const got = path.join(tmp, 'got.zip');
  await dl.saveAs(got);
  const want = path.join(tmp, 'want.zip');
  execFileSync(cli, ['fix', path.join(fixtures, 'mac-finder.zip'), '-o', want], { stdio: 'pipe' });
  if (Buffer.compare(fs.readFileSync(got), fs.readFileSync(want)) !== 0) throw new Error(edition + ': download differs from the CLI');
  if (dl.suggestedFilename() !== 'mac-finder (이름 고침).zip') throw new Error('file name ' + dl.suggestedFilename());
  // old-Windows target re-analyzes and still downloads
  await page.check('input[name=target][value=cp949]');
  await page.waitForFunction(() => document.querySelector('#rows').textContent.includes('_.jpg'));
  // make tab
  await page.click('#tab-make');
  const src = path.join(tmp, 'src');
  fs.mkdirSync(src, { recursive: true });
  fs.writeFileSync(path.join(src, '보고서.txt'.normalize('NFD')), '보고서 '.repeat(100));
  fs.writeFileSync(path.join(src, '질문?.txt'), 'q');
  await page.setInputFiles('#in-make', [path.join(src, '보고서.txt'.normalize('NFD')), path.join(src, '질문?.txt')]);
  await page.waitForSelector('#make-out:not([hidden])');
  if (shots && edition === 'zipfix.html') await page.screenshot({ path: path.join(shots, 'make.png'), fullPage: true });
  const [dl2] = await Promise.all([page.waitForEvent('download'), page.click('#get-make')]);
  const made = path.join(tmp, 'made.zip');
  await dl2.saveAs(made);
  const listed = execFileSync('python3', ['-c', 'import sys,zipfile;print("\\n".join(i.filename for i in zipfile.ZipFile(sys.argv[1]).infolist()))', made]).toString().trim().split('\n');
  if (JSON.stringify(listed.sort()) !== JSON.stringify(['보고서.txt', '질문？.txt'])) throw new Error('make: ' + JSON.stringify(listed));
  if (requests.length) throw new Error(`${edition}: network requests: ${requests.join(' ')}`);
  if (errors.length) throw new Error(`${edition}: console errors: ${errors.join(' | ')}`);
  results.push(`${edition}: ${rows} rows, download = CLI bytes`);
  await ctx.close();
}
await browser.close();
fs.rmSync(tmp, { recursive: true });
console.log(`app e2e (Chromium, file://): ${results.join('; ')}; make tab ok; 0 network requests, 0 console errors`);
