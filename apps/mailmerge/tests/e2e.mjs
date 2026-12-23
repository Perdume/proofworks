// End-to-end in Chromium (Playwright): open each edition of dist/ from file://, drop a class
// list, build a message with the column chips and a particle chip, download it and compare
// with the CLI byte for byte; then the offered fix (an emoji and a one-form particle), another
// header row, an e-mail list with a subject and a CSV download, a table pasted from Excel,
// the copy button, files that cannot be read after a sheet was chosen, a list with two
// columns of phone numbers, and a cell Excel would run. Fails on any network request, console
// error or page error.
// usage: node e2e.mjs <dist dir> <mailmerge binary> <fixtures dir> [screenshot dir]
import fs from 'node:fs';
import path from 'node:path';
import os from 'node:os';
import { execFileSync } from 'node:child_process';
import { createRequire } from 'node:module';
const require = createRequire(import.meta.url);
const { chromium } = require('playwright');

const [dist, cliArg, fixtures, shots] = process.argv.slice(2);
const cli = path.resolve(cliArg);
const tmp = fs.mkdtempSync(path.join(os.tmpdir(), 'mailmerge-e2e-'));
const input = (s) => { const d = path.join(fixtures, s, 'in'); return path.join(d, fs.readdirSync(d)[0]); };
const cliMake = (file, opts, out) => {
  try { execFileSync(cli, ['make', '--opts', opts, '-o', out, file], { stdio: 'pipe' }); }
  catch (e) { throw new Error(String(e.stderr)); }
};
const check = (cond, what) => { if (!cond) throw new Error(what); };
// a workbook as Excel 2003 XML, one sheet per entry
const workbook = (sheets) => '<?xml version="1.0"?>\n<Workbook xmlns="urn:schemas-microsoft-com:office:spreadsheet" xmlns:ss="urn:schemas-microsoft-com:office:spreadsheet">'
  + Object.entries(sheets).map(([name, rows]) => `<Worksheet ss:Name="${name}"><Table>${rows.map((r) => `<Row>${r.map((c) => `<Cell><Data ss:Type="String">${c}</Data></Cell>`).join('')}</Row>`).join('')}</Table></Worksheet>`).join('')
  + '</Workbook>';
