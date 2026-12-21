// End to end in Chromium from file://, both editions (the second without
// DecompressionStream, so the page's own inflater starts the engine): the example school,
// edits to blocks and rules, a registration file and a pasted range read over it (settings
// kept), stop a long search (best plan kept), solve, look a student up, fix a course to its
// block and solve again around it, download the workbook and the project file and compare
// them with the CLI, open the project file again. Zero network requests and zero console
// errors throughout.
// usage: node e2e.mjs DIST_DIR CLI_BIN
import fs from 'node:fs';
import path from 'node:path';
import os from 'node:os';
import { execFileSync } from 'node:child_process';
import { createRequire } from 'node:module';
const require = createRequire(import.meta.url);
const { chromium } = require('playwright');

const [dist, bin] = process.argv.slice(2);
const tmp = fs.mkdtempSync(path.join(os.tmpdir(), 'blockplan-e2e-'));
const cli = (...args) => {
  try { return execFileSync(bin, args, { encoding: 'utf8', stdio: ['ignore', 'pipe', 'pipe'] }); }
  catch (e) { return e.stdout; }
};
let fails = 0;
const fail = (m) => { console.error('FAIL ' + m); fails++; };
// Chromium keeps a Korean download name only when its locale can spell it on disk.
const browser = await chromium.launch({ env: { ...process.env, LANG: 'C.UTF-8', LC_ALL: 'C.UTF-8' } });

async function download(page, clickSel, name) {
  const [dl] = await Promise.all([page.waitForEvent('download'), page.click(clickSel)]);
  const p = path.join(tmp, name);
  await dl.saveAs(p);
  return { path: p, suggested: dl.suggestedFilename() };
}
const solved = (page) => page.waitForFunction(() => document.getElementById('stop').hidden && !document.getElementById('result').hidden && document.querySelector('#tech-text').textContent.includes('초 동안'), null, { timeout: 60000 });

