// End to end in Chromium from file://, both editions: fill the example ward, paste a request
// table, solve, watch the best roster so far, stop a long search, edit a cell (it is
// re-checked and fixed), solve again around the fixed cell, download the workbook and the
// settings file and compare them with the CLI, save and load in this browser, move on to
// the next month. Zero network requests and zero console errors throughout.
// usage: node e2e.mjs DIST_DIR CLI_BIN
import fs from 'node:fs';
import path from 'node:path';
import os from 'node:os';
import { execFileSync } from 'node:child_process';
import { createRequire } from 'node:module';
const require = createRequire(import.meta.url);
const { chromium } = require('playwright');

const [dist, bin] = process.argv.slice(2);
const tmp = fs.mkdtempSync(path.join(os.tmpdir(), 'dutyroster-e2e-'));
const cli = (...args) => {
  try { return execFileSync(bin, args, { encoding: 'utf8', stdio: ['ignore', 'pipe', 'pipe'] }); }
  catch (e) { return e.stdout; }
};
let fails = 0;
const fail = (m) => { console.error('FAIL ' + m); fails++; };
// Chromium keeps a Korean download name only when its locale can spell it on disk (with
// LANG unset it saves every such file as "download"), so give it a UTF-8 locale as any
// desktop has.
const browser = await chromium.launch({ env: { ...process.env, LANG: 'C.UTF-8', LC_ALL: 'C.UTF-8' } });

async function download(page, clickSel, name) {
  const [dl] = await Promise.all([page.waitForEvent('download'), page.click(clickSel)]);
  const p = path.join(tmp, name);
  await dl.saveAs(p);
  return { path: p, suggested: dl.suggestedFilename() };
}

