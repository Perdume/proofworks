// End to end in Chromium from file://, both editions (the second without
// DecompressionStream, so the page's own inflater starts the engine): the example school,
// edits to blocks and rules, a registration file and a pasted range read over it (settings
// kept), stop a long search (best plan kept), solve, look a student up, fix a course to its
// block and solve again around it, download the workbook and the project file and compare
// them with the CLI, open the project file again; then the exam timetable of that plan
// (settings, a fixed exam, solving, a hand move onto a clash, the workbook = CLI, each
// student's slip = CLI and printed whole, the project file); what one change would buy after cutting a course to one section, and the
// change taken; after 수강 정정 (a registration read again), a plan that keeps the earlier
// one, what moved = CLI, the other plan and back, the workbook = CLI; one 과학실 for the
// science courses (bound, plan = CLI check, workbook = CLI) and one more 과학실 taken from
// the what-if table. Zero network requests and zero console errors throughout.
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
// A page of slips (개인별 시험 안내) opened in the browser: every slip whole (nothing cut
// off), each page printed on one A4 page, no request leaving the file, and with a room for
// each period a room and seat in every cell with an exam or 자습 (none without a seating).
async function slipsPrint(file, seated) {
  const sp = await browser.newPage();
  const out = [];
  sp.on('request', (r) => { if (!/^(file|blob|data):/.test(r.url())) out.push(r.url()); });
  await sp.goto('file://' + file);
  const r = await sp.evaluate(() => {
    const slips = [...document.querySelectorAll('.slip')];
    return {
      pages: document.querySelectorAll('.page').length,
      slips: slips.length,
      cut: slips.filter((s) => s.scrollHeight > s.clientHeight + 1 || s.scrollWidth > s.clientWidth + 1).length,
      at: document.querySelectorAll('.slip td .at').length,
      cells: [...document.querySelectorAll('.slip td')].filter((td) => td.querySelector('.ex, .st')).length,
    };
  });
  const pdf = await sp.pdf({ preferCSSPageSize: true });
  const printed = (pdf.toString('latin1').match(/\/Type\s*\/Page[^s]/g) || []).length;
  await sp.close();
  const name = path.basename(file);
  if (!r.slips || r.cut) fail(`${name}: ${r.cut} of ${r.slips} slips cut off`);
  if (printed !== r.pages) fail(`${name}: ${r.pages} pages of slips print on ${printed}`);
  if (r.at !== (seated ? r.cells : 0)) fail(`${name}: a room and seat in ${r.at} of ${r.cells} cells (seated: ${seated})`);
  if (out.length) fail(`${name}: requests ${out.join(', ')}`);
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

  // a registration file over it, its courses under 선택군 labels in a row of their own
  // (과학 택1~2 over 물리학..지구과학): the students change, the settings stay, the groups
  // and who picked other than 택1~2 are told
  const csv = await page.evaluate(() => window.__blockplan.exampleCsv());
  const lines = csv.trim().split('\r\n');
  const fewer = path.join(tmp, '수강신청 정정.csv');
  const over = ',,,,과학 (택1~2),,,,사회,,,,,,수학·정보,,,,외국어,';
  fs.writeFileSync(fewer, [over, ...lines.slice(0, 181)].join('\r\n'));
  await page.setInputFiles('#reg-file', fewer);
  await boundSays(/학생 180명/);
  p = await S();
  if (!(p.blocks.every((b) => b.rooms === 8) && p.rules.length === 1 && p.teachers.length === 2 && p.title.startsWith('예시'))) fail(`${tag}: settings not kept over a new registration`);
  const regNotes = await page.textContent('#reg-notes');
  const cliReg = cli('import', fewer);
  const offWords = cliReg.split('\n').find((l) => l.startsWith("참고: 선택군 '과학 (택1~2)'"))?.slice(4);
  if (!regNotes.includes('머리글 1~2번째 줄') || !regNotes.includes('선택군 4개: 과학 (택1~2) 물리학·화학·생명과학·지구과학 / 사회 ') || !offWords || !regNotes.includes(offWords)) fail(`${tag}: the 선택군 of the registration file: ${regNotes} (CLI: ${offWords})`);
  let groupWords = '';
  // 선택군대로 블록 정하기, on a page of its own (this one keeps its four blocks): the blocks
  // and each course's blocks of the CLI's import --by-groups, and the words name them
  {
    const gp = await browser.newPage({ viewport: { width: 1300, height: 900 } });
    if (inflater) await gp.addInitScript(() => { delete window.DecompressionStream; });
    gp.on('pageerror', (e) => errors.push(String(e)));
    await gp.goto('file://' + path.resolve(dist, edition));
    await gp.setInputFiles('#reg-file', fewer);
    await gp.waitForFunction(() => /학생 180명/.test(document.getElementById('bound-box').textContent), null, { timeout: 20000 });
    if (await gp.isHidden('#by-groups')) fail(`${tag}: no 선택군대로 블록 정하기 button`);
    await gp.click('#by-groups');
    await gp.waitForFunction(() => /블록을 선택군대로 정했어요\(4개에서 \d+개로\)/.test(document.getElementById('groups-status').textContent), null, { timeout: 20000 });
    await gp.waitForFunction(() => /블록 \d+개/.test(document.getElementById('bound-box').textContent), null, { timeout: 20000 });
    const got = await gp.evaluate(() => {
      const p = window.__blockplan.S.project;
      return JSON.stringify([p.blocks.map((b) => b.id), p.courses.map((c) => [c.id, c.blocks || null])]);
    });
    const out = path.join(tmp, '선택군대로.json');
    const said = cli('import', fewer, '--by-groups', '-o', out);
    const q = JSON.parse(fs.readFileSync(out, 'utf8'));
    const want = JSON.stringify([q.blocks.map((b) => (typeof b === 'string' ? b : b.id)), q.courses.map((c) => [c.id, c.blocks || null])]);
    if (got !== want) fail(`${tag}: blocks by 선택군 ${got}, the CLI ${want}`);
    const words = await gp.textContent('#groups-status');
    const lines = said.split('\n').filter((l) => / \(블록 .*\)$/.test(l));
    if (lines.length < 4 || !lines.every((l) => words.includes(l.match(/\(블록 (.*)\)$/)[1].replaceAll(', ', '·')))) fail(`${tag}: 선택군 words ${words} (CLI: ${lines.join(' / ')})`);
    if (!/과학-1/.test(await gp.textContent('#blocks-t')) || !/블록 \d+개/.test(await gp.textContent('#bound-box'))) fail(`${tag}: blocks by 선택군 not shown`);
    // and back: the blocks before, every course in any of them
    const before = JSON.stringify([['A', 'B', 'C', 'D'], q.courses.map((c) => [c.id, null])]);
    await gp.click('#groups-undo');
    await gp.waitForFunction(() => /블록 4개/.test(document.getElementById('bound-box').textContent), null, { timeout: 20000 });
    const back = await gp.evaluate(() => {
      const p = window.__blockplan.S.project;
      return JSON.stringify([p.blocks.map((b) => b.id), p.courses.map((c) => [c.id, c.blocks || null])]);
    });
    if (back !== before || !/되돌렸어요/.test(await gp.textContent('#groups-status'))) fail(`${tag}: 선택군 blocks undone to ${back}`);
    groupWords = `, blocks by 선택군 (${JSON.parse(got)[0].length} blocks = CLI import --by-groups) and back`;
    await gp.close();
  }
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

  let keptWords = '';
  // 수강 정정, on a page of its own: the project file, then the registration with 6 students
  // gone, 6 new (class 9) and 4 with a choice changed; the box to keep the earlier plan shows,
  // ticked, and solving keeps it: what moved = the CLI's check --keep of the page's project
  // file, the other of the two plans one click away and back, and the workbook with the sheet
  // of the moved choices = the CLI's bytes; forgetting the earlier plan takes the box away
  {
    const kp = await browser.newPage({ acceptDownloads: true, viewport: { width: 1300, height: 900 } });
    if (inflater) await kp.addInitScript(() => { delete window.DecompressionStream; });
    kp.on('request', (r) => { if (!/^(file|blob|data):/.test(r.url())) external.push(r.url()); });
    kp.on('console', (m) => { if (m.type() === 'error') errors.push(m.text()); });
    kp.on('pageerror', (e) => errors.push(String(e)));
    await kp.goto('file://' + path.resolve(dist, edition));
    await kp.setInputFiles('#open', pr.path);
    await kp.waitForFunction(() => !document.getElementById('result').hidden && window.__blockplan.S.result?.check, null, { timeout: 30000 });
    if (!(await kp.isHidden('#keep-box'))) fail(`${tag}: the box to keep an earlier plan shows before the registration was read again`);
    const [first, ...body] = lines;
    const stay = body.slice(6);
    for (let i = 0; i < 4; i++) {
      const r = stay[10 + i * 30].split(',');
      const on = r.findIndex((x, j) => j >= 4 && x === 'O'), off = r.findIndex((x, j) => j >= 4 && x === '');
      [r[on], r[off]] = ['', 'O'];
      stay[10 + i * 30] = r.join(',');
    }
    const come = body.slice(100, 106).map((l, i) => { const r = l.split(','); [r[1], r[2], r[3]] = ['9', String(i + 1), `새학생${i + 1}`]; return r.join(','); });
    const changed = path.join(tmp, `${tag}-수강신청 정정 뒤.csv`);
    fs.writeFileSync(changed, [first, ...stay, ...come].join('\r\n') + '\r\n');
    await kp.setInputFiles('#reg-file', changed);
    await kp.waitForFunction(() => /학생 192명/.test(document.getElementById('bound-box').textContent) && !document.getElementById('keep-box').hidden, null, { timeout: 20000 });
    if (!(await kp.isChecked('#keep')) || !(await kp.textContent('#keep-hint')).includes('학생 186명')) fail(`${tag}: keep box "${await kp.textContent('#keep-hint')}"`);
    await kp.selectOption('#seconds', '10');
    await kp.click('#solve');
    await solved(kp);
    const R = await kp.evaluate(() => { const R = window.__blockplan.S.result; return { keep: R.keep, other: R.other ? R.other.cost : null, left: R.check.dropped.length }; });
    if (!R.keep || (await kp.isHidden('#kept-box'))) fail(`${tag}: no 앞 편성 comparison after solving keeping it`);
    else {
      const moved = R.keep.changes.filter((c) => c.fate !== 'placed').length;
      const title = await kp.textContent('#kept-title');
      if (moved !== R.keep.moved || !(moved ? title.includes(`옮긴 선택 ${moved.toLocaleString('ko-KR')}개`) : title.includes('옮긴 학생이 없어요'))) fail(`${tag}: "${title}" for ${moved} moved`);
      if ((await kp.locator('#kept-t tbody tr').count()) !== Math.min(moved, 500) || (await kp.locator('#kept-new-t tbody tr').count()) !== Math.min(R.keep.placed, 500)) fail(`${tag}: the tables of moved and new choices`);
      // the earlier choices are those of the 186 who stay, but the 4 changed and those the
      // earlier plan left out; each is in the same section, another or left out
      const k = R.keep;
      if (k.earlier > 186 * 4 - 4 || k.earlier < 186 * 4 - 4 - left || k.same + k.section + k.block + k.left !== k.earlier) fail(`${tag}: earlier choices ${JSON.stringify(k).slice(0, 200)}`);
      const pk = await download(kp, '#get-project', `${tag}-정정.json`);
      const { app: _a, version: _v, plan: plan2, exam: _e, earlier, ...project2 } = JSON.parse(fs.readFileSync(pk.path, 'utf8'));
      const [pf, lf, ef] = ['project', 'plan', 'earlier'].map((n) => path.join(tmp, `${tag}-정정-${n}.json`));
      fs.writeFileSync(pf, JSON.stringify(project2));
      fs.writeFileSync(lf, JSON.stringify(plan2));
      fs.writeFileSync(ef, JSON.stringify(earlier));
      const nk = JSON.parse(cli('check', pf, lf, '--keep', ef, '--json'));
      if (JSON.stringify(nk.keep) !== JSON.stringify(R.keep) || nk.dropped.length !== R.left) fail(`${tag}: the page's comparison is not the CLI's check --keep`);
      if (R.other !== null) {
        const words = await kp.textContent('#kept-other-words');
        if (!words.includes(`조정을 ${R.other.toLocaleString('ko-KR')}개`)) fail(`${tag}: the other plan "${words}"`);
        await kp.click('#kept-switch');
        await kp.waitForFunction(() => window.__blockplan.S.result?.status === 'other' && window.__blockplan.S.result.check, null, { timeout: 30000 });
        if ((await kp.locator('#dropped-t tbody tr').count()) !== R.other) fail(`${tag}: the other plan does not leave out ${R.other}`);
        if ((await kp.textContent('#kept-switch')) !== '처음 보여 준 편성으로 돌아가기') fail(`${tag}: no way back from the other plan`);
        await kp.click('#kept-switch');
        await kp.waitForFunction(() => window.__blockplan.S.result?.status !== 'other', null, { timeout: 30000 });
        if ((await kp.locator('#dropped-t tbody tr').count()) !== R.left) fail(`${tag}: back from the other plan, another number left out`);
      } else if (!(await kp.isHidden('#kept-other'))) fail(`${tag}: words of another plan without one`);
      if ((await kp.textContent('#get-xlsx')) !== '엑셀로 받기 (7개 시트)') fail(`${tag}: workbook button "${await kp.textContent('#get-xlsx')}"`);
      const kx = await download(kp, '#get-xlsx', `${tag}-정정.xlsx`);
      const kxp = path.join(tmp, `${tag}-정정-xlsxplan.json`), kcx = path.join(tmp, `${tag}-정정-cli.xlsx`);
      fs.writeFileSync(kxp, JSON.stringify(await kp.evaluate(() => window.__blockplan.xlsxPlan())));
      cli('xlsx', pf, kxp, '--keep', ef, '-o', kcx);
      if (!fs.readFileSync(kx.path).equals(fs.readFileSync(kcx))) fail(`${tag}: the workbook after 수강 정정 differs from the CLI's`);
      await kp.click('#keep-forget');
      await kp.waitForFunction(() => document.getElementById('keep-box').hidden && document.getElementById('kept-box').hidden, null, { timeout: 20000 });
      keptWords = `; after 수강 정정 ${k.moved} of ${k.earlier} earlier choices moved (${R.left} left out${R.other === null ? '' : `, or ${R.other} in the other plan and back`}) = CLI check --keep, .xlsx with 바뀐 학생 = CLI bytes, forgotten`;
    }
    await kp.close();
  }

  // the exam timetable of that plan: the first exam day, two exams everyone sits, a course
  // without one, an exam fixed to a period; solved, solved again from the timetable on
  // screen, an exam moved by hand onto a clash and solved away; the workbook and the check
  // = the CLI; the project file keeps the exam settings and the timetable
  const exSays = (re) => page.waitForFunction((src) => new RegExp(src).test(document.getElementById('ex-bound').textContent), re.source, { timeout: 20000 });
  const exSolve = async (sel) => {
    await page.evaluate(() => { document.getElementById('ex-tech').textContent = ''; });
    await page.click(sel);
    await page.waitForFunction(() => document.getElementById('ex-stop').hidden && !document.getElementById('ex-result').hidden && document.getElementById('ex-tech').textContent.includes('초 동안'), null, { timeout: 60000 });
  };
  const X = (f) => page.evaluate(f);
  await page.waitForFunction(() => /블록 편성의 반 배정대로/.test(document.getElementById('ex-source').textContent), null, { timeout: 20000 });
  await page.fill('#ex-start', '2027-07-06');
  await page.dispatchEvent('#ex-start', 'change');
  // five days, named over the weekend: the automatic count follows the largest set of exams
  // that share students, which the plan's left-out choices (a timed search) can make 12
  // (four days, too few for two a day) as well as 13
  await page.fill('#ex-days', '5');
  await page.dispatchEvent('#ex-days', 'change');
  await page.fill('#ex-common', '문학, 영어Ⅰ');
  await page.dispatchEvent('#ex-common', 'change');
  await exSays(/시험 18과목/);
  await page.uncheck('#ex-courses input[aria-label="정보 지필고사 있음"]');
  await exSays(/시험 17과목/);
  await page.selectOption('#ex-courses select[aria-label="문학 시험 날"]', '0');
  await page.selectOption('#ex-courses select[aria-label="문학 시험 교시"]', '1');
  await page.waitForFunction(() => { const e = window.__blockplan.X.model?.exams.find((x) => x.id === '문학'); return e && e.day === '7/6(화)' && e.period === 1; });
  await page.selectOption('#ex-seconds', '5');
  await exSolve('#ex-solve');
  let exHead = await page.textContent('#ex-headline');
  if (!/모든 학생이 하루 2과목 이하로/.test(exHead)) fail(`${tag}: exam headline "${exHead}"`);
  const lit = await X(() => window.__blockplan.X.result.timetable.find((x) => x.exam === '문학'));
  if (!(lit && lit.day === '7/6(화)' && lit.period === 1)) fail(`${tag}: 문학 not in 7/6(화) 1교시: ${JSON.stringify(lit)}`);
  if (!(await page.locator('#ex-grid .sec.pinned', { hasText: '문학' }).count())) fail(`${tag}: 문학 not shown as fixed`);
  if (await page.locator('#ex-grid .sec', { hasText: '정보' }).count()) fail(`${tag}: 정보 has an exam`);
  const days = await page.locator('#ex-grid thead th').allTextContents();
  if (!(days[1].startsWith('7/6(화)') && days.some((d) => d.startsWith('7/12(월)')))) fail(`${tag}: exam days ${days.join(' | ')}`);
  await page.fill('#ex-find', '20305');
  const mine = await X(() => window.__blockplan.X.model.students.find((x) => x.id === '20305').exams.length);
  const exFound = await page.textContent('#ex-find-out');
  if ((exFound.match(/교시/g) || []).length !== mine || (await page.locator('#ex-grid .sec.lit').count()) !== mine) fail(`${tag}: exam lookup shows "${exFound}" for ${mine} exams`);
  await page.fill('#ex-find', '');
  await exSolve('#ex-resolve');
  if (!(await page.textContent('#ex-facts')).includes('앞의 시간표(넘겨 보는 시험 0개)에서 출발')) fail(`${tag}: the second exam search did not start from the timetable on screen`);
  const other = page.locator('#ex-grid .sec:not(.pinned)').first();
  const moved = await other.getAttribute('data-exam');
  await other.click();
  await page.selectOption('#menu select', '7/6(화)\u00001');
  await page.locator('#menu button', { hasText: '옮기기' }).click();
  await page.waitForFunction(() => /꼭 지킬 조건을/.test(document.getElementById('ex-headline').textContent));
  if (!/같은 시간에 두 시험/.test(await page.textContent('#ex-problems')) || (await page.locator('#ex-grid .sec.bad').count()) < 2) fail(`${tag}: moving ${moved} onto 문학 shows no clash`);
  await exSolve('#ex-resolve');
  exHead = await page.textContent('#ex-headline');
  if (/꼭 지킬/.test(exHead)) fail(`${tag}: solving again left "${exHead}"`);
  const examFile = path.join(tmp, `${tag}-exam.json`), ttFile = path.join(tmp, `${tag}-tt.json`);
  fs.writeFileSync(examFile, await X(() => JSON.stringify(window.__blockplan.X.model)));
  fs.writeFileSync(ttFile, await X(() => { const B = window.__blockplan; return JSON.stringify({ exams: B.X.result.timetable, title: B.X.model.title, notes: B.examNotes() }); }));
  const exX = await download(page, '#ex-xlsx', `${tag}-exam.xlsx`);
  const cliExX = path.join(tmp, `${tag}-cli-exam.xlsx`);
  cli('exam-xlsx', examFile, ttFile, '-o', cliExX);
  if (!fs.readFileSync(exX.path).equals(fs.readFileSync(cliExX))) fail(`${tag}: exam workbook bytes differ from the CLI`);
  // the workbook for the proctor app: the dates of the school days from the first exam day
  const prX = await download(page, '#ex-proctor', `${tag}-proctor.xlsx`);
  const cliPrX = path.join(tmp, `${tag}-cli-proctor.xlsx`);
  cli('exam-proctor', examFile, ttFile, '--first-day', '2027-07-06', '-o', cliPrX);
  if (!fs.readFileSync(prX.path).equals(fs.readFileSync(cliPrX))) fail(`${tag}: proctoring workbook bytes differ from the CLI`);
  if (!/감독 배정 양식\.xlsx$/.test(prX.suggested)) fail(`${tag}: proctoring workbook named ${prX.suggested}`);
  if (!/'시험 감독 배정' 화면에 놓고/.test(await page.textContent('#ex-get-status'))) fail(`${tag}: no word on where the proctoring workbook goes`);
  // each student's slip to print (개인별 시험 안내) = the CLI's bytes: a slip for each
  // student with an exam, the 8 classes each from a new page, every page printed on one
  const slH = await download(page, '#ex-slips', `${tag}-slips.html`);
  const cliSl = path.join(tmp, `${tag}-cli-slips.html`);
  cli('exam-slips', examFile, ttFile, '-o', cliSl);
  if (!fs.readFileSync(slH.path).equals(fs.readFileSync(cliSl))) fail(`${tag}: the slips differ from the CLI`);
  if (!/개인별 시험 안내\.html$/.test(slH.suggested)) fail(`${tag}: the slips are named ${slH.suggested}`);
  const slSaid = (await page.textContent('#ex-get-status')).match(/학생 (\d+)명, 8개 반, (\d+)장\)/);
  if (!slSaid) fail(`${tag}: the word on the slips: ${await page.textContent('#ex-get-status')}`);
  if (!inflater) await slipsPrint(slH.path, false);
  // ... and where it goes: the proctor page reads it with a teacher list (36, eight of them
  // homeroom teachers of 2-1..2-8) and assigns; with a seating, its rooms period by period
  const ids = await X(() => window.__blockplan.X.model.exams.map((e) => e.id));
  const staff = path.join(tmp, `${tag}-교사.tsv`);
  {
    const rows = ['이름\t과목\t담임'];
    for (let i = 0; i < 36; i++) rows.push(`교사${i + 1}\t${i < ids.length ? ids[i] : ['수학', '체육', '음악', '미술'][i % 4]}\t${i >= 28 ? `2-${i - 27}` : ''}`);
    fs.writeFileSync(staff, rows.join('\n') + '\n');
  }
  const proctorAssigns = async (file, seated) => {
    const proctorPage = path.resolve(dist, '..', '..', 'proctor', 'dist', 'proctor.html');
    const pp = await browser.newPage({ acceptDownloads: true, viewport: { width: 1300, height: 900 } });
    pp.on('request', (r) => { if (!/^(file|blob|data):/.test(r.url())) external.push(r.url()); });
    pp.on('console', (m) => { if (m.type() === 'error') errors.push(m.text()); });
    pp.on('pageerror', (e) => errors.push(String(e)));
    await pp.goto('file://' + proctorPage);
    await pp.setInputFiles('#in', [file, staff]);
    await pp.waitForFunction(() => /36명/.test(document.getElementById('sum-teachers').textContent) && /, /.test(document.getElementById('exam-table').textContent), null, { timeout: 30000 });
    const sumExams = await pp.textContent('#sum-exams');
    if (!sumExams.includes(`시험 ${ids.length}개`) || !sumExams.includes('2학년')) fail(`${tag}: the proctor page read ${sumExams}`);
    if (seated) {
      if (!/고사실 사용대로/.test(await pp.textContent('#room-rows'))) fail(`${tag}: the proctor page did not read the rooms period by period: ${await pp.textContent('#sum-rooms')}`);
      if (!/학생이 있는 고사실/.test(await pp.textContent('#r-homeroom-text'))) fail(`${tag}: the proctor page keeps the homeroom rule by room: ${await pp.textContent('#r-homeroom-text')}`);
    }
    await pp.click('#go');
    await pp.waitForFunction(() => !document.querySelector('#out').hidden && /규칙을 모두 지키고/.test(document.getElementById('headline').textContent), null, { timeout: 60000 })
      .catch(async () => fail(`${tag}: the proctor page did not assign${seated ? ' by the seating' : ''}: ${await pp.textContent('#headline')}`));
    await pp.close();
  };
  if (!inflater) await proctorAssigns(prX.path, false);
  // exam rooms (고사실 배정) of that timetable, a room for each period in the students'
  // classrooms: the seating file checks with the CLI to the same proctors, the workbook by
  // exam room = the CLI's bytes from that file, the settings go in the project file, and a
  // changed setting marks the seating stale
  await page.waitForFunction(() => !document.getElementById('seat-card').hidden);
  await page.selectOption('#sr-mode', 'move');
  await page.selectOption('#sr-seconds', '5');
  await page.click('#sr-solve');
  await page.waitForFunction(() => document.getElementById('sr-stop').hidden && !document.getElementById('sr-result').hidden, null, { timeout: 60000 })
    .catch(async () => fail(`${tag}: no seating: ${await page.textContent('#sr-status')}`));
  const seat = await X(() => window.__blockplan.Y.result?.meta);
  const seatCost = seat?.result?.report.cost;
  if (!seat?.result?.report.ok || seat.mode !== 'move') fail(`${tag}: the seating ${JSON.stringify(seat?.result?.report)}`);
  if (!(await page.textContent('#sr-headline')).includes(`감독 ${seatCost}회`)) fail(`${tag}: seating headline "${await page.textContent('#sr-headline')}"`);
  const periodsUsed = await X(() => window.__blockplan.X.result.check.grid.filter((g) => g.exams.length).length);
  if ((await page.locator('#sr-periods tbody tr').count()) !== periodsUsed) fail(`${tag}: the seating table has another number of periods than ${periodsUsed}`);
  const seatJ = await download(page, '#sr-json', `${tag}-seat.json`);
  const sc = JSON.parse(cli('exam-rooms-check', examFile, ttFile, seatJ.path, '--json'));
  if (!sc.ok || sc.result.report.cost !== seatCost) fail(`${tag}: the CLI check of the seating: ${JSON.stringify(sc.result?.report)} against ${seatCost}`);
  const srX = await download(page, '#sr-xlsx', `${tag}-seat.xlsx`);
  const cliSrX = path.join(tmp, `${tag}-cli-seat.xlsx`);
  cli('exam-xlsx', examFile, ttFile, '--seating', seatJ.path, '-o', cliSrX);
  if (!fs.readFileSync(srX.path).equals(fs.readFileSync(cliSrX))) fail(`${tag}: the workbook by exam room differs from the CLI`);
  if (!/고사실 배정\.xlsx$/.test(srX.suggested)) fail(`${tag}: the workbook by exam room is named ${srX.suggested}`);
  // the proctoring workbook of the seating = the CLI's from the seating file, read and assigned
  const spX = await download(page, '#sr-proctor', `${tag}-seat-proctor.xlsx`);
  const cliSpX = path.join(tmp, `${tag}-cli-seat-proctor.xlsx`);
  cli('exam-proctor', examFile, ttFile, '--seating', seatJ.path, '--first-day', '2027-07-06', '-o', cliSpX);
  if (!fs.readFileSync(spX.path).equals(fs.readFileSync(cliSpX))) fail(`${tag}: the proctoring workbook of the seating differs from the CLI`);
  if (!/감독 배정 양식 \(고사실 배정\)\.xlsx$/.test(spX.suggested)) fail(`${tag}: the proctoring workbook of the seating is named ${spX.suggested}`);
  if (!/교시마다 \d+번 쓰임/.test(await page.textContent('#sr-get-status'))) fail(`${tag}: no word on the rooms of the seating: ${await page.textContent('#sr-get-status')}`);
  if (!inflater) await proctorAssigns(spX.path, true);
  // the seat charts to print, 5 columns of desks (which leaves the seating as it is) = the
  // CLI's bytes from the seating file: a page a room and period, each printed on one page,
  // seat 1 at the front of the first column and the seats down each column
  await page.fill('#sr-columns', '5');
  await page.dispatchEvent('#sr-columns', 'change');
  if (await page.isDisabled('#sr-seatmap') || /다시 배정해 주세요/.test(await page.textContent('#sr-headline'))) fail(`${tag}: the columns of the seat charts marked the seating stale`);
  const smH = await download(page, '#sr-seatmap', `${tag}-seatmap.html`);
  const cliSm = path.join(tmp, `${tag}-cli-seatmap.html`);
  cli('exam-seatmap', examFile, ttFile, '--seating', seatJ.path, '--columns', '5', '-o', cliSm);
  if (!fs.readFileSync(smH.path).equals(fs.readFileSync(cliSm))) fail(`${tag}: the seat charts differ from the CLI`);
  if (!/좌석 배치도\.html$/.test(smH.suggested)) fail(`${tag}: the seat charts are named ${smH.suggested}`);
  const roomPeriods = seat.result.rooms.reduce((a, r) => a + r.uses.length, 0);
  if (!(await page.textContent('#sr-get-status')).includes(`모두 ${roomPeriods}장`)) fail(`${tag}: the word on the seat charts: ${await page.textContent('#sr-get-status')} (${roomPeriods} room periods)`);
  if (!inflater) {
    const sp = await browser.newPage();
    sp.on('request', (r) => { if (!/^(file|blob|data):/.test(r.url())) external.push(r.url()); });
    await sp.goto('file://' + smH.path);
    const charts = await sp.locator('section.page').count();
    const firstRow = await sp.$$eval('section.page:first-of-type table.desks tr:first-child .no', (els) => els.map((e) => +e.textContent));
    const rows = await sp.locator('section.page:first-of-type table.desks tr').count();
    const pdf = await sp.pdf({ preferCSSPageSize: true });
    const printed = (pdf.toString('latin1').match(/\/Type\s*\/Page[^s]/g) || []).length;
    if (charts !== roomPeriods || printed !== charts) fail(`${tag}: the seat charts have ${charts} pages and print on ${printed} (${roomPeriods} room periods)`);
    if (firstRow.length !== 5 || firstRow.some((n, c) => n !== c * rows + 1)) fail(`${tag}: the first row of desks reads ${firstRow} (${rows} rows)`);
    await sp.close();
  }
  // the slips with the room and seat of each period = the CLI's bytes from the seating file
  const slS = await download(page, '#sr-slips', `${tag}-seat-slips.html`);
  const cliSlS = path.join(tmp, `${tag}-cli-seat-slips.html`);
  cli('exam-slips', examFile, ttFile, '--seating', seatJ.path, '-o', cliSlS);
  if (!fs.readFileSync(slS.path).equals(fs.readFileSync(cliSlS))) fail(`${tag}: the slips of the seating differ from the CLI`);
  const slSeat = (await page.textContent('#sr-get-status')).match(/학생 (\d+)명, 8개 반, (\d+)장\)/);
  if (!slSeat || slSeat[1] !== slSaid?.[1]) fail(`${tag}: the word on the slips of the seating: ${await page.textContent('#sr-get-status')}`);
  if (!inflater) await slipsPrint(slS.path, true);
  await page.uncheck('#sr-study');
  await page.waitForFunction(() => /다시 배정해 주세요/.test(document.getElementById('sr-headline').textContent) && document.getElementById('sr-xlsx').disabled && document.getElementById('sr-proctor').disabled && document.getElementById('sr-slips').disabled);
  await page.check('#sr-study');
  await page.waitForFunction(() => !/다시 배정해 주세요/.test(document.getElementById('sr-headline').textContent));
  const exCheck = JSON.parse(cli('exam-check', examFile, ttFile, '--json'));
  const exHeavy = await X(() => window.__blockplan.X.result.check.report.heavy_days);
  if (!exCheck.report.feasible || exCheck.report.heavy_days !== exHeavy) fail(`${tag}: the CLI check of the exam timetable: ${JSON.stringify(exCheck.report)}`);
  const withExam = await X(() => window.__blockplan.projectText());
  if (!JSON.parse(withExam).exam?.timetable?.length) fail(`${tag}: the project file has no exam timetable`);
  if (JSON.parse(withExam).exam?.seat?.mode !== 'move' || JSON.parse(withExam).exam.seat.columns !== 5) fail(`${tag}: the project file has no seating settings`);
  const pr2 = await download(page, '#ex-project', `${tag}-with-exam.json`);
  await page.setInputFiles('#open', pr2.path);
  await page.waitForFunction(() => /with-exam\.json/.test(document.getElementById('file-status').textContent) && !document.getElementById('ex-result').hidden && /편성 파일에서 연 시간표/.test(document.getElementById('ex-words').textContent), null, { timeout: 20000 });
  if ((await X(() => window.__blockplan.projectText())) !== withExam) fail(`${tag}: the project file does not reopen to the same exam settings and timetable`);
  if (/꼭 지킬/.test(await page.textContent('#ex-headline'))) fail(`${tag}: the reopened exam timetable breaks a rule`);

  // the whole school (first edition): 1학년 from its list of students (학년·반·번호, a column
  // that is no course), every student sitting the six common exams typed for it, and 3학년
  // from a project file (this one with 학번 3xxxx, its own common exams and the course
  // without one); one timetable for the three, 문학 still fixed for 2학년 under its new name,
  // the grades kept in the project file; the exam rooms of the whole school, its proctoring
  // workbook = the CLI's from the page's week, assigned by the proctor page with 64
  // teachers; taking the grades away again gives 문학 its name and its pin back
  let schoolWords = '';
  if (!inflater) {
    const roster = path.join(tmp, '1학년 명단.csv');
    fs.writeFileSync(roster, ['학년,반,번호,이름,생년월일', ...Array.from({ length: 192 }, (_, i) => `1,${Math.floor(i / 24) + 1},${(i % 24) + 1},일학년${i + 1},2010-01-01`)].join('\n') + '\n');
    const thirdFile = path.join(tmp, '3학년 편성 파일.json');
    fs.writeFileSync(thirdFile, withExam.replace(/"2(\d{4})"/g, '"3$1"'));
    const COMMON1 = ['공통국어1', '공통수학1', '공통영어1', '한국사1', '통합사회1', '통합과학1'];
    const gradeSays = (re) => page.waitForFunction((src) => new RegExp(src).test(document.getElementById('ex-grade-status').textContent), re.source, { timeout: 20000 });
    await page.setInputFiles('#ex-roster-file', roster);
    await gradeSays(/1학년 학생 192명을 더했어요/);
    const c1 = '#ex-grades input[aria-label="1학년 모두 보는 시험"]';
    await page.fill(c1, COMMON1.join(', '));
    await page.dispatchEvent(c1, 'change');
    await exSays(/학생 384명/);
    await page.setInputFiles('#ex-grade-file', thirdFile);
    await gradeSays(/3학년 학생 192명을 더했어요\(편성 파일의 반 배정대로\)/);
    await exSays(/학생 576명/);
    if (!/학년마다 따로 봐요/.test(await page.textContent('#ex-bound'))) fail(`${tag}: no word on the exams each grade sits apart`);
    if ((await page.locator('#ex-courses tr.grade-row').count()) !== 3) fail(`${tag}: the exam table is not by grade`);
    if (!/학교 전체\(학생 576명\)/.test(await page.textContent('#ex-source'))) fail(`${tag}: ex-source "${await page.textContent('#ex-source')}"`);
    await exSolve('#ex-solve');
    if (/꼭 지킬/.test(await page.textContent('#ex-headline'))) fail(`${tag}: the school's timetable breaks a rule: ${await page.textContent('#ex-headline')}`);
    const sm = await X(() => window.__blockplan.X.model);
    // the school's week is titled after its grades, not after 2학년's project
    if (sm.title !== '1·2·3학년 고사' || (await page.getAttribute('#ex-title', 'placeholder')) !== '1·2·3학년 고사') fail(`${tag}: the school's week is titled "${sm.title}"`);
    const sits = (id) => sm.students.find((x) => x.id === id).exams;
    if (sits('10101').join() !== COMMON1.join()) fail(`${tag}: 10101 sits ${sits('10101')}`);
    if (!sits('20305').includes('문학(2학년)') || !sits('30305').includes('문학(3학년)') || sits('30305').some((e) => /정보|2학년/.test(e))) fail(`${tag}: 20305 sits ${sits('20305')}, 30305 sits ${sits('30305')}`);
    const lit2 = await X(() => window.__blockplan.X.result.timetable.find((x) => x.exam === '문학(2학년)'));
    if (!(lit2 && lit2.day === '7/6(화)' && lit2.period === 1)) fail(`${tag}: 문학(2학년) not fixed in 7/6(화) 1교시: ${JSON.stringify(lit2)}`);
    const schoolText = await X(() => window.__blockplan.projectText());
    const sp = await download(page, '#ex-project', `${tag}-school.json`);
    await page.setInputFiles('#open', sp.path);
    await page.waitForFunction(() => /school\.json/.test(document.getElementById('file-status').textContent) && !document.getElementById('ex-result').hidden, null, { timeout: 20000 });
    await exSays(/학생 576명/);
    if ((await X(() => window.__blockplan.projectText())) !== schoolText) fail(`${tag}: the project file does not reopen to the same grades`);
    const schoolExam = path.join(tmp, `${tag}-school-exam.json`), schoolTt = path.join(tmp, `${tag}-school-tt.json`);
    fs.writeFileSync(schoolExam, await X(() => JSON.stringify(window.__blockplan.X.model)));
    fs.writeFileSync(schoolTt, await X(() => { const B = window.__blockplan; return JSON.stringify({ exams: B.X.result.timetable, title: B.X.model.title, notes: B.examNotes() }); }));
    await page.waitForFunction(() => !document.getElementById('seat-card').hidden);
    await page.selectOption('#sr-seconds', '5');
    await page.click('#sr-solve');
    await page.waitForFunction(() => document.getElementById('sr-stop').hidden && !document.getElementById('sr-result').hidden && !/다시 배정해 주세요/.test(document.getElementById('sr-headline').textContent), null, { timeout: 60000 })
      .catch(async () => fail(`${tag}: no seating of the school: ${await page.textContent('#sr-status')}`));
    const schoolSeat = await X(() => window.__blockplan.Y.result?.meta);
    if (!schoolSeat?.result?.report.ok || schoolSeat.result.rooms.length !== 24) fail(`${tag}: the school's seating: ${JSON.stringify(schoolSeat?.result?.report)}, ${schoolSeat?.result?.rooms.length} rooms`);
    const ssJ = await download(page, '#sr-json', `${tag}-school-seat.json`);
    const ssc = JSON.parse(cli('exam-rooms-check', schoolExam, schoolTt, ssJ.path, '--json'));
    if (!ssc.ok || ssc.result.report.cost !== schoolSeat.result.report.cost) fail(`${tag}: the CLI check of the school's seating: ${JSON.stringify(ssc.result?.report)}`);
    const ssX = await download(page, '#sr-proctor', `${tag}-school-proctor.xlsx`);
    const cliSsX = path.join(tmp, `${tag}-cli-school-proctor.xlsx`);
    cli('exam-proctor', schoolExam, schoolTt, '--seating', ssJ.path, '--first-day', '2027-07-06', '-o', cliSsX);
    if (!fs.readFileSync(ssX.path).equals(fs.readFileSync(cliSsX))) fail(`${tag}: the school's proctoring workbook differs from the CLI`);
    {
      const subjects = [...new Set(sm.exams.map((e) => e.id.replace(/\(\d학년\)$/, '')))];
      const homerooms = [1, 2, 3].flatMap((g) => Array.from({ length: 8 }, (_, c) => `${g}-${c + 1}`));
      const rows = ['이름\t과목\t담임'];
      for (let i = 0; i < 64; i++) rows.push(`교사${i + 1}\t${subjects[i % subjects.length]}\t${homerooms[i] || ''}`);
      const staff64 = path.join(tmp, `${tag}-교사64.tsv`);
      fs.writeFileSync(staff64, rows.join('\n') + '\n');
      const pp = await browser.newPage({ viewport: { width: 1300, height: 900 } });
      pp.on('request', (r) => { if (!/^(file|blob|data):/.test(r.url())) external.push(r.url()); });
      pp.on('pageerror', (e) => errors.push(String(e)));
      await pp.goto('file://' + path.resolve(dist, '..', '..', 'proctor', 'dist', 'proctor.html'));
      await pp.setInputFiles('#in', [ssX.path, staff64]);
      await pp.waitForFunction(() => /64명/.test(document.getElementById('sum-teachers').textContent), null, { timeout: 30000 });
      const read = await pp.textContent('#sum-exams');
      if (!/1학년, 2학년, 3학년/.test(read) || !(await pp.textContent('#sum-rooms')).includes('고사실 24개')) fail(`${tag}: the proctor page read the school as ${read} | ${await pp.textContent('#sum-rooms')}`);
      await pp.click('#go');
      await pp.waitForFunction(() => !document.querySelector('#out').hidden && /규칙을 모두 지키고/.test(document.getElementById('headline').textContent), null, { timeout: 90000 })
        .catch(async () => fail(`${tag}: the proctor page did not assign the school: ${await pp.textContent('#headline')}`));
      await pp.close();
    }
    schoolWords = `; the whole school (1학년 from its list of students, 3학년 from a project file: 576 students, ${sm.exams.length} exams, ${schoolSeat?.result?.report.cost} proctors in 24 rooms, the proctoring workbook = CLI bytes, assigned by the proctor page)`;
    // the grades taken away: 문학 is this grade's own again, still fixed
    for (let i = 0; i < 2; i++) await page.locator('#ex-grades button', { hasText: '빼기' }).first().click();
    await exSays(/학생 192명/);
    const back = await X(() => [window.__blockplan.X.set.fixed['문학'], window.__blockplan.X.model.exams.find((e) => e.id === '문학')]);
    if (!back[0] || back[1]?.day !== '7/6(화)' || back[1]?.period !== 1) fail(`${tag}: 문학 after the grades went: ${JSON.stringify(back)}`);
  }

  // what one change would buy: one section for the most chosen course (확률과 통계, 91
  // takers) leaves out at least 61; the what-if table has one more section of it, which
  // helps; taking it puts "1~2" in the settings and its plan on screen, and the CLI checks
  // that plan against the project file to the same count
  const top = '확률과 통계';
  const secIn = `#courses-t input[aria-label="${top} 반 수"]`;
  await page.fill(secIn, '1');
  await page.dispatchEvent(secIn, 'change');
  await page.waitForFunction((c) => window.__blockplan.S.project.courses.find((x) => x.id === c).sections === 1, top);
  await page.selectOption('#seconds', '10');
  await page.evaluate(() => { document.getElementById('tech-text').textContent = ''; });
  await page.click('#solve');
  await solved(page);
  const cut = await page.locator('#dropped-t tbody tr').count();
  if (cut < 61) fail(`${tag}: one ${top} section leaves only ${cut} out`);
  if (await page.locator('#wi-box').isHidden()) fail(`${tag}: no what-if box with ${cut} left out`);
  await page.click('#wi-go');
  await page.waitForFunction(() => document.getElementById('wi-stop').hidden && window.__blockplan.whatIf()?.meta, null, { timeout: 60000 });
  const wi = await X(() => window.__blockplan.whatIf().meta);
  const more = wi.trials.find((t) => t.kind.startsWith('section') && t.edit.some((x) => x.course === top));
  if (!more || !(more.gain > 0)) fail(`${tag}: one more ${top} section does not help: ${JSON.stringify(wi.trials.map((t) => [t.words, t.cost, t.gain]))}`);
  else {
    if ((await page.locator('#wi-t tbody tr').count()) !== wi.trials.length + 1) fail(`${tag}: the what-if table has another number of rows than ${wi.trials.length} changes and the settings as they are`);
    if (!(await page.textContent('#wi-status')).startsWith('가장 많이 줄이는 것: ')) fail(`${tag}: what-if status "${await page.textContent('#wi-status')}"`);
    await page.locator('#wi-t tbody tr', { hasText: more.words }).locator('button').click();
    await page.waitForFunction(() => /바꿔 보기에서 고른 편성/.test(document.getElementById('status-words').textContent));
    const shown = await page.inputValue(secIn);
    if (shown !== '1~2') fail(`${tag}: ${top} sections show "${shown}" after taking one more`);
    const now = await page.locator('#dropped-t tbody tr').count();
    if (now !== more.cost) fail(`${tag}: ${now} left out after taking "${more.words}", its plan leaves out ${more.cost}`);
    const { app: _app, version: _version, plan: wiPlan, exam: _exam, ...wiProject } = JSON.parse(await X(() => window.__blockplan.projectText()));
    const wpf = path.join(tmp, `${tag}-whatif-project.json`), wlf = path.join(tmp, `${tag}-whatif-plan.json`);
    fs.writeFileSync(wpf, JSON.stringify(wiProject));
    fs.writeFileSync(wlf, JSON.stringify(wiPlan));
    const wc = JSON.parse(cli('check', wpf, wlf, '--json'));
    if (wc.report.hard || wc.dropped.length !== more.cost) fail(`${tag}: the CLI check of the taken plan: ${wc.report.hard} rules broken, ${wc.dropped.length} left out`);
    console.log(`blockplan e2e: ${tag}: what-if with one ${top} section (${cut} left out): ${wi.trials.length} changes, "${more.words}" ${wi.same.cost} → ${more.cost}, taken (settings and plan = CLI check)`);
  }

  // ... and with one teacher for it, who may teach one section: the change that helps brings
  // the teacher (one more section for 최교사, or one more teacher of it), taking it puts that
  // in the teacher box, and the CLI checks its plan against the project file
  {
    const box = await page.inputValue('#teachers');
    await page.fill('#teachers', (box.trim() ? box.trim() + '\n' : '') + `최교사\t${top}\t1`);
    await page.dispatchEvent('#teachers', 'change');
    await page.waitForFunction(() => window.__blockplan.S.project.teachers.some((t) => t.id === '최교사'));
    await page.click('#solve');
    await solved(page);
    const cut1 = await page.locator('#dropped-t tbody tr').count();
    await page.click('#wi-go');
    await page.waitForFunction(() => document.getElementById('wi-stop').hidden && window.__blockplan.whatIf()?.meta, null, { timeout: 60000 });
    const wi1 = await X(() => window.__blockplan.whatIf().meta);
    const tw = wi1.trials.find((t) => /load|teacher/.test(t.kind) && t.gain > 0 && t.edit.some((x) => x.teacher !== undefined));
    if (!tw) fail(`${tag}: with one ${top} teacher no change of teachers helps: ${JSON.stringify(wi1.trials.map((t) => [t.kind, t.words, t.cost, t.gain]))}`);
    else {
      await page.locator('#wi-t tbody tr', { hasText: tw.words }).locator('button').click();
      await page.waitForFunction(() => /바꿔 보기에서 고른 편성/.test(document.getElementById('status-words').textContent));
      const lines = (await page.inputValue('#teachers')).split('\n');
      const part = tw.edit.find((x) => x.teacher !== undefined);
      const want = [part.teacher, (part.set.courses || [top]).join(', '), String(part.set.max)].join('\t');
      if (!lines.includes(want)) fail(`${tag}: the teacher box after "${tw.words}": ${JSON.stringify(lines)}, no "${want}"`);
      const now = await page.locator('#dropped-t tbody tr').count();
      if (now !== tw.cost) fail(`${tag}: ${now} left out after taking "${tw.words}", its plan leaves out ${tw.cost}`);
      const { app: _a, version: _v, plan: tPlan, exam: _e, ...tProject } = JSON.parse(await X(() => window.__blockplan.projectText()));
      const tpf = path.join(tmp, `${tag}-teacher-project.json`), tlf = path.join(tmp, `${tag}-teacher-plan.json`);
      fs.writeFileSync(tpf, JSON.stringify(tProject));
      fs.writeFileSync(tlf, JSON.stringify(tPlan));
      const tc = JSON.parse(cli('check', tpf, tlf, '--json'));
      if (tc.report.hard || tc.dropped.length !== tw.cost) fail(`${tag}: the CLI check of the teacher change's plan: ${tc.report.hard} rules broken, ${tc.dropped.length} left out`);
      console.log(`blockplan e2e: ${tag}: what-if with one ${top} teacher of one section (${cut1} left out): "${tw.words}" ${wi1.same.cost} → ${tw.cost}, taken (teacher box "${want.replaceAll('\t', ' | ')}", settings and plan = CLI check)`);
    }
  }

  // 특별실, on a page of its own: one 과학실 for the four science courses and one 컴퓨터실
  // (a course the school lacks is told and its line left out); the bound names the 과학실,
  // the plan opens at most one science section a block and the CLI checks the page's project
  // file to the same count, the workbook = CLI bytes; what one change would buy has one more
  // 과학실, and taking it puts "과학실 2" in the box and its plan on screen (= CLI check)
  let labWords = '';
  {
    const lp = await browser.newPage({ acceptDownloads: true, viewport: { width: 1300, height: 900 } });
    if (inflater) await lp.addInitScript(() => { delete window.DecompressionStream; });
    lp.on('request', (r) => { if (!/^(file|blob|data):/.test(r.url())) external.push(r.url()); });
    lp.on('console', (m) => { if (m.type() === 'error') errors.push(m.text()); });
    lp.on('pageerror', (e) => errors.push(String(e)));
    await lp.goto('file://' + path.resolve(dist, edition));
    await lp.click('#example');
    await lp.waitForFunction(() => /학생 192명/.test(document.getElementById('bound-box').textContent), null, { timeout: 20000 });
    await lp.click('#more summary');
    const science = ['물리학', '화학', '생명과학', '지구과학'];
    await lp.fill('#labs', `과학실 1: ${science.join(', ')}\n컴퓨터실(1개): 정보, 없는과목`);
    await lp.dispatchEvent('#labs', 'change');
    if (!(await lp.textContent('#labs-status')).includes('컴퓨터실: 없는 과목 없는과목')) fail(`${tag}: a 특별실 line with a course the school lacks: "${await lp.textContent('#labs-status')}"`);
    await lp.fill('#labs', `과학실 1: ${science.join(', ')}\n컴퓨터실(1개): 정보`);
    await lp.dispatchEvent('#labs', 'change');
    const labStatus = await lp.textContent('#labs-status');
    if (labStatus !== '특별실 과학실 1개(과목 4개), 컴퓨터실 1개(과목 1개)') fail(`${tag}: 특별실 status "${labStatus}"`);
    const labRules = await lp.evaluate(() => JSON.stringify(window.__blockplan.S.project.rules));
    if (labRules !== JSON.stringify([{ type: 'rooms', name: '과학실', rooms: 1, courses: science }, { type: 'rooms', name: '컴퓨터실', rooms: 1, courses: ['정보'] }])) fail(`${tag}: 특별실 rules ${labRules}`);
    await lp.waitForFunction(() => /과학실 1개를 함께 쓰는/.test(document.getElementById('bound-box').textContent), null, { timeout: 20000 });
    const labBound = (await lp.textContent('#bound-box')).match(/적어도 ([\d,]+)개 선택은 조정/)?.[1];
    if (!labBound) fail(`${tag}: no lower bound with one 과학실: "${await lp.textContent('#bound-box')}"`);
    await lp.selectOption('#seconds', '10');
    await lp.click('#solve');
    await solved(lp);
    const labFile = async (name) => {
      const { app: _a, version: _v, plan, exam: _e, ...project } = JSON.parse(await lp.evaluate(() => window.__blockplan.projectText()));
      const [pf, lf] = ['project', 'plan'].map((n) => path.join(tmp, `${tag}-${name}-${n}.json`));
      fs.writeFileSync(pf, JSON.stringify(project));
      fs.writeFileSync(lf, JSON.stringify(plan));
      return { pf, lf, plan, check: JSON.parse(cli('check', pf, lf, '--json')) };
    };
    const perBlock = (plan, n) => ['A', 'B', 'C', 'D'].map((b) => plan.sections.filter((x) => x.block === b && science.includes(x.course)).length).every((k) => k <= n);
    const labLeft = await lp.locator('#dropped-t tbody tr').count();
    const one = await labFile('과학실');
    if (!perBlock(one.plan, 1)) fail(`${tag}: more than one science section in a block with one 과학실`);
    if (one.check.report.hard || one.check.dropped.length !== labLeft || labLeft < +(labBound || '0').replace(',', '')) fail(`${tag}: with one 과학실 the page leaves out ${labLeft} (bound ${labBound}), the CLI check ${one.check.dropped.length} with ${one.check.report.hard} rules broken`);
    const lx = await download(lp, '#get-xlsx', `${tag}-과학실.xlsx`);
    const lxp = path.join(tmp, `${tag}-과학실-xlsxplan.json`), lcx = path.join(tmp, `${tag}-과학실-cli.xlsx`);
    fs.writeFileSync(lxp, JSON.stringify(await lp.evaluate(() => window.__blockplan.xlsxPlan())));
    cli('xlsx', one.pf, lxp, '-o', lcx);
    if (!fs.readFileSync(lx.path).equals(fs.readFileSync(lcx))) fail(`${tag}: the workbook with a 과학실 differs from the CLI's`);
    await lp.click('#wi-go');
    await lp.waitForFunction(() => document.getElementById('wi-stop').hidden && window.__blockplan.whatIf()?.meta, null, { timeout: 90000 });
    const lwi = await lp.evaluate(() => window.__blockplan.whatIf().meta);
    const more = lwi.trials.find((t) => t.kind === 'lab' && t.words === '과학실 하나 더 (1개 → 2개)');
    if (!more || !(more.gain > 0)) fail(`${tag}: one more 과학실 does not help: ${JSON.stringify(lwi.trials.map((t) => [t.kind, t.words, t.cost, t.gain]))}`);
    else {
      await lp.locator('#wi-t tbody tr', { hasText: more.words }).locator('button').click();
      await lp.waitForFunction(() => /바꿔 보기에서 고른 편성/.test(document.getElementById('status-words').textContent));
      const box = await lp.inputValue('#labs');
      if (!box.split('\n').includes(`과학실 2: ${science.join(', ')}`) || (await lp.textContent('#labs-status')) !== '특별실 과학실 2개(과목 4개), 컴퓨터실 1개(과목 1개)') fail(`${tag}: the 특별실 box after "${more.words}": ${JSON.stringify(box)}`);
      const now = await lp.locator('#dropped-t tbody tr').count();
      const two = await labFile('과학실2');
      if (now !== more.cost || two.check.report.hard || two.check.dropped.length !== more.cost || !perBlock(two.plan, 2)) fail(`${tag}: after "${more.words}" ${now} left out, its plan ${more.cost}, the CLI check ${two.check.dropped.length} with ${two.check.report.hard} rules broken`);
      labWords = `; 특별실 (one 과학실 for four science courses: bound ${labBound}, ${labLeft} left out = CLI check, .xlsx = CLI bytes, "${more.words}" → ${more.cost} taken into the box)`;
    }
    await lp.close();
  }

  // A part-time teacher (시간강사) who teaches 물리학 and 지구과학 and comes on A's day only:
  // a line naming a block the school lacks is told and left out; the bound names the
  // teacher's block and that one section of the two can meet, which is what the plan leaves
  // out; the plan puts 박강사's sections in A only (= CLI check, the workbook =
  // CLI bytes) and says why a left-out 물리학 does not open elsewhere; what one change would
  // buy has 박강사 coming on another block's day too, and taking it writes that block into
  // the teacher box and puts its plan on screen (= CLI check)
  let partWords = '';
  {
    const tp = await browser.newPage({ acceptDownloads: true, viewport: { width: 1300, height: 900 } });
    if (inflater) await tp.addInitScript(() => { delete window.DecompressionStream; });
    tp.on('request', (r) => { if (!/^(file|blob|data):/.test(r.url())) external.push(r.url()); });
    tp.on('console', (m) => { if (m.type() === 'error') errors.push(m.text()); });
    tp.on('pageerror', (e) => errors.push(String(e)));
    await tp.goto('file://' + path.resolve(dist, edition));
    await tp.click('#example');
    await tp.waitForFunction(() => /학생 192명/.test(document.getElementById('bound-box').textContent), null, { timeout: 20000 });
    await tp.click('#more summary');
    await tp.fill('#teachers', '박강사\t물리학, 지구과학\t\tA\n최강사: 화학 (Z 블록)');
    await tp.dispatchEvent('#teachers', 'change');
    if (!(await tp.textContent('#teachers-status')).includes('최강사: 없는 블록 Z')) fail(`${tag}: a teacher line with a block the school lacks: "${await tp.textContent('#teachers-status')}"`);
    await tp.fill('#teachers', '박강사: 물리학, 지구과학 (A 블록만)');
    await tp.dispatchEvent('#teachers', 'change');
    const ptStatus = await tp.textContent('#teachers-status');
    if (ptStatus !== '교사 1명 (오는 블록을 정한 교사 1명)') fail(`${tag}: teacher status "${ptStatus}"`);
    const ptJson = await tp.evaluate(() => JSON.stringify(window.__blockplan.S.project.teachers));
    if (ptJson !== JSON.stringify([{ id: '박강사', courses: ['물리학', '지구과학'], blocks: ['A'] }])) fail(`${tag}: teachers ${ptJson}`);
    await tp.waitForFunction(() => /물리학은 교사가 올 수 있는 A 블록에만/.test(document.getElementById('bound-box').textContent), null, { timeout: 20000 });
    await tp.waitForFunction(() => /박강사가 맡는 (지구과학, 물리학|물리학, 지구과학)은 반을 합쳐 1개까지 열 수 있는데 \(박강사 A 블록에만 와서 1개\)/.test(document.getElementById('bound-box').textContent), null, { timeout: 20000 });
    const ptBound = await tp.evaluate(() => window.__blockplan.S.over.bound.drops);
    await tp.selectOption('#seconds', '10');
    await tp.click('#solve');
    await solved(tp);
    const ptFile = async (name) => {
      const { app: _a, version: _v, plan, exam: _e, ...project } = JSON.parse(await tp.evaluate(() => window.__blockplan.projectText()));
      const [pf, lf] = ['project', 'plan'].map((n) => path.join(tmp, `${tag}-${name}-${n}.json`));
      fs.writeFileSync(pf, JSON.stringify(project));
      fs.writeFileSync(lf, JSON.stringify(plan));
      return { pf, lf, plan, check: JSON.parse(cli('check', pf, lf, '--json')) };
    };
    const onlyIn = (plan, blocks) => plan.sections.filter((x) => x.teacher === '박강사').every((x) => blocks.includes(x.block));
    const ptLeft = await tp.locator('#dropped-t tbody tr').count();
    const pt1 = await ptFile('강사');
    if (!onlyIn(pt1.plan, ['A'])) fail(`${tag}: 박강사 teaches outside block A`);
    if (pt1.check.report.hard || pt1.check.dropped.length !== ptLeft) fail(`${tag}: with 박강사 in A only the page leaves out ${ptLeft}, the CLI check ${pt1.check.dropped.length} with ${pt1.check.report.hard} rules broken`);
    if (ptBound !== ptLeft) fail(`${tag}: with 박강사 in A only the bound says ${ptBound} before solving, the plan leaves out ${ptLeft}`);
    const why = await tp.locator('#dropped-t tbody').textContent();
    if (!/블록엔 이 과목 교사가 오지 않음/.test(why)) fail(`${tag}: no left-out choice says the teacher does not come`);
    const px = await download(tp, '#get-xlsx', `${tag}-강사.xlsx`);
    const pxp = path.join(tmp, `${tag}-강사-xlsxplan.json`), pcx = path.join(tmp, `${tag}-강사-cli.xlsx`);
    fs.writeFileSync(pxp, JSON.stringify(await tp.evaluate(() => window.__blockplan.xlsxPlan())));
    cli('xlsx', pt1.pf, pxp, '-o', pcx);
    if (!fs.readFileSync(px.path).equals(fs.readFileSync(pcx))) fail(`${tag}: the workbook with a part-time teacher differs from the CLI's`);
    await tp.click('#wi-go');
    await tp.waitForFunction(() => document.getElementById('wi-stop').hidden && window.__blockplan.whatIf()?.meta, null, { timeout: 120000 });
    const pwi = await tp.evaluate(() => window.__blockplan.whatIf().meta);
    const come = pwi.trials.find((t) => /^(section_)?(room_)?come(_room)?$/.test(t.kind) && /박강사 [B-D] 블록에도 수업 \(A → A, [B-D]\)/.test(t.words));
    if (!come || !(come.gain > 0)) fail(`${tag}: 박강사 on another day does not help: ${JSON.stringify(pwi.trials.map((t) => [t.kind, t.words, t.cost, t.gain]))}`);
    else {
      const day = come.words.match(/박강사 ([B-D]) 블록에도/)[1];
      await tp.locator('#wi-t tbody tr', { hasText: come.words }).locator('button').click();
      await tp.waitForFunction(() => /바꿔 보기에서 고른 편성/.test(document.getElementById('status-words').textContent));
      const box = await tp.inputValue('#teachers');
      if (box !== `박강사\t물리학, 지구과학\t\tA, ${day}` || (await tp.textContent('#teachers-status')) !== '교사 1명 (오는 블록을 정한 교사 1명)') fail(`${tag}: the teacher box after "${come.words}": ${JSON.stringify(box)}`);
      const now = await tp.locator('#dropped-t tbody tr').count();
      const pt2 = await ptFile('강사2');
      if (now !== come.cost || pt2.check.report.hard || pt2.check.dropped.length !== come.cost || !onlyIn(pt2.plan, ['A', day])) fail(`${tag}: after "${come.words}" ${now} left out, its plan ${come.cost}, the CLI check ${pt2.check.dropped.length} with ${pt2.check.report.hard} rules broken`);
      partWords = `; a part-time teacher (박강사 in A only: bound ${ptBound} = ${ptLeft} left out = CLI check, .xlsx = CLI bytes, "${come.words}" → ${come.cost} taken into the box)`;
    }
    await tp.close();
  }

  if (external.length) fail(`${tag}: network requests: ${external.join(', ')}`);
  if (errors.length) fail(`${tag}: console errors: ${errors.join(' | ')}`);
  console.log(`blockplan e2e: ${tag}: example, blocks and rules, new registration and paste (settings kept)${groupWords}, stop, solve (${sections} sections, ${dropped} to talk over = CLI check), lookup, fix a course and solve around it from the plan (${dropped} → ${left}), .xlsx = CLI bytes, project file round trip${keptWords}; exam timetable of the plan (named days, two common exams, one course without, a fixed exam, solved again from it, ${moved} moved onto a clash and solved away, .xlsx, the proctoring workbook and the slips of ${slSaid?.[1]} students on ${slSaid?.[2]} pages = CLI bytes${inflater ? '' : ', the workbook read and assigned by the proctor page, every slip whole and a printed page a page'}, project file round trip); exam rooms room by period (${seatCost} proctors, the seating file = CLI check, the workbook by exam room, the proctoring workbook of the seating, its ${roomPeriods} seat charts in 5 columns and the slips with each period's room and seat on ${slSeat?.[2]} pages = CLI bytes${inflater ? '' : ', the proctoring workbook assigned by the proctor page, a printed page a chart, every slip whole and a printed page a page'}, stale on a changed setting)${schoolWords}${labWords}${partWords}; 0 network requests, 0 console errors`);
  await page.close();
}
await browser.close();
fs.rmSync(tmp, { recursive: true, force: true });
if (fails) { console.error(`blockplan e2e: ${fails} failures`); process.exit(1); }
