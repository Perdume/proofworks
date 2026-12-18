// End-to-end in Chromium (Playwright): open each edition of dist/ from file://, drop a class
// list, build a message with the column chips and a particle chip, download it and compare
// with the CLI byte for byte; then the offered fix (an emoji and a one-form particle), another
// header row, an e-mail list with a subject and a CSV download, a table pasted from Excel,
// and the copy button. Fails on any network request, console error or page error.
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

  check(requests.length === 0, `${edition}: network requests: ${requests.join(', ')}`);
  check(errors.length === 0, `${edition}: console errors: ${errors.join(' | ')}`);
  await ctx.close();
}
await browser.close();
fs.rmSync(tmp, { recursive: true, force: true });
console.log(`mailmerge app: e2e passed in both editions (${steps} steps, ${downloads} downloads = CLI bytes, 0 network requests, 0 console errors)`);
