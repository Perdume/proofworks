// End-to-end in Chromium (Playwright): open each edition of dist/ from file://, read a school
// from an Excel workbook, check the rules, assign, change a duty by hand (a broken rule is
// shown at once, and goes away when changed back), find who could take a duty (맞바꾸기 찾기:
// the offers are the CLI's; a swap and a cover taken keep every rule), lock three duties and assign again (they
// stay), download the Excel workbook, a teacher's calendar file and the work file and compare
// the first two byte for byte with the CLI given the same problem and duties, open the work
// file again, show the clash of the impossible school in words and apply a suggested fix,
// paste a teacher list, paste a timetable whose cell lists two electives sat at once, drop
// a timetable for each grade with rooms and teachers at once (they add up), then parent
// proctors (학부모 감독) pasted beside 1학년 rooms given a 부감독 post: they take only 부감독
// posts, their duties as offered, and the Excel download equals the CLI's; then a teacher
// away for a day after the rota went out, fixed by changing only what must change (바뀐 곳만
// 고치기), its Excel download with the sheet of changes equal to the CLI's; then the example
// school's rota taken as an earlier exam (지난 감독 read from its work file): the next rota
// evens out the year, shows 누적, its Excel download equals the CLI's, and that workbook read
// back gives each teacher's two exams together. Fails on any network request, console error
// or page error.
//
//   node apps/proctor/tests/e2e.js [screenshot dir]
'use strict';
const fs = require('node:fs');
const os = require('node:os');
const path = require('node:path');
const { execFileSync } = require('node:child_process');
const { chromium } = require('playwright');

const APP = path.join(__dirname, '..');
const ROOT = path.join(APP, '..', '..');
const FIX = path.join(ROOT, 'crates', 'proctor', 'tests', 'fixtures');
const CLI = path.join(ROOT, 'target', 'release', 'proctor');
const shots = process.argv[2];
const tmp = fs.mkdtempSync(path.join(os.tmpdir(), 'proctor-e2e-'));
const must = (ok, msg) => { if (!ok) throw new Error(msg); };
const cli = (args) => { try { execFileSync(CLI, args, { stdio: 'pipe' }); return 0; } catch (e) { return e.status; } };

