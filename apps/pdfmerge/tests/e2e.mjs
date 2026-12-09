// End-to-end in Chromium (Playwright), both editions from file://: drop three
// PDFs (one encrypted), check the plain-words refusal, then edit the cards the
// way a person does (turn button, delete button, Alt+arrow moves, drag and
// drop, a typed page list, delete, undo, delete again), press "합친 PDF 받기"
// and compare the download with the CLI's output for the same card list byte
// for byte. Then split by 2 and compare every PDF in the ZIP with the CLI's.
// Fails on any network request, console error or page error.
// usage: node e2e.mjs <dist dir> <pdfmerge binary> <fixtures dir> [screenshot dir]
import fs from 'node:fs';
import path from 'node:path';
import os from 'node:os';
import { execFileSync } from 'node:child_process';
import { createRequire } from 'node:module';
const require = createRequire(import.meta.url);
const { chromium } = require('playwright');

const [dist, cli, fixtures, shots] = process.argv.slice(2);
const tmp = fs.mkdtempSync(path.join(os.tmpdir(), 'pdfmerge-e2e-'));
const A = path.join(fixtures, 'lo-portrait.pdf'), B = path.join(fixtures, 'pypdf-mixed.pdf'), E = path.join(fixtures, 'encrypted.pdf');
const members = (zip) => JSON.parse(execFileSync('python3', ['-c',
  'import sys,json,zipfile,hashlib;z=zipfile.ZipFile(sys.argv[1]);print(json.dumps([[i.filename,hashlib.sha256(z.read(i)).hexdigest()] for i in z.infolist()]))', zip]).toString());
// a UTF-8 locale, or Chromium on Linux names Korean downloads "download"
const browser = await chromium.launch({ env: { ...process.env, LANG: 'C.UTF-8', LC_ALL: 'C.UTF-8' } });
const results = [];
for (const edition of ['pdfmerge.html', 'pdfmerge.artifact.html']) {
  const ctx = await browser.newContext({ acceptDownloads: true, viewport: { width: 1100, height: 900 } });
  const page = await ctx.newPage();
  const requests = [], errors = [];
  page.on('request', (r) => { const u = r.url(); if (!u.startsWith('file:') && !u.startsWith('blob:') && !u.startsWith('data:')) requests.push(u); });
  page.on('console', (m) => { if (m.type() === 'error') errors.push(m.text()); });
  page.on('pageerror', (e) => errors.push(String(e)));
  await page.goto('file://' + path.resolve(dist, edition));
  const order = () => page.$$eval('#cards .c', (els) => els.map((e) => e.getAttribute('aria-label').replace(/^\d+번, /, '').replace(/,.*$/, '')));
  const count = () => page.$$eval('#cards .c', (x) => x.length);

  await page.setInputFiles('#in-files', [A, B, E]);
  await page.waitForFunction(() => document.querySelectorAll('#cards .c').length === 8);
  const why = await page.textContent('#files li.err .why');
  if (!why.includes('암호')) throw new Error('encrypted file: ' + why);
  // [A1 A2 A3 B1 B2 B3 B4 B5]: turn A2 right, delete B1
  await page.click('#cards .c[data-i="1"] .rr');
  await page.click('#cards .c[data-i="3"] .del');
  // A1 two places right with the keyboard: [A2 A3 A1 B2 B3 B4 B5]
  await page.focus('#cards .c[data-i="0"]');
  await page.keyboard.press('Alt+ArrowRight');
  await page.keyboard.press('Alt+ArrowRight');
  // drag B5 in front of the first card: [B5 A2 A3 A1 B2 B3 B4]
  await page.dragAndDrop('#cards .c[data-i="6"]', '#cards .c[data-i="0"]', { targetPosition: { x: 4, y: 60 } });
  // type a page list, delete those cards, undo, delete again: [B5 A2 A3 A1 B2]
  await page.fill('#range', '6~7');
  await page.click('#pick');
  await page.waitForFunction(() => document.querySelectorAll('#cards .c.sel').length === 2);
  await page.click('#sel-del');
  await page.click('#undo');
  if (await count() !== 7) throw new Error('undo');
  await page.click('#sel-del');
  const got = await order();
  const want = ['pypdf-mixed.pdf 5쪽', 'lo-portrait.pdf 2쪽', 'lo-portrait.pdf 3쪽', 'lo-portrait.pdf 1쪽', 'pypdf-mixed.pdf 2쪽'];
  if (JSON.stringify(got) !== JSON.stringify(want)) throw new Error('cards: ' + JSON.stringify(got));
  if (shots && edition === 'pdfmerge.html') await page.screenshot({ path: path.join(shots, 'cards.png'), fullPage: true });
  // a page list past the end is refused in words
  await page.fill('#range', '9');
  await page.click('#pick');
  await page.waitForFunction(() => document.querySelector('#pick-status').textContent.includes('없어요'));

  const plan = '2:5,1:2@90,1:3,1:1,2:2';
  const [dl] = await Promise.all([page.waitForEvent('download'), page.click('#get-merge')]);
  const gotPdf = path.join(tmp, 'got.pdf'), wantPdf = path.join(tmp, 'want.pdf');
  await dl.saveAs(gotPdf);
  execFileSync(cli, ['merge', '-o', wantPdf, '--plan', plan, A, B], { stdio: 'pipe' });
  if (Buffer.compare(fs.readFileSync(gotPdf), fs.readFileSync(wantPdf)) !== 0) throw new Error(edition + ': merged download differs from the CLI');
  if (dl.suggestedFilename() !== 'pypdf-mixed 외 1개 (합침).pdf') throw new Error('file name ' + dl.suggestedFilename());

  await page.click('#tab-split');
  await page.waitForFunction(() => document.querySelectorAll('#parts li').length === 3);
  if (shots && edition === 'pdfmerge.html') await page.screenshot({ path: path.join(shots, 'split.png'), fullPage: true });
  const [dl2] = await Promise.all([page.waitForEvent('download'), page.click('#get-split')]);
  const gotZip = path.join(tmp, 'got.zip'), wantZip = path.join(tmp, 'want.zip');
  await dl2.saveAs(gotZip);
  execFileSync(cli, ['split', '--plan', plan, A, B, '--every', '2', '--base', 'pypdf-mixed.pdf', '-o', wantZip], { stdio: 'pipe' });
  const gm = members(gotZip), wm = members(wantZip);
  if (JSON.stringify(gm) !== JSON.stringify(wm)) throw new Error(edition + ': split ZIP differs: ' + JSON.stringify(gm));
  if (dl2.suggestedFilename() !== 'pypdf-mixed (나눔).zip') throw new Error('zip name ' + dl2.suggestedFilename());
  // the ranges box: an unreadable list is refused in words and disables the button
  await page.fill('#split-ranges', '1-2, x');
  await page.waitForFunction(() => document.querySelector('#split-status').textContent.includes('읽지 못했어요'));
  if (!(await page.isDisabled('#get-split'))) throw new Error('bad ranges left the button on');

  if (requests.length) throw new Error(`${edition}: network requests: ${requests.join(' ')}`);
  if (errors.length) throw new Error(`${edition}: console errors: ${errors.join(' | ')}`);
  results.push(`${edition}: merged download = CLI bytes, ${gm.length} split PDFs = CLI`);
  await ctx.close();
}
await browser.close();
fs.rmSync(tmp, { recursive: true });
console.log(`app e2e (Chromium, file://): ${results.join('; ')}; encrypted file refused in words; turn, delete, keyboard move, drag, page list, undo all applied; 0 network requests, 0 console errors`);
