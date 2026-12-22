// End-to-end in Chromium (Playwright): open both editions of the page from file://, give it the
// class in mixed formats and the assignment sheet, read the verdict and the pairs, step through
// the passages of a pair (marked on both sides), take the sheet out and put it back, add a
// scanned PDF, add one essay and one scan twice (kept and said, one button leaves one of each),
// choose a folder of the class and drop it as the desktop does, drop a folder in which a file and
// a subfolder do not open (said, never green), give it 12 essays on a form nobody gave (said
// once, as pairs when asked), download the Excel file and compare it with the CLI byte for byte,
// let the engine fail (the old result goes), and run the example, also in a browser without
// DecompressionStream (the page's own inflater). Fails on any network request, console error or
// page error.
// usage: node e2e.mjs <dist dir> <copycheck binary> <class fixtures dir> [screenshot dir]
import fs from 'node:fs';
import path from 'node:path';
import os from 'node:os';
import { execFileSync } from 'node:child_process';
import { createRequire } from 'node:module';
const require = createRequire(import.meta.url);
const { chromium } = require('playwright');

const [dist, cli, fixtures, shots] = process.argv.slice(2).map((a) => a && path.resolve(a));
const tmp = fs.mkdtempSync(path.join(os.tmpdir(), 'copycheck-e2e-'));
const MIXED = ['s01.hwp', 's02.hwpx', 's03.docx', 's04.pdf', 's05.odt', 's06.cp949.txt', 's07.hwp', 's08.docx'];
const at = (f) => path.join(fixtures, f);
// a UTF-8 locale, or Chromium on Linux names Korean downloads "download"
const browser = await chromium.launch({ env: { ...process.env, LANG: 'C.UTF-8', LC_ALL: 'C.UTF-8' } });
const results = [];

async function open(edition, init) {
  const ctx = await browser.newContext({ acceptDownloads: true, viewport: { width: 1280, height: 900 } });
  if (init) await ctx.addInitScript(init);
  const page = await ctx.newPage();
  const requests = [], errors = [];
  page.on('request', (r) => { const u = r.url(); if (!u.startsWith('file:') && !u.startsWith('blob:') && !u.startsWith('data:')) requests.push(u); });
  page.on('console', (m) => { if (m.type() === 'error') errors.push(m.text()); });
  page.on('pageerror', (e) => errors.push(String(e)));
  await page.goto('file://' + path.resolve(dist, edition));
  const done = async () => {
    if (requests.length) throw new Error(`${edition}: network requests: ${requests.join(' ')}`);
    if (errors.length) throw new Error(`${edition}: console errors: ${errors.join(' | ')}`);
    await ctx.close();
  };
  return { page, done };
}
const headline = (page, want) => page.waitForFunction((w) => !document.querySelector('#result').classList.contains('hidden') &&
  document.querySelector('#headline').textContent === w && !document.querySelector('#busy').textContent, want, { timeout: 30000 });

// Files and folders dropped as the desktop does it: the page gets what the browser gives it.
async function drop(page, files) {
  const box = await page.locator('#drop-docs').boundingBox();
  const at = { x: box.x + 40, y: box.y + 20, data: { items: [], files, dragOperationsMask: 1 } };
  const cdp = await page.context().newCDPSession(page);
  for (const type of ['dragEnter', 'dragOver', 'drop']) await cdp.send('Input.dispatchDragEvent', { type, ...at });
}
// A dropped folder with two essays, a file and a subfolder that do not open, and a file that is on
// no disk (a mail's attachment); as handles (Chrome, Edge) or entries (Firefox, Safari). Runs in
// the page.
function dropUnreadable(handles) {
  const no = () => new DOMException('', 'NotReadableError');
  const file = (name, text) => ({
    kind: 'file', name, isDirectory: false,
    getFile: async () => { if (text) return new File([text], name); throw no(); },
    file: (ok, bad) => (text ? ok(new File([text], name)) : bad(no())),
  });
  const folder = (name, list) => ({
    kind: 'directory', name, isDirectory: true,
    async *values() { if (!list) throw no(); yield* list; },
    createReader: () => ({ readEntries: (ok, bad) => (list ? ok(list.splice(0)) : bad(no())) }),
  });
  const top = folder('1반', [file('김하나.txt', '나는 바다에 가서 조개를 주웠다'), file('이두리.hwp'), folder('늦은 과제'), file('박세찬.txt', '우리 집 고양이는 낮잠을 오래 잔다')]);
  const item = { kind: 'file', getAsFile: () => null, webkitGetAsEntry: () => top };
  if (handles) item.getAsFileSystemHandle = async () => top;
  const loose = { kind: 'file', getAsFile: () => new File(['도서관은 언덕 위에 있다'], '첨부.txt'), webkitGetAsEntry: () => null };
  const e = new Event('drop', { cancelable: true });
  Object.defineProperty(e, 'dataTransfer', { value: { items: [item, loose], files: [] } });
  document.querySelector('#slot-docs').dispatchEvent(e);
}

