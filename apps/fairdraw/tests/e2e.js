// End-to-end in Chromium (Playwright), for each edition of dist/ opened from file://:
//  1. the organizer's tab: an Excel roster (openpyxl) read, title and kind set, the
//     commitment card made; the keep file and the roster file downloaded;
//  2. the draw: the public value typed as people type it, the record downloaded and compared
//     byte for byte with the CLI drawing from the downloaded keep file;
//  3. another browser (a fresh context, no storage shared): the record pasted into
//     '결과 확인' with the fingerprint from the card → pass; a changed roster line, a
//     changed seed digit and two swapped result lines → each refused by its check; the
//     right record against another fingerprint → refused;
//  4. a third browser loads the keep file on '추첨하기' and draws the same record;
//  5. slot assignment from pasted lists, tiers, groups: card made and checked;
//  zero network requests, no console errors.
//
//   node apps/fairdraw/tests/e2e.js [screenshot dir]
'use strict';
const fs = require('node:fs');
const os = require('node:os');
const path = require('node:path');
const { execFileSync } = require('node:child_process');
const { chromium } = require('playwright');

const APP = path.join(__dirname, '..');
const ROOT = path.join(APP, '..', '..');
const CLI = path.join(ROOT, 'target', 'release', 'fairdraw');
const shots = process.argv[2];
const tmp = fs.mkdtempSync(path.join(os.tmpdir(), 'fairdraw-e2e-'));
const must = (ok, msg) => { if (!ok) throw new Error(msg); };

