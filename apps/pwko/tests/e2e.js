// The committed pages in Chromium (Playwright), opened from file:// as a
// person who downloaded them would:
//   - typing dkssud950315 shows 기준 미달, the Korean-keyboard and birthday
//     findings, and the parts with the password masked until 보이기
//   - hidden, the explanations of 503 passwords with quotes and swapped
//     characters (O'Connor, P@ssw0rd) say nothing of them; the advice does
//     not depend on the password and is shown whole
//   - 보이기 shows the pieces and what the keys spell in Hangul (안녕950315)
//   - the bar (통과 기준) and the zxcvbn switch change the verdict
//   - a long Hangul sentence passes; an example button fills and checks
//   - the 한/영 converter both ways; the rules table is filled
//   - zero network requests, no console errors, on both pages
//
//   node apps/pwko/tests/e2e.js            (PWKO_SHOTS=dir saves screenshots)
'use strict';
const assert = require('node:assert/strict');
const path = require('node:path');
const { chromium } = require('playwright');

const APP = path.join(__dirname, '..');

async function run(browser, file) {
  const page = await browser.newPage({ viewport: { width: 900, height: 1200 } });
  const requests = [];
  const errors = [];
  page.on('request', (r) => {
    if (!r.url().startsWith('file:') && !r.url().startsWith('data:')) requests.push(r.url());
  });
  page.on('console', (m) => m.type() === 'error' && errors.push(m.text()));
  page.on('pageerror', (e) => errors.push(String(e)));
  await page.goto('file://' + path.join(APP, 'dist', file));
  await page.waitForFunction(() => document.querySelectorAll('#rules tr').length > 0);

  await page.fill('#pw', 'dkssud950315');
  await page.waitForFunction(() => !document.getElementById('result').hidden);
  const verdict = await page.textContent('#verdict');
  assert.match(verdict, /^점수 [01]\/4 · .* · 기준 미달$/, verdict);
  const findings = await page.textContent('#findings');
  assert.ok(findings.includes('pwko/korean-keyboard') && findings.includes('pwko/birthday'), findings);
  assert.ok(findings.includes("'●●●'") && !findings.includes('안녕'), 'hidden: quoted pieces must be masked');
  const parts = await page.textContent('#parts');
  assert.ok(!parts.includes('dkssud') && parts.includes('●●●●●●'), parts);
  assert.equal(await page.getAttribute('#pw', 'type'), 'password');

  // Quotes inside the quoted piece, and the characters swapped in a word.
  for (const [pw, pieces] of [
    ["O'Connor1987", ['connor', '1987']],
    ["x'secretx'secret", ['secret']],
    ['P@ssw0rd', ['password', '@', '→']],
  ]) {
    await page.fill('#pw', pw);
    await page.evaluate(() => new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r))));
    const said = (await page.textContent('#findings')) + (await page.textContent('#warning')) + (await page.innerHTML('#parts'));
    assert.ok(said.includes("'●●●'"), said);
    for (const p of pieces) assert.ok(!said.toLowerCase().includes(p), `hidden ${pw} shows ${p}: ${said}`);
  }
  assert.ok((await page.textContent('#suggestions')).includes("'a' 대신 '@'처럼 뻔하게 바꿔 써도"), 'the advice is masked');
  const leaks = await page.evaluate(() => {
    const pieces = ["o'connor", "x'secret", 'p@ssw0rd', 'dr@g0n', 'dkssud', "ㅔㅁㄴㄴ'", '사랑해', "'", 'l0ve', '1987'];
    const [input, show] = ['pw', 'show'].map((id) => document.getElementById(id));
    const out = [];
    let s = 1;
    const next = (n) => (s = (s * 48271) % 2147483647) % n;
    for (let k = 0; k < 500; k++) {
      let pw = '';
      for (let i = next(3); i >= 0; i--) pw += pieces[next(pieces.length)];
      if (next(3) === 0) pw += pw;
      input.value = pw;
      show.click(); // shown, and hidden again, each drawn at once
      show.click();
      const said = Array.from(document.querySelectorAll('#findings .msg, #warning'), (e) => e.textContent).join(' ');
      if (/['→●]/.test(said.replaceAll("'●●●'", ''))) out.push(pw + ': ' + said);
    }
    return out;
  });
  assert.deepEqual(leaks.slice(0, 5), [], `${leaks.length} hidden passwords show a piece`);
  await page.fill('#pw', 'dkssud950315');

  await page.click('#show');
  assert.equal(await page.getAttribute('#pw', 'type'), 'text');
  assert.ok((await page.textContent('#findings')).includes("한글 '안녕'을 영문 자판으로 친 것이에요"));
  assert.ok((await page.textContent('#parts')).includes('dkssud'));
  assert.equal(await page.textContent('#typed'), '한글 자판으로 치면: 안녕950315');
  if (process.env.PWKO_SHOTS) await page.screenshot({ path: path.join(process.env.PWKO_SHOTS, file + '.weak.png'), fullPage: true });

  // The bar and the profile.
  await page.selectOption('#min', '0');
  await page.waitForFunction(() => document.getElementById('verdict').textContent.endsWith('통과'));
  await page.selectOption('#min', '3');
  await page.check('#zx');
  await page.waitForFunction(() => !document.getElementById('findings').textContent.includes('korean-keyboard'));
  await page.uncheck('#zx');
  await page.waitForFunction(() => document.getElementById('findings').textContent.includes('korean-keyboard'));

  // A long Hangul sentence passes; the times table is filled. (Wait for what
  // only this password shows: the zxcvbn profile also scores the last one 4.)
  await page.fill('#pw', '검은 고양이가 2시에 우산을 샀다');
  await page.waitForFunction(() => document.getElementById('t-offline_fast').textContent === '100년 이상');
  assert.match(await page.textContent('#verdict'), /^점수 4\/4 · 아주 강함 · 통과$/);
  // An example button.
  await page.click('button.ex >> text=ㅂㅈㄷㄱ1234');
  await page.waitForFunction(() => document.getElementById('findings').textContent.includes("'qwer1234'를 한글 자판으로 친 것이에요"));
  // Clearing hides the result.
  await page.fill('#pw', '');
  await page.waitForFunction(() => document.getElementById('result').hidden);

  // The converter, both ways.
  await page.fill('#conv', 'gksrmf');
  assert.equal(await page.textContent('#conv-out'), '한글 자판: 한글');
  await page.fill('#conv', '사랑해');
  assert.equal(await page.textContent('#conv-out'), '영문 자판: tkfkdgo');
  assert.match(await page.textContent('#about'), /pwko 0\.1\.0/);
  if (process.env.PWKO_SHOTS) await page.screenshot({ path: path.join(process.env.PWKO_SHOTS, file + '.png'), fullPage: true });

  assert.deepEqual(requests, [], 'network requests');
  assert.deepEqual(errors, [], 'console errors');
  await page.close();
}

(async () => {
  const browser = await chromium.launch();
  try {
    for (const f of ['pwko.html', 'pwko.artifact.html']) await run(browser, f);
  } finally {
    await browser.close();
  }
  console.log('pwko e2e: both pages in Chromium from file://: weak and strong passwords, masking, 보이기, bar, zxcvbn switch, examples, converter; no requests, no console errors');
})().catch((e) => {
  console.log('FAIL ' + (e.stack || e));
  process.exit(1);
});