(async () => {
  execFileSync('cargo', ['build', '-q', '--release', '-p', 'proctor', '--bin', 'proctor'], { cwd: ROOT, stdio: 'inherit' });
  // the impossible school as the command line's PROBLEM.json, opened like a work file
  const impossible = path.join(tmp, 'impossible.json');
  fs.copyFileSync(path.join(FIX, 'impossible.json'), impossible);
  // a UTF-8 locale, or Chromium on Linux names Korean downloads "download"
  const browser = await chromium.launch({ env: { ...process.env, LANG: 'C.UTF-8', LC_ALL: 'C.UTF-8' } });
  let steps = 0;
  for (const edition of ['proctor.html', 'proctor.artifact.html']) {
    const ctx = await browser.newContext({ acceptDownloads: true, viewport: { width: 1280, height: 900 }, deviceScaleFactor: shots ? 2 : 1 });
    const page = await ctx.newPage();
    const requests = [], errors = [];
    page.on('request', (r) => { const u = r.url(); if (!/^(file|blob|data):/.test(u)) requests.push(u); });
    page.on('console', (m) => { if (m.type() === 'error') errors.push(m.text()); });
    page.on('pageerror', (e) => errors.push(String(e)));
    await page.goto('file://' + path.join(APP, 'dist', edition));
    const shot = async (name) => { if (shots && edition === 'proctor.html') await page.screenshot({ path: path.join(shots, name + '.png'), fullPage: true }); };
    // click something that ends in an answer or a check, and wait for it (not the one on screen)
    const runBy = async (act) => {
      const n = await page.evaluate(() => +document.querySelector('#out').dataset.runs || 0);
      await act();
      await page.waitForFunction((k) => (+document.querySelector('#out').dataset.runs || 0) > k, n, { timeout: 60000 }).catch(async (e) => {
        const st = await page.evaluate(() => ({ runs: document.querySelector('#out').dataset.runs, go: document.querySelector('#go').disabled, status: document.querySelector('#status').textContent, headline: document.querySelector('#headline').textContent }));
        throw new Error(`${e.message}\n  page: ${JSON.stringify(st)}\n  errors: ${errors.join(' | ')}`);
      });
    };
    const headline = async (part) => {
      await page.waitForFunction((p) => !document.querySelector('#out').hidden && document.querySelector('#headline').textContent.includes(p), part, { timeout: 60000 });
      steps++;
    };
    const download = async (act) => {
      const [dl] = await Promise.all([page.waitForEvent('download'), act()]);
      const p = path.join(tmp, edition + '.' + dl.suggestedFilename());
      await dl.saveAs(p);
      return [p, dl.suggestedFilename()];
    };

    // 1. the blank template is the CLI's, byte for byte
    const [tpl, tplName] = await download(() => page.click('#get-template'));
    const refTpl = path.join(tmp, 'template.xlsx');
    cli(['template', refTpl]);
    must(tplName.endsWith('.xlsx') && Buffer.compare(fs.readFileSync(tpl), fs.readFileSync(refTpl)) === 0, 'template differs from the CLI: ' + tplName);
    steps++;

    // 2. an Excel workbook (written by openpyxl): timetable, teachers, rooms
    await page.setInputFiles('#in', path.join(FIX, 'easy.xlsx'));
    await page.waitForFunction(() => document.querySelector('#sum-teachers').textContent.startsWith('42명'));
    must((await page.textContent('#sum-exams')).includes('4일'), 'exams: ' + await page.textContent('#sum-exams'));
    must((await page.textContent('#sum-rooms')).includes('고사실 18개'), 'rooms: ' + await page.textContent('#sum-rooms'));
    await page.waitForFunction(() => document.querySelector('#precheck').textContent.includes('✓'));
    steps++;

    // 3. assign: every rule kept, the fairest answer proven
    await runBy(() => page.click('#go'));
    await headline('규칙을 모두 지키고, 가장 고르게');
    const facts = await page.textContent('#facts');
    must(facts.includes('자리를 모두 채웠어요') && facts.includes('담임 반') && facts.includes('하루 최대 2번'), 'facts: ' + facts);
    must((await page.$$('#by-teacher tbody tr')).length === 42, 'a row per teacher');
    await shot('assigned');

    // 4. a hand edit that breaks a rule is shown at once, and changing it back clears it
    await page.click('[data-tab=room]');
    const cell = await page.$('#by-room [data-edit]');
    const i = await cell.getAttribute('data-edit');
    const was = await cell.textContent();
    await cell.click();
    const sel = await page.waitForSelector('#by-room select');
    const own = await sel.$$eval('option', (o) => o.filter((x) => x.textContent.includes('(자기 과목)')).map((x) => x.value));
    must(own.length > 0, 'no own-subject teacher offered');
    await runBy(() => sel.selectOption(own[0]));
    const viol = await page.$$eval('#violations li', (l) => l.map((x) => x.textContent));
    must(viol.length >= 1 && viol.some((t) => t.includes('과목')), 'edit not flagged: ' + viol);
    must((await page.$$('#by-room .cell.bad')).length >= 1, 'broken cell not marked');
    await shot('edit-flagged');
    await page.click(`#by-room [data-edit="${i}"]`);
    await page.waitForSelector('#by-room select');
    const back = await page.$eval('#by-room select', (s, name) => [...s.options].find((o) => o.textContent.split(' (')[0] === name).value, was);
    await runBy(() => page.selectOption('#by-room select', back));
    must((await page.textContent('#violations')).includes('규칙을 모두 지켜요'), 'changed back but still flagged');
    steps++;

    // 4b. 맞바꾸기 찾기: a duty's offers in the editor are the CLI's (swaps, then covers, each
    // in the fairest order); a swap taken exchanges two duties and a cover moves one, every
    // rule still kept
    {
      const run = (args) => { try { return execFileSync(CLI, args, { encoding: 'utf8' }); } catch (e) { return e.stdout || ''; } };
      // the first duty with the offers wanted, by the CLI on the page's timetable (the work file)
      const pick = async (want) => {
        const [wf] = await download(() => page.click('#get-work'));
        const w = JSON.parse(fs.readFileSync(wf, 'utf8'));
        const pj = path.join(tmp, edition + '.swap-problem.json');
        fs.writeFileSync(pj, JSON.stringify(w.problem));
        for (let k = 0; k < w.duties.length; k++) {
          const out = run(['swap', pj, wf, '--duty', String(k)]).split('\n').slice(1, 41).filter(Boolean);
          const swaps = out.filter((l) => l.includes(' (맞바꾸기')).map((l) => l.trim().split(' (맞바꾸기')[0]);
          const covers = out.filter((l) => l.includes(' 대신 맡기')).map((l) => l.trim().split(' 대신 맡기')[0]);
          if (want(swaps, covers)) return { k, swaps, covers };
        }
        throw new Error('no duty with the offers wanted');
      };
      const open = async (k) => {
        await page.click(`#by-room [data-edit="${k}"]`);
        const sel = await page.waitForSelector('#by-room select');
        const groups = await sel.$$eval('optgroup', (g) => g.map((x) => ({ label: x.label, opts: [...x.querySelectorAll('option')].map((o) => ({ v: o.value, t: o.textContent })) })));
        const of = (head) => groups.find((g) => g.label.startsWith(head))?.opts || [];
        must(groups.at(-1)?.label.startsWith('직접 고르기'), 'editor groups: ' + groups.map((g) => g.label).join(' / '));
        return { swaps: of('맞바꾸기'), covers: of('대신 맡기') };
      };
      const tallies = async () => {
        const m = new Map();
        for (const n of await page.$$eval('#by-room [data-edit]', (b) => b.map((x) => x.textContent))) m.set(n, (m.get(n) || 0) + 1);
        return m;
      };
      const a = await pick((sw, cv) => sw.length > 0 && cv.length > 0);
      const holder = await page.textContent(`#by-room [data-edit="${a.k}"]`);
      const before = await tallies(); // with every cell a button: before the editor opens
      const g = await open(a.k);
      const pageSwaps = g.swaps.map((o) => o.t.split(' · ')[0]), pageCovers = g.covers.map((o) => o.t.split(' (')[0]);
      must(JSON.stringify(pageSwaps) === JSON.stringify(a.swaps) && JSON.stringify(pageCovers) === JSON.stringify(a.covers), `offers differ from the CLI:\n  page ${pageSwaps} | ${pageCovers}\n  cli  ${a.swaps} | ${a.covers}`);
      must(!pageSwaps.concat(pageCovers).some((t) => t.split(' ↔ ')[0] === holder), 'the holder offered their own duty');
      // a swap: the duty to them, one of theirs to the holder, nobody's count changed
      const taker = g.swaps[0].t.split(' ↔ ')[0];
      await runBy(() => page.selectOption('#by-room select', g.swaps[0].v));
      must((await page.textContent('#violations')).includes('규칙을 모두 지켜요'), 'a swap broke a rule: ' + await page.textContent('#violations'));
      must(await page.textContent(`#by-room [data-edit="${a.k}"]`) === taker, 'the swapped duty is not the taker\'s');
      const after = await tallies();
      must(after.size === before.size && [...before].every(([n, c]) => after.get(n) === c), 'a swap changed someone\'s count');
      await shot('swap');
      // a cover: the duty to them, one more for them and one fewer for its holder
      const b = await pick((sw, cv) => cv.length > 0);
      const from = await page.textContent(`#by-room [data-edit="${b.k}"]`);
      const c = await open(b.k);
      const coverer = c.covers[0].t.split(' (')[0];
      must(coverer === b.covers[0], `cover ${coverer}, the CLI's ${b.covers[0]}`);
      await runBy(() => page.selectOption('#by-room select', c.covers[0].v));
      must((await page.textContent('#violations')).includes('규칙을 모두 지켜요'), 'a cover broke a rule');
      const last = await tallies();
      must(last.get(coverer) === (after.get(coverer) || 0) + 1 && (last.get(from) || 0) === after.get(from) - 1, `a cover did not move one duty from ${from} to ${coverer}`);
      steps++;
    }

    // 5. lock three duties and assign again: they stay where they were
    await page.click('[data-tab=teacher]');
    const lockIds = await page.$$eval('#by-teacher [data-lock]', (l) => l.map((b) => b.dataset.lock));
    const picked = [];
    for (const k of [lockIds[0], lockIds[7], lockIds[20]]) {
      const sel = `#by-teacher [data-lock="${k}"]`;
      picked.push(await page.getAttribute(sel, 'title'));
      await page.click(sel); // the table is drawn again: find each button afresh
    }
    must((await page.$$('#by-teacher .cell.locked')).length === 3, 'three locked cells');
    must((await page.textContent('#again')).includes('고정한 3칸'), 'again button: ' + await page.textContent('#again'));
    await runBy(() => page.click('#again'));
    await headline('규칙을 모두 지키고');
    const lockedNow = await page.$$eval('#by-teacher .cell.locked', (l) => l.map((x) => x.getAttribute('title')));
    must(lockedNow.length === 3 && picked.every((t) => lockedNow.includes(t)), `locks moved: ${picked} -> ${lockedNow}`);
    must((await page.textContent('#facts')).includes('고정한 칸 3개'), 'locks in the facts');
    await shot('locked');

    // 6. downloads, compared with the CLI on the problem and duties of the work file
    await page.fill('#title', '2학기 기말 감독');
    const [work, workName] = await download(() => page.click('#get-work'));
    must(workName === '2학기 기말 감독.proctor.json', 'work file name ' + workName);
    const w = JSON.parse(fs.readFileSync(work, 'utf8'));
    must(w.problem.locks.length === 3 && w.duties.length > 100, 'work file content');
    const pfile = path.join(tmp, 'problem.json');
    fs.writeFileSync(pfile, JSON.stringify(w.problem));
    const [xlsx, xlsxName] = await download(() => page.click('#get-xlsx'));
    must(xlsxName === '2학기 기말 감독.xlsx', 'xlsx name ' + xlsxName);
    const ref = path.join(tmp, 'ref.xlsx');
    must(cli(['check', pfile, work, '--xlsx', ref, '--title', '2학기 기말 감독']) === 0, 'the CLI checker refuses the page\'s duties');
    must(Buffer.compare(fs.readFileSync(xlsx), fs.readFileSync(ref)) === 0, 'Excel download differs from the CLI');
    const who = await page.$eval('#ics-who', (s) => s.options[3].value);
    await page.selectOption('#ics-who', who);
    const [ics, icsName] = await download(() => page.click('#get-ics'));
    must(icsName.endsWith(' 감독.ics'), 'ics name ' + icsName);
    const text = fs.readFileSync(ics, 'utf8');
    const stamp = /DTSTAMP:(\d{8}T\d{6}Z)/.exec(text)[1];
    const refIcs = path.join(tmp, 'ref.ics');
    cli(['check', pfile, work, '--ics', refIcs, '--teacher', who, '--title', '2학기 기말 감독', '--stamp', stamp]);
    must(Buffer.compare(fs.readFileSync(ics), fs.readFileSync(refIcs)) === 0, 'calendar download differs from the CLI');
    must(text.startsWith('BEGIN:VCALENDAR\r\n') && (text.match(/BEGIN:VEVENT/g) || []).length >= 1, 'calendar shape');
    const [zip] = await download(async () => { await page.selectOption('#ics-who', ''); await page.click('#get-ics'); });
    must(fs.readFileSync(zip).subarray(0, 2).toString() === 'PK', 'all calendars in a zip');
    steps++;

    // 7. the fairness view: a bar per teacher who proctors
    await page.click('[data-tab=fair]');
    must((await page.$$('#fair .fairlist li')).length >= 39, 'fair bars');
    await shot('fair');

    // 8. the work file opened again: the same duties and locks
    await page.setInputFiles('#in', work);
    await headline('저장한 배정을 열었어요');
    await page.waitForFunction(() => document.querySelector('#data-status').textContent.includes('고정 3칸'));
    await page.click('[data-tab=teacher]');
    must((await page.$$('#by-teacher .cell.locked')).length === 3, 'locks restored');
    must((await page.textContent('#facts')).includes('규칙을 모두 지켜요'), 'reopened work checked');
    must(await page.inputValue('#title') === '2학기 기말 감독', 'title restored');

    // 9. the impossible school: the clash in words, then a suggested fix
    await page.setInputFiles('#in', impossible);
    await page.waitForFunction(() => document.querySelector('#precheck').textContent.includes('✗'));
    await runBy(() => page.click('#go'));
    await headline('함께 지킬 수 없어요');
    const clash = await page.$$eval('#facts li.bad', (l) => l.map((x) => x.textContent));
    must(clash.length >= 2 && clash[0].includes('12/16'), 'clash: ' + clash);
    await shot('clash');
    const fix = await page.$('#facts [data-fix=daily]');
    must(fix, 'no suggested fix for the daily limit');
    // 3 a day still meets "at most 2 in a row" in a 3-period day: the clash now names that,
    // and its fix assigns
    await runBy(() => fix.click());
    await headline('함께 지킬 수 없어요');
    must(await page.inputValue('#r-day') === '3', 'daily limit raised');
    const run = await page.$('#facts [data-fix=run]');
    must(run, 'no suggested fix for the run limit: ' + await page.textContent('#facts'));
    await runBy(() => run.click());
    await headline('규칙을 모두 지키고');
    must(await page.inputValue('#r-run') === '3', 'run limit raised');
    steps++;

    // 10. a pasted teacher list
    await page.click('#paste-open');
    await page.click('[data-kind=teachers]');
    await page.fill('#paste', '이름\t과목\t담임\t감면\t제외\n김하늘\t국어\t1-1\t\t12/16\n이바다\t수학\t\t50\t\n박구름\t영어\t1-2\t\t');
    await page.click('#paste-go');
    await page.waitForFunction(() => document.querySelector('#sum-teachers').textContent.startsWith('3명'));
    must((await page.textContent('#sum-teachers')).includes('감면 1명'), 'pasted teachers: ' + await page.textContent('#sum-teachers'));
    steps++;

    // 11. electives: a grade sitting two exams in one period, typed in one cell
    await page.click('[data-kind=timetable]');
    await page.fill('#paste', '날짜\t교시\t1학년\t2학년\n12/15\t1\t국어\t물리학Ⅰ, 화학Ⅰ\n12/15\t2\t수학\t기술·가정\n');
    await page.click('#paste-go');
    await page.waitForFunction(() => document.querySelector('#exam-table').textContent.includes('물리학Ⅰ, 화학Ⅰ'), null, { timeout: 60000 });
    must((await page.textContent('#sum-exams')).includes('시험 5개'), 'electives: ' + await page.textContent('#sum-exams'));
    must((await page.textContent('#exam-table')).includes('기술·가정'), 'a middle dot stays in the name');
    steps++;

    // 12. files dropped together add up: a timetable for each grade (as blockplan writes one
    // per grade), the rooms twice, a teacher list
    const put = (name, text) => { const f = path.join(tmp, edition + '.' + name); fs.writeFileSync(f, text); return f; };
    const g1 = put('1학년.tsv', '날짜\t교시\t1학년\n2026-12-15\t1\t국어\n2026-12-15\t2\t수학\n');
    const g2 = put('2학년.tsv', '날짜\t교시\t2학년\n2026-12-15\t1\t물리학Ⅰ, 화학Ⅰ\n2026-12-16\t1\t문학\n');
    const rooms = put('고사실.tsv', '고사실\t학년\t정감독\t부감독\n1-1\t1\t1\t0\n2-1\t2\t1\t0\n');
    const staff = put('교사.tsv', '이름\t과목\t담임\n가\t국어\t\n나\t수학\t\n다\t물리\t\n라\t영어\t\n마\t체육\t\n');
    await page.setInputFiles('#in', [g1, g2, rooms, rooms, staff]);
    await page.waitForFunction(() => /1학년, 2학년/.test(document.getElementById('sum-exams').textContent) && document.getElementById('sum-teachers').textContent.startsWith('5명'), null, { timeout: 60000 });
    must((await page.textContent('#sum-exams')).includes('시험 5개'), 'two timetables add up: ' + await page.textContent('#sum-exams'));
    await page.waitForFunction(() => /물리학Ⅰ, 화학Ⅰ/.test(document.getElementById('exam-table').textContent) && /수학/.test(document.getElementById('exam-table').textContent), null, { timeout: 60000 });
    steps++;

    // 13. parent proctors: the roomy school with a 부감독 post in each 1학년 room, three
    // parents pasted (one whose child is in 1-1 on 12/14, one by 학번 for one duty, one for
    // two duties at any time)
    await page.setInputFiles('#in', path.join(FIX, 'easy.xlsx'));
    await page.waitForFunction(() => document.querySelector('#sum-teachers').textContent.startsWith('42명'));
    await page.click('#room-edit summary');
    await page.selectOption('#mk-asst', '1');
    await page.uncheck('#mk-hall');
    await page.click('#mk-go');
    must((await page.textContent('#sum-rooms')).includes('부감독 있는 곳 6'), 'rooms: ' + await page.textContent('#sum-rooms'));
    if (await page.isHidden('#paste-box')) await page.click('#paste-open');
    await page.click('[data-kind=parents]');
    await page.fill('#paste', '이름\t자녀 반\t올 수 있는 날짜·교시\t횟수\n김민지\t1-1\t12/14\t\n이수진\t20203\t12/15 1,2교시\t1\n박지훈\t\t\t2\n');
    await page.click('#paste-go');
    await page.waitForFunction(() => document.querySelector('#sum-teachers').textContent.includes('학부모 3명'));
    await page.fill('#r-day', '3');
    await page.fill('#r-run', '3');
    await page.waitForFunction(() => document.querySelector('#precheck').textContent.includes('학부모 3명이 부감독 6자리') && document.querySelector('#precheck').textContent.includes('✓'), null, { timeout: 60000 });
    await runBy(() => page.click('#go'));
    await headline('규칙을 모두 지키');
    must((await page.textContent('#facts')).includes('학부모 3명이 부감독 6자리를 맡아요'), 'parent facts: ' + await page.textContent('#facts'));
    await page.click('[data-tab=teacher]');
    must((await page.$$('#by-teacher tr.parent')).length === 3, 'a row per parent');
    const roles = await page.$$eval('#by-teacher tr.parent .cell.duty', (l) => l.map((b) => b.className));
    must(roles.length === 6 && roles.every((c) => / assistant\b/.test(c)), 'parents take 부감독 posts only: ' + roles);
    await shot('parents');
    await page.click('[data-tab=room]');
    must((await page.textContent('#by-room')).includes('김민지(학부모)'), 'parents named in the room sheet');
    await page.click('[data-tab=fair]');
    must((await page.textContent('#fair')).includes('학부모 3명은 몫 계산에서 빼고'), 'parents apart from the fair shares');
    await page.fill('#title', '학부모 보조감독');
    const [pwork] = await download(() => page.click('#get-work'));
    const pw = JSON.parse(fs.readFileSync(pwork, 'utf8'));
    must(pw.problem.parents.length === 3 && pw.problem.parents[1].child === '20203', 'parents in the work file');
    const pprob = path.join(tmp, edition + '.parents.json');
    fs.writeFileSync(pprob, JSON.stringify(pw.problem));
    const [pxlsx] = await download(() => page.click('#get-xlsx'));
    const pref = path.join(tmp, edition + '.parents-ref.xlsx');
    must(cli(['check', pprob, pwork, '--xlsx', pref, '--title', '학부모 보조감독']) === 0, 'the CLI checker refuses the parents\' duties');
    must(Buffer.compare(fs.readFileSync(pxlsx), fs.readFileSync(pref)) === 0, 'Excel download with parents differs from the CLI');
    steps++;

    // 14. 바뀐 곳만 고치기: the rota above went out, then a teacher with duties is away for a
    // whole day. Only the posts that must change do (the teacher's that day, and a chain
    // where a rule asks), the list names them, the new holders' cells are marked, and the
    // Excel download (with its sheet of changes) equals the CLI's on the same duties
    must(await page.isHidden('#repair'), 'repair offered before anything changed');
    await page.click('[data-tab=teacher]');
    const rows = await page.$$eval('#by-teacher tbody tr:not(.grade):not(.parent)', (l) => l.map((r) => [...r.querySelectorAll('.cell.duty')].map((b) => b.title)));
    const k = rows.findIndex((t) => t.length >= 2);
    const day = /(\d+\/\d+)\(/.exec(rows[k][0])[1];
    const theirs = rows[k].filter((t) => t.includes(` · ${day}(`)).length;
    if (!(await page.$eval('#teacher-edit', (d) => d.open))) await page.click('#teacher-edit summary');
    await page.fill(`#teacher-rows tr[data-i="${k}"] input[data-k="off"]`, day);
    await page.waitForFunction(() => !document.querySelector('#repair').hidden);
    await runBy(() => page.click('#repair'));
    await headline('가장 적게 바꾸고');
    const rfacts = await page.textContent('#facts');
    const moved = +/감독 (\d+)자리만 바꿨어요/.exec(rfacts)?.[1];
    must(moved >= theirs && moved <= theirs + 3, `changed ${moved} posts for a teacher's ${theirs} duties that day: ${rfacts}`);
    must(/알릴 사람 \d+명/.test(rfacts), 'people to tell: ' + rfacts);
    must((await page.$$('#changes li')).length === moved, 'a line per changed post');
    await page.click('[data-tab=teacher]');
    must((await page.$$('#by-teacher .cell.changed')).length >= theirs, 'new holders marked');
    await shot('repair');
    const [rwork] = await download(() => page.click('#get-work'));
    const rw = JSON.parse(fs.readFileSync(rwork, 'utf8'));
    const rprob = path.join(tmp, edition + '.repair.json');
    fs.writeFileSync(rprob, JSON.stringify({ ...rw.problem, from: pw }));
    const [rxlsx, rxname] = await download(() => page.click('#get-xlsx'));
    must((await page.textContent('#save-status')).includes('바뀐 곳'), 'three sheets: ' + await page.textContent('#save-status'));
    const rref = path.join(tmp, edition + '.repair-ref.xlsx');
    must(cli(['check', rprob, rwork, '--xlsx', rref, '--title', '학부모 보조감독']) === 0, 'the CLI checker refuses the repaired duties');
    must(Buffer.compare(fs.readFileSync(rxlsx), fs.readFileSync(rref)) === 0, `repaired Excel download ${rxname} differs from the CLI`);
    steps++;

    // 15. 지난 감독: the example school's rota as an earlier exam. Its work file read back gives
    // every teacher's duties before; the next rota makes the year even (the full-time teachers'
    // totals within one or two), shows 누적, and its Excel download (지난 감독, 누적) equals the
    // CLI's; that workbook read back gives each teacher's two exams together
    await page.click('#sample');
    await page.waitForFunction(() => document.querySelector('#precheck').textContent.includes('✓'), null, { timeout: 60000 });
    await runBy(() => page.click('#go'));
    await headline('규칙을 모두 지키');
    const [ywork1] = await download(() => page.click('#get-work'));
    const first = JSON.parse(fs.readFileSync(ywork1, 'utf8'));
    await page.setInputFiles('#prior-in', ywork1);
    await page.waitForFunction(() => /선생님 \d+명의 지난 감독/.test(document.querySelector('#prior-status').textContent));
    const nt = first.problem.teachers.length;
    must((await page.textContent('#sum-prior')).startsWith(`${nt}명`), 'every teacher\'s duties before: ' + await page.textContent('#sum-prior'));
    await page.waitForFunction(() => document.querySelector('#precheck').textContent.includes('한 해'), null, { timeout: 60000 });
    // the same timetable again asks whoever did fewer to take more: a tight search, so the
    // best found in 10 seconds (or the fairest, proven) is the answer
    await page.selectOption('#limit', '10');
    await runBy(() => page.click('#go'));
    await headline('배정이에요');
    const yfacts = await page.textContent('#facts');
    const span = /지난 고사 감독을 더하면 ([\d.]+)~([\d.]+)번/.exec(yfacts);
    must(span && +span[2] - +span[1] <= 2, 'the year not even: ' + yfacts);
    await page.click('[data-tab=teacher]');
    must((await page.textContent('#by-teacher thead')).includes('누적'), 'a 누적 column');
    await page.click('[data-tab=fair]');
    must((await page.textContent('#fair')).includes('→ 누적'), 'the fair bars show the year');
    await shot('year');
    await page.fill('#title', '한 해 누적');
    const [ywork2] = await download(() => page.click('#get-work'));
    const second = JSON.parse(fs.readFileSync(ywork2, 'utf8'));
    const count = (w, i) => w.duties.filter((d) => d.teacher === i).length;
    // the more before, the fewer now: no one with more before has more now than one with fewer
    const full = first.problem.teachers.map((t, i) => i).filter((i) => !String(first.problem.teachers[i].reduce || '').trim() && !String(first.problem.teachers[i].off || '').trim());
    must(full.every((a) => full.every((b) => !(count(first, a) > count(first, b) && count(second, a) > count(second, b) + 1))), 'more before and more now');
    const yprob = path.join(tmp, edition + '.year.json');
    fs.writeFileSync(yprob, JSON.stringify(second.problem));
    const [yxlsx] = await download(() => page.click('#get-xlsx'));
    const yref = path.join(tmp, edition + '.year-ref.xlsx');
    must(cli(['check', yprob, ywork2, '--xlsx', yref, '--title', '한 해 누적']) === 0, 'the CLI checker refuses the year\'s duties');
    must(Buffer.compare(fs.readFileSync(yxlsx), fs.readFileSync(yref)) === 0, 'Excel download with 지난 감독 differs from the CLI');
    await page.setInputFiles('#prior-in', yxlsx);
    await page.waitForFunction((n) => document.querySelector('#prior-status').textContent.includes(`선생님 ${n}명의 지난 감독`), nt);
    const priors = await page.$$eval('#teacher-rows input[data-k="prior"]', (l) => l.map((x) => x.value));
    must(priors.length === nt && priors.every((v, i) => +v === count(first, i) + count(second, i)), 'the workbook\'s 누적 is not both exams: ' + priors.join(','));
    steps++;

    must(requests.length === 0, `${edition}: network requests: ${requests.join(' ')}`);
    must(errors.length === 0, `${edition}: console errors: ${errors.join(' | ')}`);
    await ctx.close();
  }
  await browser.close();
  console.log(`proctor e2e: both pages, ${steps} checks, template, Excel and calendar downloads equal the CLI byte for byte, 0 network requests, 0 console errors`);
})().catch((e) => { console.error('FAIL ' + (e.stack || e)); process.exit(1); });