(async () => {
  execFileSync('cargo', ['build', '-q', '--release', '-p', 'fairdraw', '--bin', 'fairdraw'], { cwd: ROOT, stdio: 'inherit' });
  // a UTF-8 locale, or Chromium on Linux names Korean downloads "download"
  const browser = await chromium.launch({ env: { ...process.env, LANG: 'C.UTF-8', LC_ALL: 'C.UTF-8' } });
  let steps = 0, refusals = 0;
  const requests = [], errors = [];
  const open = async (edition, hash) => {
    const ctx = await browser.newContext({ acceptDownloads: true, viewport: { width: 1200, height: 900 }, deviceScaleFactor: shots ? 2 : 1 });
    const page = await ctx.newPage();
    page.on('request', (r) => { const u = r.url(); if (!/^(file|blob|data):/.test(u)) requests.push(u); });
    page.on('console', (m) => { if (m.type() === 'error') errors.push(m.text()); });
    page.on('pageerror', (e) => errors.push(String(e)));
    await page.goto('file://' + path.join(APP, 'dist', edition) + (hash || ''));
    await page.waitForFunction(() => document.querySelector('#ver').textContent.length > 0, null, { timeout: 30000 });
    return { ctx, page };
  };
  const download = async (page, sel, name) => {
    const [d] = await Promise.all([page.waitForEvent('download'), page.click(sel)]);
    must(d.suggestedFilename().endsWith(name), `download name ${d.suggestedFilename()}, want …${name}`);
    const p = path.join(tmp, `${steps}-${name}`);
    await d.saveAs(p);
    return fs.readFileSync(p);
  };
  const shot = async (page, name) => { if (shots) await page.screenshot({ path: path.join(shots, name), fullPage: true }); };
  const verifyRuns = (page) => page.evaluate(() => +document.querySelector('#verify-out').dataset.runs || 0);
  const verify = async (page, record, published) => {
    const n = await verifyRuns(page);
    await page.fill('#record', record);
    await page.fill('#published', published);
    await page.click('#do-verify');
    await page.waitForFunction((k) => (+document.querySelector('#verify-out').dataset.runs || 0) > k, n, { timeout: 30000 });
    return page.evaluate(() => ({
      ok: document.querySelector('#verify-out').dataset.ok === 'true',
      head: document.querySelector('#verdict-head').textContent,
      failed: [...document.querySelectorAll('#v-checks li.no b')].map((b) => b.textContent),
    }));
  };

  for (const edition of ['fairdraw.html', 'fairdraw.artifact.html']) {
    // 1. the organizer's tab
    const A = await open(edition);
    const pa = A.page;
    await pa.setInputFiles('#in', path.join(__dirname, 'fixtures', 'roster-openpyxl.xlsx'));
    await pa.waitForFunction(() => document.querySelector('#roster-summary').textContent.startsWith('참가자 12명'));
    must((await pa.textContent('#roster-status')).includes("시트 '신청자'"), 'hidden sheet skipped');
    must(await pa.isVisible('#columns-box'), 'the column picker shows for a table');
    // 이름 + 연락처: phone numbers cut to four digits
    await pa.check('#columns input[value="2"]');
    await pa.waitForFunction(() => document.querySelector('#roster').value.startsWith('김민수 1001\n'));
    await pa.uncheck('#columns input[value="2"]');
    await pa.waitForFunction(() => document.querySelector('#roster').value.startsWith('김민수\n'));
    await pa.fill('#title', 'e2e 송년회 경품 추첨');
    await pa.fill('#notes', '12월 19일 20시 3층 회의실');
    await pa.fill('#pick-count', '3');
    must(/제\d+회/.test(await pa.inputValue('#beacon-desc')), 'lotto description with its round');
    await shot(pa, `1-prepare-${edition}.png`);
    await pa.click('#make-card');
    await pa.waitForSelector('#card-box:not([hidden])');
    const short = (await pa.textContent('#card-fp')).trim();
    const full = (await pa.textContent('#card-fp-full')).trim();
    must(/^[0-9a-f]{4} [0-9a-f]{4} [0-9a-f]{4} [0-9a-f]{4}$/.test(short) && full.startsWith(short.replace(/ /g, '')), 'fingerprint on the card');
    must(await pa.isDisabled('#title'), 'the plan is locked once the card is made');
    must((await pa.inputValue('#notice')).includes(`약속 번호: ${short}`), 'notice carries the fingerprint');
    const keep = await download(pa, '#save-keep', '보관 파일 (비밀).txt');
    const rosterFile = await download(pa, '#save-roster', '명단.txt');
    must(rosterFile.toString() === execFileSync(CLI, ['roster', path.join(__dirname, 'fixtures', 'roster-openpyxl.xlsx')], { stdio: ['ignore', 'pipe', 'ignore'] }).toString(), 'roster file = CLI roster');
    const keepPath = path.join(tmp, `keep-${edition}.txt`);
    fs.writeFileSync(keepPath, keep);
    await shot(pa, `2-card-${edition}.png`);
    steps++;

    // 2. the draw, in the same tab
    await pa.click('#go-draw');
    await pa.waitForSelector('#keep-loaded:not([hidden])');
    await pa.fill('#beacon-value', '03, 11, 19, 27, 35, 42 + 보너스 07');
    await pa.waitForFunction(() => document.querySelector('#beacon-read').textContent.includes('3 11 19 27 35 42 7'));
    await pa.click('#do-draw');
    await pa.waitForSelector('#draw-out:not([hidden])');
    must((await pa.$$('#result-list li')).length === 3, 'three winners');
    const record = (await download(pa, '#save-record', '검증 기록.txt')).toString();
    const cli = execFileSync(CLI, ['draw', keepPath, '--value', '3 11 19 27 35 42 7']).toString();
    must(record === cli, 'the page record equals the CLI drawing from the downloaded keep file');
    must((await pa.inputValue('#result-notice')).endsWith(record), 'the result notice ends with the record');
    await shot(pa, `3-draw-${edition}.png`);
    // the organizer checks it right away
    await pa.click('#check-now');
    await pa.waitForFunction(() => document.querySelector('#verify-out').dataset.ok === 'true');
    steps++;

    // 3. a participant in another browser
    const B = await open(edition, '#verify');
    const pb = B.page;
    must(await pb.isVisible('#panel-verify'), '#verify opens the checker');
    let v = await verify(pb, record, short);
    must(v.ok && v.head === '같은 결과가 나왔어요', 'the record passes in another browser');
    await shot(pb, `4-verify-${edition}.png`);
    const lines = record.split('\n');
    const r = lines.indexOf('== roster ==') + 1;
    const t1 = [...lines]; t1[r + 1] = t1[r + 1].slice(0, -1) + (t1[r + 1].endsWith('훈') ? '헌' : '훈');
    const s = lines.findIndex((l) => l.startsWith('seed: '));
    const t2 = [...lines]; t2[s] = t2[s].slice(0, -1) + (t2[s].endsWith('0') ? '1' : '0');
    const res = lines.indexOf('== result ==') + 1;
    const t3 = [...lines]; const a = t3[res].split(' '), b = t3[res + 1].split(' ');
    t3[res] = [a[0], ...b.slice(1)].join(' '); t3[res + 1] = [b[0], ...a.slice(1)].join(' ');
    for (const [what, text, pub, want] of [
      ['roster line', t1.join('\n'), short, '명단'],
      ['seed digit', t2.join('\n'), short, '씨앗'],
      ['result order', t3.join('\n'), short, '결과'],
      ['another fingerprint', record, '0123 4567 89ab cdef', '공지된 약속 번호'],
    ]) {
      v = await verify(pb, text, pub);
      must(!v.ok && v.head === '기록이 맞지 않아요', `${what}: refused`);
      must(v.failed.includes(want), `${what}: failed ${v.failed}, want ${want}`);
      refusals++;
    }
    await shot(pb, `5-tampered-${edition}.png`);
    // the whole result notice pasted (a messenger adds CR LF)
    v = await verify(pb, (await pa.inputValue('#result-notice')).replace(/\n/g, '\r\n'), short);
    must(v.ok, 'the whole result notice verifies');
    await B.ctx.close();
    steps++;

    // 4. draw day on another computer: the keep file
    const C = await open(edition, '#draw');
    const pc = C.page;
    await pc.setInputFiles('#keep-file', keepPath);
    await pc.waitForSelector('#keep-loaded:not([hidden])');
    must((await pc.textContent('#keep-summary')).includes(short), 'keep file shows its fingerprint');
    await pc.fill('#beacon-value', '3 11 19 27 35 42 7');
    await pc.click('#do-draw');
    await pc.waitForSelector('#draw-out:not([hidden])');
    must((await download(pc, '#save-record', '검증 기록.txt')).toString() === record, 'the same record from the keep file in another browser');
    await C.ctx.close();
    steps++;

    // 5. other kinds in the organizer's tab: assignment with a waiting list, tiers, groups
    await pa.click('#tab-prepare');
    await pa.click('#reset-plan');
    await pa.click('#reset-plan');
    must(!(await pa.isDisabled('#title')), 'reset unlocks the plan');
    await pa.fill('#title', '지하주차장 지정석 배정');
    await pa.fill('#roster', '101동 1203호\n101동 704호\n102동 1501호\n102동 302호\n103동 905호\n');
    await pa.click('[data-kind=assign]');
    await pa.fill('#slots', 'B1-01\nB1-02\nB1-03\n');
    await pa.waitForFunction(() => document.querySelector('#slots-summary').textContent.includes('대기 순번'));
    await pa.check('input[name=beacon][value=custom]');
    await pa.selectOption('#beacon-format', 'text');
    await pa.fill('#beacon-desc', '2027-01-02 09:00 KST 이후 첫 비트코인 블록의 해시');
    await pa.click('#make-card');
    await pa.waitForSelector('#card-box:not([hidden])');
    const short2 = (await pa.textContent('#card-fp')).trim();
    must(short2 !== short, 'a new card');
    await pa.click('#go-draw');
    await pa.fill('#beacon-value', '00000000000000000001A7C4E2B9D06F53C8A1E7B4D2F9063C5E8A1B7D4F2C90');
    await pa.click('#do-draw');
    await pa.waitForFunction(() => !document.querySelector('#draw-out').hidden && document.querySelector('#result-list').textContent.includes('대기 1번'));
    const n2 = await verifyRuns(pa);
    await pa.click('#check-now');
    await pa.waitForFunction((k) => (+document.querySelector('#verify-out').dataset.runs || 0) > k, n2);
    must((await pa.getAttribute('#verify-out', 'data-ok')) === 'true' && (await pa.inputValue('#published')) === short2, 'assign: the organizer\'s check passes');
    for (const [k, setup, expect] of [
      ['tiers', async () => {}, '1등'],
      ['groups', async () => { await pa.fill('#group-count', '2'); }, '1조'],
    ]) {
      await pa.click('#tab-prepare');
      await pa.click('#reset-plan');
      await pa.click('#reset-plan');
      await pa.fill('#title', `e2e ${k}`);
      await pa.click('#sample');
      await pa.waitForFunction(() => document.querySelector('#roster-summary').textContent.startsWith('참가자 12명'));
      await pa.click(`[data-kind=${k}]`);
      await setup();
      await pa.check('input[name=beacon][value=none]');
      await pa.click('#make-card');
      await pa.waitForSelector('#card-box:not([hidden])');
      await pa.click('#go-draw');
      must(await pa.isHidden('#beacon-step'), 'no public value step without one');
      await pa.click('#do-draw');
      await pa.waitForFunction((e) => !document.querySelector('#draw-out').hidden && document.querySelector('#result-list').textContent.includes(e), expect);
      const n = await verifyRuns(pa);
      await pa.click('#check-now');
      await pa.waitForFunction((k) => (+document.querySelector('#verify-out').dataset.runs || 0) > k, n);
      must((await pa.getAttribute('#verify-out', 'data-ok')) === 'true', `${k}: the organizer's check passes`);
      must((await pa.textContent('#v-warnings')).includes('공개 값 없이'), 'no public value is pointed out');
    }
    await A.ctx.close();
    steps++;
    console.log(`fairdraw e2e: ${edition}: prepare, card, draw (= CLI), verify in another browser, ${refusals} tampered records refused so far, keep file on another browser, assign/tiers/groups`);
  }
  await browser.close();
  if (requests.length) throw new Error('network requests: ' + requests.join(', '));
  if (errors.length) throw new Error('console errors: ' + errors.join(' | '));
  console.log(`fairdraw e2e: ${steps} steps over both editions, ${refusals} tampered records refused, 0 network requests, no console errors`);
})().catch((e) => { console.error('fairdraw e2e: FAIL ' + (e.stack || e)); process.exit(1); });