for (const edition of ['dutyroster.html', 'dutyroster.artifact.html']) {
  const page = await browser.newPage({ acceptDownloads: true, viewport: { width: 1300, height: 900 } });
  const external = [], errors = [];
  page.on('request', (r) => { if (!/^(file|blob|data):/.test(r.url())) external.push(r.url()); });
  page.on('console', (m) => { if (m.type() === 'error') errors.push(m.text()); });
  page.on('pageerror', (e) => errors.push(String(e)));
  await page.goto('file://' + path.resolve(dist, edition));
  const tag = edition.replace('.html', '');

  // fill
  await page.click('#example');
  const nPeople = await page.locator('#people tbody tr').count();
  if (nPeople !== 14) fail(`${tag}: example has ${nPeople} people`);
  // paste a request table: 김민지 wants day 2 off (must), 이서연 a D on day 3
  await page.click('#paste-req-open');
  await page.fill('#paste-req', '김민지\t\t연차\n이서연\t\t\tD');
  await page.click('#paste-req-go');
  const r1 = await page.textContent('#req tbody tr:nth-child(1) td:nth-child(3) button');
  const r2 = await page.textContent('#req tbody tr:nth-child(2) td:nth-child(4) button');
  if (r1 !== 'O!' || r2 !== 'D') fail(`${tag}: pasted requests read as ${r1} / ${r2}`);

  // a long search, stopped: the best roster so far is kept
  await page.selectOption('#seconds', '60');
  await page.click('#solve');
  await page.waitForSelector('#result:not([hidden])', { timeout: 20000 });
  await page.waitForTimeout(1500);
  const t0 = Date.now();
  await page.click('#stop');
  await page.waitForFunction(() => document.getElementById('stop').hidden);
  if (Date.now() - t0 > 3000) fail(`${tag}: stopping took ${Date.now() - t0} ms`);
  if (!(await page.textContent('#headline'))) fail(`${tag}: no roster after stop`);

  // a 5 s search to the end
  await page.selectOption('#seconds', '5');
  await page.click('#solve');
  await page.waitForFunction(() => document.getElementById('stop').hidden && document.querySelector('#tech-text').textContent.includes('초 동안'), null, { timeout: 30000 });
  const rows = await page.locator('#roster tbody tr:not(.count)').count();
  if (rows !== 14) fail(`${tag}: roster has ${rows} rows`);
  const hard = await page.locator('#problems li.hard').count();
  if (hard) fail(`${tag}: the example roster breaks ${hard} hard rules`);
  const day2 = await page.textContent('#roster button[data-p="0"][data-d="2"]');
  if (day2 !== 'O') fail(`${tag}: must-have leave on day 2 not kept (${day2})`);

  // hand edit: 김민지 day 10 -> N, fixed, re-checked
  await page.click('#roster button[data-p="0"][data-d="10"]');
  await page.click('#menu button[aria-label="N로 바꾸고 고정"]');
  await page.waitForFunction(() => document.querySelector('#roster button[data-p="0"][data-d="10"]')?.classList.contains('pinned'));
  const edited = await page.textContent('#roster button[data-p="0"][data-d="10"]');
  if (edited !== 'N') fail(`${tag}: edited cell shows ${edited}`);
  const pageProblems = (await page.locator('#problems li').allTextContents()).map((t) => t.replace(/^(꼭|가능하면)/, ''));
  const s1 = await download(page, '#get-settings', `${tag}-edited.json`);
  const j1 = JSON.parse(fs.readFileSync(s1.path, 'utf8'));
  if (!j1.pins.some((p) => p.who === 0 && p.day === 10 && p.code === 'N')) fail(`${tag}: settings file lacks the fixed cell`);
  const rosterFile = path.join(tmp, `${tag}-roster.json`);
  fs.writeFileSync(rosterFile, JSON.stringify(j1.roster));
  const nc = JSON.parse(cli('check', s1.path, rosterFile, '--json'));
  const cliProblems = nc.violations.map((v) => v.text);
  if (JSON.stringify([...cliProblems].sort()) !== JSON.stringify([...pageProblems].sort())) fail(`${tag}: page problems differ from the CLI check:\n${pageProblems.join('\n')}\n--\n${cliProblems.join('\n')}`);

  // solve again around the fixed cell
  await page.click('#resolve');
  await page.waitForFunction(() => document.getElementById('stop').hidden && document.querySelector('#tech-text').textContent.includes('초 동안'), null, { timeout: 30000 });
  const kept = await page.textContent('#roster button[data-p="0"][data-d="10"]');
  if (kept !== 'N') fail(`${tag}: fixed cell changed to ${kept} after solving again`);

  // workbook = CLI bytes
  const s2 = await download(page, '#get-settings', `${tag}-final.json`);
  const j2 = JSON.parse(fs.readFileSync(s2.path, 'utf8'));
  const x = await download(page, '#get-xlsx', `${tag}.xlsx`);
  const [y, m] = j2.start.split('-').map(Number);
  const title = `${y}년 ${m}월 근무표`;
  if (x.suggested !== `${title}.xlsx`) fail(`${tag}: workbook named ${x.suggested}`);
  const rf2 = path.join(tmp, `${tag}-roster2.json`);
  fs.writeFileSync(rf2, JSON.stringify(j2.roster));
  const cliX = path.join(tmp, `${tag}-cli.xlsx`);
  cli('xlsx', s2.path, rf2, '--title', title, '-o', cliX);
  if (!fs.readFileSync(x.path).equals(fs.readFileSync(cliX))) fail(`${tag}: workbook bytes differ from the CLI`);

  // the settings file opens again to the same state
  const before = await page.evaluate(() => window.__dutyroster.settingsText());
  await page.setInputFiles('#open', s2.path);
  await page.waitForFunction(() => /불러왔어요/.test(document.getElementById('file-status').textContent));
  const after = await page.evaluate(() => window.__dutyroster.settingsText());
  if (before !== after) fail(`${tag}: settings file does not reopen to the same state`);

  // this browser
  await page.click('#save-local');
  const saved = await page.textContent('#get-status');
  if (!/저장했어요|저장할 수 없어요/.test(saved)) fail(`${tag}: save in browser said ${saved}`);
  if (/저장했어요/.test(saved)) {
    await page.click('#load-local');
    await page.waitForFunction(() => /불러왔어요/.test(document.getElementById('file-status').textContent));
  }

  // next month: last three days carried over
  const last3 = j2.roster.rows[0].slice(-3);
  await page.click('#next-month');
  const prev = await page.evaluate(() => window.__dutyroster.S.people[0].prev);
  if (JSON.stringify(prev) !== JSON.stringify(last3)) fail(`${tag}: next month carried ${prev} instead of ${last3}`);
  const month = await page.inputValue('#month');
  if (+month !== (m % 12) + 1) fail(`${tag}: next month is ${month}`);

  if (external.length) fail(`${tag}: network requests: ${external.join(', ')}`);
  if (errors.length) fail(`${tag}: console errors: ${errors.join(' | ')}`);
  console.log(`dutyroster e2e: ${tag}: paste, stop, solve, edit + re-check (= CLI), solve around a fixed cell, .xlsx = CLI bytes, settings round trip, next month; 0 network requests, 0 console errors`);
  await page.close();
}
await browser.close();
fs.rmSync(tmp, { recursive: true, force: true });
if (fails) { console.error(`dutyroster e2e: ${fails} failures`); process.exit(1); }