for (const edition of ['copycheck.html', 'copycheck.artifact.html']) {
  const { page, done } = await open(edition);
  // the class, then the assignment sheet
  await page.setInputFiles('#file-docs', MIXED.map(at));
  await headline(page, '같은 구간이 있는 짝 15쌍');
  if (!(await page.textContent('#notes')).includes('과제 안내문을 넣지 않았어요')) throw new Error('no hint to add the sheet');
  await page.setInputFiles('#file-sheet', at('handout.hwpx'));
  await headline(page, '같은 구간이 있는 짝 6쌍');
  const rows = await page.$$eval('#pairs tr', (r) => r.map((x) => [...x.cells].map((c) => c.textContent)));
  const want = [['s04.pdf', 's07.hwp', '65자'], ['s04.pdf', 's06.cp949.txt', '63자'], ['s01.hwp', 's03.docx', '59자'], ['s04.pdf', 's08.docx', '58자'],
    ['s06.cp949.txt', 's08.docx', '31자'], ['s02.hwpx', 's05.odt', '29자']];
  if (rows.length !== 6 || want.some((w, i) => rows[i][1] !== w[0] || rows[i][2] !== w[1] || rows[i][3] !== w[2])) throw new Error('pairs: ' + JSON.stringify(rows));
  if (!rows[4][7].includes('s04.pdf')) throw new Error('the chain through s04 is not said: ' + rows[4][7]);
  const facts = await page.textContent('#facts');
  if (!facts.includes('과제 8개 비교') || !facts.includes('안내문 1개는 빼고')) throw new Error('facts: ' + facts);
  // the first pair opens by itself; step through its passages
  await page.waitForSelector('#detail:not(.hidden) #text-a mark');
  const marks = await page.$$eval('#text-a mark, #text-b mark', (m) => m.length);
  if (marks < 2) throw new Error('passages not marked: ' + marks);
  await page.click('#next');
  if ((await page.textContent('#pos')).trim() !== '1 / 1' || (await page.$$('#detail mark.cur')).length !== 2) throw new Error('passage 1 not marked on both sides');
  // the third pair: s01 copied two sentences into s03
  await page.click('#pairs tr[data-p="2"]');
  await page.waitForFunction(() => document.querySelector('#detail-title').textContent.startsWith('3. s01.hwp ↔ s03.docx'));
  const a = await page.$$eval('#text-a mark', (m) => m.map((x) => x.textContent.replace(/[^\p{L}\p{N}]/gu, '')));
  const b = await page.$$eval('#text-b mark', (m) => m.map((x) => x.textContent.replace(/[^\p{L}\p{N}]/gu, '')));
  if (a.length !== 1 || a.join('') !== b.join('') || a[0].length !== 59) throw new Error(`s01/s03 passages: ${a} | ${b}`);
  await page.keyboard.press('n');
  await page.keyboard.press('n');
  if ((await page.textContent('#pos')).trim() !== '1 / 1') throw new Error('keys n, n: ' + await page.textContent('#pos'));
  if (shots && edition === 'copycheck.html') await page.screenshot({ path: path.join(shots, 'pair.png'), fullPage: true });

  // the Excel file = the CLI's for the same files and names
  const [dl] = await Promise.all([page.waitForEvent('download'), page.click('#get-xlsx')]);
  if (dl.suggestedFilename() !== '과제 같은 구간.xlsx') throw new Error('xlsx name ' + dl.suggestedFilename());
  const got = path.join(tmp, 'got.xlsx');
  await dl.saveAs(got);
  const ref = path.join(tmp, 'cli.xlsx');
  try { execFileSync(cli, ['--exclude', 'handout.hwpx', '--xlsx', ref, ...MIXED], { cwd: fixtures, stdio: 'pipe' }); } catch (e) { if (e.status !== 1) throw e; }
  if (Buffer.compare(fs.readFileSync(got), fs.readFileSync(ref)) !== 0) throw new Error(edition + ': Excel file differs from the CLI');

  // the sheet out (15 pairs) and back (6), a scanned PDF among the essays, short matches shown
  await page.click('#sheet-list button.x');
  await headline(page, '같은 구간이 있는 짝 15쌍');
  await page.setInputFiles('#file-sheet', at('handout.hwpx'));
  await headline(page, '같은 구간이 있는 짝 6쌍');
  await page.setInputFiles('#file-docs', at('scan.pdf'));
  await page.waitForFunction(() => document.querySelector('#facts').textContent.includes('읽지 못한 파일 1개'));
  const notes = await page.textContent('#notes');
  if (!notes.includes('scan.pdf') || !notes.includes('PDF')) throw new Error('scanned PDF: ' + notes);
  await page.check('#o-short');
  await headline(page, '같은 구간이 있는 짝 6쌍');
  await page.uncheck('#o-short');
  await headline(page, '같은 구간이 있는 짝 6쌍');

  // one essay twice: two students may have handed it in, so it stays and is said
  await page.setInputFiles('#file-docs', at('s01.hwp'));
  await page.waitForFunction(() => document.querySelector('#facts').textContent.includes('통째로 똑같은 파일 1묶음'));
  if (!(await page.textContent('#notes')).includes('s01.hwp = s01.hwp (2)')) throw new Error('same files: ' + await page.textContent('#notes'));
  if (!(await page.textContent('#pairs tr[data-p="0"]')).includes('파일이 통째로 똑같아요')) throw new Error('same file pair: ' + await page.textContent('#pairs tr[data-p="0"]'));
  if (await page.$$eval('#docs-list small.twin', (t) => t.length) !== 1) throw new Error('the copy is not marked in the list');
  await page.click('#one-each');
  await headline(page, '같은 구간이 있는 짝 6쌍');
  if (await page.isVisible('#one-each') || (await page.$$('#docs-list li')).length !== 9) throw new Error('the copy was not taken out');
  // one scan twice: nothing to compare, still said; with one file left there is no result
  await page.click('#clear-docs');
  await page.setInputFiles('#file-docs', at('scan.pdf'));
  await page.setInputFiles('#file-docs', at('scan.pdf'));
  await headline(page, '통째로 똑같은 파일 1묶음');
  if (await page.$eval('#verdict', (v) => v.classList.contains('same'))) throw new Error('two equal scans shown in green');
  await page.click('#one-each');
  await page.waitForFunction(() => document.querySelector('#result').classList.contains('hidden'));

  // a folder of the class, one subfolder per student, a .DS_Store left over
  await page.click('#clear-docs');
  const dir = path.join(tmp, '2학년 3반');
  MIXED.forEach((f, i) => {
    const sub = path.join(dir, `${String(i + 1).padStart(2, '0')}번`);
    fs.mkdirSync(sub, { recursive: true });
    fs.copyFileSync(at(f), path.join(sub, f.replace('cp949.', '')));
  });
  fs.writeFileSync(path.join(dir, '.DS_Store'), 'Bud1');
  await page.setInputFiles('#dir-docs', dir);
  await headline(page, '같은 구간이 있는 짝 6쌍');
  const first = await page.textContent('#pairs tr[data-p="0"] td:nth-child(2)');
  if (first !== '2학년 3반/04번/s04.pdf') throw new Error('folder names: ' + first);
  if (!(await page.textContent('#facts')).includes('건너뛴 파일 1개')) throw new Error('the .DS_Store was not skipped');
  // the same folder dropped
  await page.click('#clear-docs');
  await drop(page, [dir]);
  await headline(page, '같은 구간이 있는 짝 6쌍');
  if (await page.textContent('#pairs tr[data-p="0"] td:nth-child(2)') !== first) throw new Error('dropped folder: ' + await page.textContent('#pairs'));
  // what does not open is said
  for (const handles of [true, false]) {
    await page.click('#clear-docs');
    await page.evaluate(dropUnreadable, handles);
    await headline(page, '읽은 글에는 같은 구간이 있는 짝이 없어요');
    const said = await page.textContent('#facts') + await page.textContent('#notes');
    if (!['과제 3개 비교', '읽지 못한 파일 2개', '1반/늦은 과제/: 파일이나 폴더를 열지 못했어요', '1반/이두리.hwp: '].every((w) => said.includes(w))) throw new Error('files that do not open: ' + said);
    if (await page.$eval('#verdict', (v) => v.classList.contains('same')) || await page.$$eval('#docs-list small.lost', (l) => l.length) !== 2) throw new Error('files that do not open shown as read');
  }
  // a folder with nothing in it
  const none = path.join(tmp, '빈 폴더');
  fs.mkdirSync(none, { recursive: true });
  await drop(page, [none]);
  await page.waitForFunction(() => document.querySelector('#error').textContent.includes('파일이 하나도 없어요'));

  // 12 essays on a form nobody gave: its line is said once, not as 66 pairs, unless asked
  await page.click('#clear-docs');
  await page.click('#sheet-list button.x');
  const line = '1. 우리 동네에서 고치고 싶은 것과 그 까닭을 자세히 쓰시오.';
  await page.setInputFiles('#file-docs', Array.from({ length: 12 }, (_, i) => {
    const own = Array.from({ length: 90 }, (_, j) => String.fromCharCode(0xac00 + ((i + 1) * 7919 + j * j * 31 + j * 977 * (i + 3)) % 11172)).join('');
    const f = path.join(tmp, `${String(i + 1).padStart(2, '0')}번.txt`);
    fs.writeFileSync(f, `${line}\n${own}\n`);
    return f;
  }));
  await headline(page, '여러 파일에 함께 있는 글 1곳');
  const said = await page.textContent('#common');
  if (!said.includes('모든 파일 12개') || !said.includes('우리 동네에서 고치고 싶은 것')) throw new Error('common text: ' + said);
  if (await page.$eval('#verdict', (v) => v.classList.contains('same')) || await page.isVisible('#pairs-box')) throw new Error('a text in 12 files shown as nothing or as pairs');
  await page.check('#o-common');
  await headline(page, '같은 구간이 있는 짝 66쌍');
  if (await page.isVisible('#common-box')) throw new Error('common text shown twice');
  await page.uncheck('#o-common');
  await headline(page, '여러 파일에 함께 있는 글 1곳');
  // the engine fails: the result of the files before does not stay for these
  await page.evaluate(() => { Worker.prototype.postMessage = () => { throw new Error('시험'); }; });
  await page.setInputFiles('#file-docs', at('s02.hwpx'));
  await page.waitForFunction(() => document.querySelector('#error').textContent.includes('찾지 못했어요: 시험'));
  if (await page.isVisible('#result')) throw new Error('an old result stays when the engine fails');

  // the example, from a fresh page
  await page.reload();
  await page.click('#try');
  await headline(page, '같은 구간이 있는 짝 6쌍');
  if (!(await page.textContent('#pairs tr[data-p="0"]')).includes('04번 기후 위기 글쓰기.pdf')) throw new Error('example');
  if (shots && edition === 'copycheck.html') await page.screenshot({ path: path.join(shots, 'example.png'), fullPage: true });
  await done();
  results.push(`${edition}: 15 pairs without the sheet, 6 with it, passages marked on both sides, Excel = CLI bytes`);
}
// a browser without DecompressionStream (and without workers): the page's own inflater
{
  const { page, done } = await open('copycheck.html', () => { delete window.DecompressionStream; window.Worker = undefined; });
  await page.click('#try');
  await headline(page, '같은 구간이 있는 짝 6쌍');
  await done();
  results.push('no DecompressionStream, no Worker: the example still gives 6 pairs');
}
await browser.close();
fs.rmSync(tmp, { recursive: true });
console.log(`app e2e (Chromium, file://): ${results.join('; ')}; sheet out and back, scanned PDF, one file twice, options, folder chosen and dropped, files that do not open, a form in 12 files, example ok; 0 network requests, 0 console errors`);