for (const [edition, inflater] of [['blockplan.html', false], ['blockplan.artifact.html', true]]) {
  const page = await browser.newPage({ acceptDownloads: true, viewport: { width: 1300, height: 900 } });
  if (inflater) await page.addInitScript(() => { delete window.DecompressionStream; });
  const external = [], errors = [];
  page.on('request', (r) => { if (!/^(file|blob|data):/.test(r.url())) external.push(r.url()); });
  page.on('console', (m) => { if (m.type() === 'error') errors.push(m.text()); });
  page.on('pageerror', (e) => errors.push(String(e)));
  await page.goto('file://' + path.resolve(dist, edition));
  const tag = edition.replace('.html', '') + (inflater ? ' (own inflater)' : '');
  const S = () => page.evaluate(() => JSON.parse(JSON.stringify(window.__blockplan.S.project)));
  const boundSays = (re) => page.waitForFunction((src) => new RegExp(src).test(document.getElementById('bound-box').textContent), re.source, { timeout: 20000 });

  // the example school
  await page.click('#example');
  await boundSays(/학생 192명, 선택 768개, 블록 4개/);
  if (!/192/.test(await page.textContent('#reg-facts'))) fail(`${tag}: registration facts`);
  if ((await page.locator('#courses-t tbody tr').count()) !== 16) fail(`${tag}: course table rows`);

  // blocks: 5, then back to 4; a rule and a teacher, one bad line each
  await page.fill('#nblocks', '5');
  await page.dispatchEvent('#nblocks', 'change');
  await boundSays(/블록 5개/);
  if ((await page.locator('#blocks-t thead th').count()) !== 6) fail(`${tag}: five blocks not shown`);
  await page.fill('#nblocks', '4');
  await page.dispatchEvent('#nblocks', 'change');
  await boundSays(/블록 4개/);
  await page.click('#more summary');
  await page.fill('#apart', '물리학, 화학\n물리학, 없는과목');
  await page.dispatchEvent('#apart', 'change');
  if (!/없는 과목: 없는과목/.test(await page.textContent('#apart-status'))) fail(`${tag}: unknown course in a rule not reported`);
  await page.fill('#teachers', '김교사\t일본어, 중국어\t3\n박교사: 기하 (최대 2)');
  await page.dispatchEvent('#teachers', 'change');
  let p = await S();
  if (!(p.rules.length === 1 && p.rules[0].courses.join() === '물리학,화학')) fail(`${tag}: rules ${JSON.stringify(p.rules)}`);
  if (JSON.stringify(p.teachers) !== JSON.stringify([{ id: '김교사', courses: ['일본어', '중국어'], max: 3 }, { id: '박교사', courses: ['기하'], max: 2 }])) fail(`${tag}: teachers ${JSON.stringify(p.teachers)}`);

  // a registration file over it: the students change, the settings stay
  const csv = await page.evaluate(() => window.__blockplan.exampleCsv());
  const lines = csv.trim().split('\r\n');
  const fewer = path.join(tmp, '수강신청 정정.csv');
  fs.writeFileSync(fewer, lines.slice(0, 181).join('\r\n'));
  await page.setInputFiles('#reg-file', fewer);
  await boundSays(/학생 180명/);
  p = await S();
  if (!(p.blocks.every((b) => b.rooms === 8) && p.rules.length === 1 && p.teachers.length === 2 && p.title.startsWith('예시'))) fail(`${tag}: settings not kept over a new registration`);
  // a pasted range: the whole school again
  await page.click('#paste-open');
  await page.fill('#paste', lines.map((l) => l.replaceAll(',', '\t')).join('\n'));
  await page.click('#paste-go');
  await boundSays(/학생 192명/);
  if (!/붙여넣은 표를 읽었어요/.test(await page.textContent('#reg-status'))) fail(`${tag}: paste status`);

  // a long search, stopped: the best plan so far is kept
  await page.selectOption('#seconds', '60');
  await page.click('#solve');
  await page.waitForSelector('#result:not([hidden])', { timeout: 30000 });
  await page.waitForTimeout(1000);
  const t0 = Date.now();
  await page.click('#stop');
  await page.waitForFunction(() => document.getElementById('stop').hidden);
  await page.waitForFunction(() => /멈춘 때까지/.test(document.getElementById('status-words').textContent));
  if (Date.now() - t0 > 3000) fail(`${tag}: stopping took ${Date.now() - t0} ms`);

  // a 10 s search to the end
  await page.selectOption('#seconds', '10');
  await page.click('#solve');
  await solved(page);
  const sections = await page.locator('#plan-t .sec').count();
  const dropped = await page.locator('#dropped-t tbody tr').count();
  if (sections < 28) fail(`${tag}: only ${sections} sections`);
  const head = await page.textContent('#headline');
  if (!(dropped ? new RegExp(`${dropped}개는 조정`).test(head) : /모든 학생/.test(head))) fail(`${tag}: headline "${head}" for ${dropped} left out`);

  // look a student up: every chosen course is in a block or listed to talk over
  await page.fill('#find', '20305');
  const found = await page.textContent('#find-out');
  if (!/20305/.test(found) || (found.match(/→/g) || []).length !== 4) fail(`${tag}: student lookup shows "${found}"`);
  if ((await page.locator('#plan-t .sec.lit').count()) + (found.match(/조정 필요/g) || []).length !== 4) fail(`${tag}: the student's sections are not lit`);
  await page.fill('#find', '');

  // fix 물리학 to its block, solve again around it
  const chip = page.locator('#plan-t .sec', { hasText: '물리학' }).first();
  const label = await chip.getAttribute('aria-label');
  const block = label.match(/, (\S+) 블록/)[1];
  await chip.click();
  await page.click('#menu button.secondary');
  p = await S();
  if (JSON.stringify(p.courses.find((c) => c.id === '물리학').blocks) !== JSON.stringify([block])) fail(`${tag}: 물리학 not fixed to ${block}`);
  if (!(await page.locator('#courses-t tr.pinned').count())) fail(`${tag}: the course table does not show the pin`);
  await page.click('#resolve');
  await solved(page);
  const after = await page.locator('#plan-t .sec.pinned').evaluateAll((xs) => xs.map((x) => x.getAttribute('aria-label')));
  if (!after.length || !after.every((a) => a.includes(`, ${block} 블록`))) fail(`${tag}: fixed course moved: ${after.join(' | ')}`);
  // the search began from the plan on screen, so it leaves out no more than that plan did
  const facts = await page.textContent('#facts');
  if (!facts.includes(`앞의 편성(조정 ${dropped}개)에서 출발`)) fail(`${tag}: the second search did not start from the plan on screen: "${facts}"`);
  const left = await page.locator('#dropped-t tbody tr').count();
  if (left > dropped) fail(`${tag}: ${left} left out after fixing a course, ${dropped} before`);

  // the project file and the workbook = the CLI
  const pr = await download(page, '#get-project', `${tag}.json`);
  const j = JSON.parse(fs.readFileSync(pr.path, 'utf8'));
  if (!pr.suggested.endsWith('편성 파일.json')) fail(`${tag}: project file named ${pr.suggested}`);
  const { app, version, plan, ...project } = j;
  if (app !== 'anollim-blockplan' || !plan) fail(`${tag}: project file lacks app or plan`);
  const projectFile = path.join(tmp, `${tag}-project.json`), planFile = path.join(tmp, `${tag}-plan.json`);
  fs.writeFileSync(projectFile, JSON.stringify(project));
  fs.writeFileSync(planFile, JSON.stringify(plan));
  const nc = JSON.parse(cli('check', projectFile, planFile, '--json'));
  if (nc.dropped.length !== left) fail(`${tag}: the page lists ${left} to talk over, the CLI check ${nc.dropped.length}`);
  if (nc.report.hard) fail(`${tag}: the plan breaks ${nc.report.hard} rules`);
  const x = await download(page, '#get-xlsx', `${tag}.xlsx`);
  if (x.suggested !== `${project.title}.xlsx`) fail(`${tag}: workbook named ${x.suggested}`);
  const xp = path.join(tmp, `${tag}-xlsxplan.json`);
  fs.writeFileSync(xp, JSON.stringify(await page.evaluate(() => window.__blockplan.xlsxPlan())));
  const cliX = path.join(tmp, `${tag}-cli.xlsx`);
  cli('xlsx', projectFile, xp, '-o', cliX);
  if (!fs.readFileSync(x.path).equals(fs.readFileSync(cliX))) fail(`${tag}: workbook bytes differ from the CLI`);

  // the project file opens again to the same state
  const before = await page.evaluate(() => window.__blockplan.projectText());
  await page.setInputFiles('#open', pr.path);
  await page.waitForFunction(() => /열었어요/.test(document.getElementById('file-status').textContent));
  await page.waitForFunction(() => !document.getElementById('result').hidden);
  const again = await page.evaluate(() => window.__blockplan.projectText());
  if (before !== again) fail(`${tag}: project file does not reopen to the same state`);
  if ((await page.locator('#dropped-t tbody tr').count()) !== left) fail(`${tag}: reopened plan lists another number to talk over`);

  if (external.length) fail(`${tag}: network requests: ${external.join(', ')}`);
  if (errors.length) fail(`${tag}: console errors: ${errors.join(' | ')}`);
  console.log(`blockplan e2e: ${tag}: example, blocks and rules, new registration and paste (settings kept), stop, solve (${sections} sections, ${dropped} to talk over = CLI check), lookup, fix a course and solve around it from the plan (${dropped} → ${left}), .xlsx = CLI bytes, project file round trip; 0 network requests, 0 console errors`);
  await page.close();
}
await browser.close();
fs.rmSync(tmp, { recursive: true, force: true });
if (fails) { console.error(`blockplan e2e: ${fails} failures`); process.exit(1); }
