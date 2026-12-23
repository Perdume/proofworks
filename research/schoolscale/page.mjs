// A made-up school in the page itself: how long the page stands still (main thread) and how
// much memory the engine takes at each step, in Chromium from file://.
//   node page.mjs DIR [--slow N] [--seconds S]
// DIR holds what run.py left there (N학년 수강신청.xlsx, N.json, 1학년 명단.xlsx); --slow
// N makes the page's own thread N times slower, as an old school computer.
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { createRequire } from 'node:module';
import { fileURLToPath } from 'node:url';
const require = createRequire(import.meta.url);
const { chromium } = require('playwright');
const here = path.dirname(fileURLToPath(import.meta.url));
const args = process.argv.slice(2);
const opt = (k, d) => { const i = args.indexOf(k); return i < 0 ? d : args.splice(i, 2)[1]; };
const slow = +opt('--slow', 1), seconds = +opt('--seconds', 10), dir = args[0];
const label = path.basename(dir);
const server = await chromium.launchServer({ env: { ...process.env, LANG: 'C.UTF-8', LC_ALL: 'C.UTF-8' } });
const browser = await chromium.connect(server.wsEndpoint());
const page = await browser.newPage({ acceptDownloads: true, viewport: { width: 1300, height: 900 } });
const errors = [];
page.on('console', (m) => { if (m.type() === 'error') errors.push(m.text()); });
page.on('pageerror', (e) => errors.push(String(e)));
await page.addInitScript(() => {
  window.__long = [];
  new PerformanceObserver((l) => { for (const e of l.getEntries()) window.__long.push(Math.round(e.duration)); }).observe({ entryTypes: ['longtask'] });
});
const cdp = await page.context().newCDPSession(page);
if (slow > 1) await cdp.send('Emulation.setCPUThrottlingRate', { rate: slow });
const rss = () => { // the largest process of this browser, in MB (the page and its workers are one)
  const parent = new Map(), kb = new Map();
  for (const p of fs.readdirSync('/proc')) {
    if (!/^\d+$/.test(p)) continue;
    try {
      const s = fs.readFileSync(`/proc/${p}/status`, 'utf8');
      parent.set(+p, +/PPid:\s*(\d+)/.exec(s)[1]);
      kb.set(+p, +(/VmRSS:\s*(\d+)/.exec(s)?.[1] || 0));
    } catch { /* gone */ }
  }
  const ours = (p) => { for (let i = 0; p && i < 20; i++, p = parent.get(p)) if (p === server.process().pid) return true; return false; };
  return Math.round(Math.max(0, ...[...kb].filter(([p]) => ours(p)).map(([, v]) => v)) / 1024);
};
async function step(name, act) {
  await page.evaluate(() => { window.__long = []; });
  const t0 = Date.now();
  let peak = rss();
  const watch = setInterval(() => { peak = Math.max(peak, rss()); }, 200);
  let note = '';
  try { note = (await act()) || ''; } catch (e) { note = 'ERROR ' + String(e.message || e).split('\n')[0]; }
  clearInterval(watch);
  await page.waitForTimeout(100);
  const long = await page.evaluate(() => window.__long);
  const worst = Math.max(0, ...long), all = long.reduce((a, b) => a + b, 0);
  console.log(`${label} ${name.padEnd(24)} ${((Date.now() - t0) / 1000).toFixed(1).padStart(6)}s  멈춤 최고 ${String(worst).padStart(5)}ms, 합 ${String(all).padStart(6)}ms  메모리 ${peak}MB ${note}`);
}
const wait = (f, arg, ms = 90000) => page.waitForFunction(f, arg, { timeout: ms });
const downloads = fs.mkdtempSync(path.join(os.tmpdir(), 'schoolscale-'));
async function save(sel) {
  const [d] = await Promise.all([page.waitForEvent('download', { timeout: 60000 }), page.click(sel)]);
  const file = path.join(downloads, d.suggestedFilename());
  await d.saveAs(file);
  return `${d.suggestedFilename()} ${Math.round(fs.statSync(file).size / 1024)}KB`;
}
const project = JSON.parse(fs.readFileSync(path.join(dir, '2.json'), 'utf8'));
await step('화면 열기', async () => { await page.goto('file://' + path.join(here, '../../apps/blockplan/dist/blockplan.html')); });
await step('수강신청 읽기', async () => {
  await page.setInputFiles('#reg-file', path.join(dir, '2학년 수강신청.xlsx'));
  await wait(() => /학생/.test(document.getElementById('bound-box').textContent));
  return page.textContent('#bound-box');
});
await step('교실·특별실·교사 적기', async () => {
  for (const [id, value] of [
    ['labs', project.rules.map((r) => `${r.name} ${r.rooms}: ${r.courses.join(', ')}`).join('\n')],
    ['teachers', project.teachers.map((t) => `${t.id}\t${t.courses.join(', ')}\t${t.max}\t${(t.blocks || []).join(', ')}`).join('\n')]]) {
    await page.evaluate(([i, v]) => { document.getElementById('more').open = true; const e = document.getElementById(i); e.value = v; e.dispatchEvent(new Event('change')); }, [id, value]);
  }
  await page.evaluate((p) => { const q = window.__blockplan.S.project; q.blocks.forEach((b, i) => { b.rooms = p.blocks[i].rooms; }); for (const c of q.courses) { const o = p.courses.find((x) => x.id === c.id); Object.assign(c, { min: o.min, max: o.max }, o.sections ? { sections: o.sections } : {}); } return window.__blockplan.refresh(); }, project);
  return `${await page.textContent('#labs-status')} ${await page.textContent('#teachers-status')}`;
});
const solved = () => wait(() => document.getElementById('stop').hidden && !document.getElementById('result').hidden && document.querySelector('#tech-text').textContent.includes('초 동안'));
await page.selectOption('#seconds', String(seconds));
await step('편성 짜기', async () => { await page.click('#solve'); await solved(); return page.textContent('#headline'); });
await step('편성 엑셀', () => save('#get-xlsx'));
await step('바꿔 보기', async () => {
  if (await page.locator('#wi-box').isHidden()) return '조정 없음';
  await page.click('#wi-go');
  await wait(() => !document.getElementById('wi-go').hidden && !document.getElementById('wi-go').disabled && document.getElementById('wi-stop').hidden && document.querySelector('#wi-t tr'));
  return page.textContent('#wi-status');
});
await step('학생 찾기', async () => { await page.fill('#find', '20101'); await page.waitForTimeout(200); return (await page.textContent('#find-out')).slice(0, 60); });
await step('고사: 공통과목', async () => {
  await page.fill('#ex-common', '문학, 대수, 영어Ⅰ'); await page.dispatchEvent('#ex-common', 'change');
  await page.fill('#ex-start', '2027-04-26'); await page.dispatchEvent('#ex-start', 'change');
  await wait(() => /과목|시험/.test(document.getElementById('ex-bound').textContent));
  return (await page.textContent('#ex-bound')).slice(0, 120);
});
await step('고사: 1학년 명단', async () => {
  await page.setInputFiles('#ex-roster-file', path.join(dir, '1학년 명단.xlsx'));
  await wait(() => document.querySelectorAll('#ex-grades tr').length >= 2);
  return (await page.textContent('#ex-grade-status')).slice(0, 120);
});
await step('고사: 3학년 수강신청', async () => {
  await page.setInputFiles('#ex-grade-file', path.join(dir, '3학년 수강신청.xlsx'));
  await wait(() => document.querySelectorAll('#ex-grades tr').length >= 3);
  return (await page.textContent('#ex-grade-status')).slice(0, 120);
});
await step('고사: 하루 교시 4', async () => { await page.fill('#ex-periods', '4'); await page.dispatchEvent('#ex-periods', 'change'); await page.waitForTimeout(1500); return (await page.textContent('#ex-bound')).slice(0, 160); });
await page.selectOption('#ex-seconds', '5');
await step('고사 시간표 짜기', async () => {
  await page.click('#ex-solve');
  await wait(() => document.getElementById('ex-stop').hidden && (!document.getElementById('ex-result').hidden || /[가-힣]/.test(document.getElementById('ex-status').textContent)));
  await page.waitForTimeout(500);
  return `${await page.textContent('#ex-headline')} ${await page.textContent('#ex-status')}`;
});
await step('고사 엑셀', () => save('#ex-xlsx'));
await step('개인별 안내', () => save('#ex-slips'));
await page.selectOption('#sr-seconds', '5');
for (const mode of ['fixed', 'move']) {
  await step(`고사실 배정 ${mode}`, async () => {
    await page.selectOption('#sr-mode', mode);
    await page.click('#sr-solve');
    await wait(() => document.getElementById('sr-stop').hidden && !document.getElementById('sr-result').hidden);
    await page.waitForTimeout(500);
    return page.textContent('#sr-headline');
  });
  await step(`고사실 엑셀 ${mode}`, () => save('#sr-xlsx'));
  await step(`좌석 배치도 ${mode}`, () => save('#sr-seatmap'));
}
await step('감독 양식', () => save('#sr-proctor'));
await step('편성 파일', () => save('#ex-project'));
if (errors.length) console.log(`${label} 콘솔 오류: ${errors.slice(0, 5).join(' | ')}`);
await browser.close();
await server.close();
fs.rmSync(downloads, { recursive: true });