// a UTF-8 locale, or Chromium on Linux cannot open Korean file names and names downloads "download"
const browser = await chromium.launch({ env: { ...process.env, LANG: 'C.UTF-8', LC_ALL: 'C.UTF-8' } });
let downloads = 0, steps = 0;
for (const edition of ['mailmerge.html', 'mailmerge.artifact.html']) {
  const ctx = await browser.newContext({ acceptDownloads: true, viewport: { width: 1200, height: 900 }, deviceScaleFactor: shots ? 2 : 1 });
  const page = await ctx.newPage();
  const requests = [], errors = [];
  page.on('request', (r) => { const u = r.url(); if (!u.startsWith('file:') && !u.startsWith('blob:') && !u.startsWith('data:')) requests.push(u); });
  page.on('console', (m) => { if (m.type() === 'error') errors.push(m.text()); });
  page.on('pageerror', (e) => errors.push(String(e)));
  await page.goto('file://' + path.resolve(dist, edition));
  const texts = () => page.$$eval('#msgs .text', (els) => els.map((e) => e.textContent));
  const until = (fn, arg) => page.waitForFunction(fn, arg, { timeout: 20000 });
  const firstText = (t) => until((want) => document.querySelector('#msgs .text')?.textContent === want, t);
  const download = async (button, file, want) => {
    const [dl] = await Promise.all([page.waitForEvent('download'), page.click(button)]);
    const got = path.join(tmp, 'got');
    await dl.saveAs(got);
    const opts = await page.getAttribute('#status', 'data-opts');
    const ref = path.join(tmp, 'want');
    cliMake(file, opts, ref);
    check(Buffer.compare(fs.readFileSync(got), fs.readFileSync(ref)) === 0, `${edition} ${opts}: download differs from the CLI`);
    check(dl.suggestedFilename() === want, `file name ${dl.suggestedFilename()}, want ${want}`);
    await until(() => document.querySelector('#status').textContent.startsWith('받았어요'));
    downloads++;
    return fs.readFileSync(got);
  };

  // 1. a class list: hidden first sheet, title row; chips build the message
  const school = input('school');
  await page.setInputFiles('#in', school);
  await page.waitForSelector('#step-write:not([hidden])');
  const line = await page.textContent('#file-line');
  check(line.includes('9명') && line.includes('3행') && line.includes('3반'), 'file line: ' + line);
  check((await page.textContent('#sheet')).includes('(숨긴 시트)'), 'hidden sheet listed');
  await page.click('.chip[data-insert="{보호자}"]');
  await page.keyboard.type('님, ');
  await page.click('.chip[data-insert="{학생}"]');
  await page.click('.chip[data-insert="이/가"]');
  await page.keyboard.type(' 3월 현장학습에 가요.');
  check(await page.inputValue('#tpl') === '{보호자}님, {학생}이/가 3월 현장학습에 가요.', 'template: ' + await page.inputValue('#tpl'));
  await firstText('김영희님, 김민수가 3월 현장학습에 가요.');
  const t = await texts();
  check(t.length === 9 && t[4] === '정다솔님, Smith이(가) 3월 현장학습에 가요.' && t[8].includes('김민수(3반)가'), 'messages: ' + t.join(' | '));
  const findings = await page.textContent('#findings');
  check(findings.includes('받는 사람 칸이 비어 있어요') && findings.includes('0을 지운'), 'findings: ' + findings);
  check((await page.textContent('#headline-text')).includes('고쳐야'), 'headline');
  if (shots && edition === 'mailmerge.html') await page.screenshot({ path: path.join(shots, 'school.png'), fullPage: true });
  await download('#get-xlsx', school, '3반 명단 문구.xlsx');
  steps++;

  // 2. the offered fix: an emoji goes, a one-form particle gets both forms
  await page.fill('#tpl', '{보호자}님 🎉 {학생}은 와요');
  await until(() => !document.querySelector('#fix').hidden);
  const fixText = await page.textContent('#fix-text');
  check(fixText.includes('🎉 지움') && fixText.includes('은 → 은/는'), 'fix: ' + fixText);
  await page.click('#fix-go');
  check(await page.inputValue('#tpl') === '{보호자}님  {학생}은/는 와요', 'fixed: ' + await page.inputValue('#tpl'));
  await firstText('김영희님  김민수는 와요');
  check(!(await page.textContent('#findings')).includes('이모지'), 'emoji finding gone');
  steps++;

  // 3. another header row by hand, then back
  await page.fill('#header-row', '4');
  await page.dispatchEvent('#header-row', 'change');
  await until(() => document.querySelector('#file-line').textContent.includes('열 이름 4행'));
  await page.fill('#header-row', '3');
  await page.dispatchEvent('#header-row', 'change');
  await until(() => document.querySelector('#file-line').textContent.includes('열 이름 3행'));
  steps++;

  // 4. e-mail: a subject, an emoji that e-mail can carry, a domain slip; CSV download
  const course = input('course');
  await page.setInputFiles('#in', course);
  await until(() => document.querySelector('#file-line').textContent.includes('7명'));
  await page.click('.seg button[data-channel="email"]');
  await page.fill('#subject', '[수료] {이름}님');
  await page.fill('#tpl', '{이름}님, {과정}과/와 함께해 주셔서 고마워요 🎉');
  await firstText('김민지님, 엑셀 기초와 함께해 주셔서 고마워요 🎉');
  const mailFindings = await page.textContent('#findings');
  check(mailFindings.includes('메일 주소를 잘못 쓴 것 같아요') && !mailFindings.includes('이모지'), 'mail findings: ' + mailFindings);
  check((await page.textContent('#msgs .subj')) === '[수료] 김민지님', 'subject shown');
  if (shots && edition === 'mailmerge.html') await page.screenshot({ path: path.join(shots, 'course.png'), fullPage: true });
  await download('#get-csv', course, '수료 문구.csv');
  await page.click('.seg button[data-channel="sms"]');
  steps++;

  // 5. a table pasted from Excel; the copy button
  await page.click('#paste-box summary');
  await page.fill('#paste', '이름\t휴대폰\n한별\t010-1111-2222\nKT\t01022223333\n');
  await page.click('#paste-go');
  await until(() => document.querySelector('#file-line').textContent.includes('2명'));
  await page.fill('#tpl', '{이름}(으)로 가요');
  await firstText('한별로 가요');
  check((await texts())[1] === 'KT로 가요', 'KT');
  await page.click('#msgs .copy');
  await until(() => document.querySelector('#msgs .copy').textContent !== '복사');
  steps++;

  // 6. a file that cannot be read changes nothing: the result still holds the sheet on screen
  const classes = path.join(tmp, '반별 명단.xls');
  fs.writeFileSync(classes, workbook({
    '1반': [['이름', '휴대폰'], ['김민수', '010-1111-2222'], ['이서연', '010-3333-4444']],
    '3반': [['3반 명단'], ['이름', '휴대폰'], ['박지호', '010-5555-6666'], ['정다솔', '010-7777-8888']],
  }));
  await page.setInputFiles('#in', classes);
  await until(() => document.querySelector('#file-line').textContent.includes('‘1반’'));
  await page.selectOption('#sheet', '1');
  await until(() => document.querySelector('#file-line').textContent.includes('‘3반’'));
  await page.fill('#tpl', '3반 {이름}이/가 가요');
  await firstText('3반 박지호가 가요');
  for (const [name, bytes, why] of [['안내문.pdf', '%PDF-1.7\n\0\0\0\0', '표가 든 파일이 아니에요'], ['빈 명단.csv', '', '빈 파일이에요']]) {
    await page.setInputFiles('#in', { name, mimeType: 'application/octet-stream', buffer: Buffer.from(bytes) });
    await until((w) => document.querySelector('#load-status').textContent.includes(w), why);
    check((await page.textContent('#file-line')).includes('반별 명단.xls · 시트 ‘3반’') && (await texts())[0] === '3반 박지호가 가요', `${name}: the page keeps the list`);
    const saved = await download('#get-csv', classes, '반별 명단 문구.csv');
    check(saved.toString().includes('3반 박지호가 가요') && !saved.toString().includes('김민수'), `after ${name}: ${saved}`);
  }
  await page.fill('#tpl', '3반 {이름}은/는 와요');
  await firstText('3반 박지호는 와요');
  steps++;

  // 7. two columns of numbers: the page says which one is used until one is chosen
  const two = '학생,학생 휴대폰,보호자,보호자 휴대폰\n김민수,010-1111-2222,김영희,010-3333-4444\n';
  await page.setInputFiles('#in', { name: '조퇴.csv', mimeType: 'text/csv', buffer: Buffer.from(two) });
  await until(() => document.querySelector('#file-line').textContent.includes('조퇴.csv'));
  await page.fill('#tpl', '{보호자}님, {학생}이/가 조퇴했어요');
  await firstText('김영희님, 김민수가 조퇴했어요');
  const which = await page.textContent('#findings');
  check(which.includes('‘학생 휴대폰’ 열로 보내고 ‘보호자 휴대폰’ 열로는 보내지 않아요'), 'two columns: ' + which);
  check((await page.textContent('#headline-text')) === '보내기 전에 고칠 점이 있어요', 'headline: ' + await page.textContent('#headline-text'));
  await page.selectOption('#to', '보호자 휴대폰');
  await until(() => document.querySelector('#msgs .who').textContent.includes('010-3333-4444'));
  check(!(await page.textContent('#findings')).includes('골라 주세요'), 'one is chosen');
  steps++;

  // 8. a cell Excel would run gets a mark in the CSV, and the page says so
  const memo = path.join(tmp, '메모.csv');
  fs.writeFileSync(memo, '이름,휴대폰,메모\n김민수,010-1111-2222,=1+1\n');
  await page.setInputFiles('#in', memo);
  await until(() => document.querySelector('#file-line').textContent.includes('메모.csv'));
  await page.fill('#tpl', '{이름}님 안녕하세요');
  await firstText('김민수님 안녕하세요');
  check((await download('#get-csv', memo, '메모 문구.csv')).toString().endsWith(",'=1+1\r\n"), 'the cell is marked');
  check((await page.textContent('#status')).includes('1칸'), 'marked cells: ' + await page.textContent('#status'));
  steps++;

  check(requests.length === 0, `${edition}: network requests: ${requests.join(', ')}`);
  check(errors.length === 0, `${edition}: console errors: ${errors.join(' | ')}`);
  await ctx.close();
}
await browser.close();
fs.rmSync(tmp, { recursive: true, force: true });
console.log(`mailmerge app: e2e passed in both editions (${steps} steps, ${downloads} downloads = CLI bytes, 0 network requests, 0 console errors)`);
