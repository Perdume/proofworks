// The engine inside dist/blockplan.html, run in Node, against the native CLI: the page's own
// inflater and DecompressionStream give the same WASM as zlib; three registrations in the
// three shapes (the page's example school as CSV, the same students as a pasted range with
// course names in the cells, and as a row per choice) read into the same projects; then for
// the example school the same counts before solving, the same plan (deterministic poll
// budget), the same check of it and byte-identical workbooks; the exam week of that plan
// drafted, merged with other grades' weeks (one from a list of students), solved, checked
// and written the same, its exam rooms seated, checked and written the same; what one change
// would buy on a small school the same; two courses sharing one 과학실: bound, plan, check
// and one more 과학실 the same; a part-time teacher: bound, plan, check and their coming on
// one more block's day the same; after 수강 정정, solving again keeping that plan,
// comparing with it and its workbook sheet the same; WCNF, errors, and a 2 s time limit that
// ends on time.
// usage: node node_wasm.mjs DIST_DIR CLI_BIN
import fs from 'node:fs';
import path from 'node:path';
import os from 'node:os';
import zlib from 'node:zlib';
import { execFileSync } from 'node:child_process';

const [dist, bin] = process.argv.slice(2);
const html = fs.readFileSync(path.join(dist, 'blockplan.html'), 'utf8');
const part = (from, to) => html.slice(html.indexOf(from), html.indexOf(to));
const gz = Buffer.from(html.match(/const WASM_GZ_B64 = '([A-Za-z0-9+/=]+)'/)[1], 'base64');
const bpCall = new Function(part('/*GLUE*/', '/*END GLUE*/') + '\nreturn bpCall;')();
const gunzip = new Function(part('/*INFLATE*/', '/*END INFLATE*/') + '\nreturn gunzip;')();
const exampleCsv = new Function(part('function exampleCsv()', 'async function example()') + '\nreturn exampleCsv;')();

let fails = 0;
const fail = (msg) => { console.error('FAIL ' + msg); fails++; };
const same = (a, b) => JSON.stringify(a) === JSON.stringify(b);

// the engine: three ways to inflate it
const wasm = zlib.gunzipSync(gz);
let t0 = performance.now();
const mine = gunzip(new Uint8Array(gz));
const inflateMs = performance.now() - t0;
if (!Buffer.from(mine).equals(wasm)) fail('the page inflater gives other bytes than zlib');
if (typeof DecompressionStream === 'function') {
  const s = new Blob([gz]).stream().pipeThrough(new DecompressionStream('gzip'));
  if (!Buffer.from(await new Response(s).arrayBuffer()).equals(wasm)) fail('DecompressionStream gives other bytes than zlib');
}
for (const bad of [gz.subarray(0, gz.length - 9), Buffer.concat([gz.subarray(0, 40), Buffer.alloc(40, 0xff), gz.subarray(80)])]) {
  let threw = false;
  try { gunzip(new Uint8Array(bad)); } catch { threw = true; }
  if (!threw) fail('the page inflater accepted a broken stream');
}
console.log(`blockplan app: engine ${wasm.length.toLocaleString()} B stored as gzip ${gz.length.toLocaleString()} B; the page inflater = zlib = DecompressionStream (${inflateMs.toFixed(0)} ms)`);

let progressCalls = 0;
let heard = [];
let ex;
const { instance } = await WebAssembly.instantiate(wasm, {
  env: {
    now_ms: () => performance.now(),
    progress: (p, l) => {
      heard.push(JSON.parse(new TextDecoder().decode(new Uint8Array(ex.memory.buffer, p >>> 0, l))));
      progressCalls++;
    },
  },
});
ex = instance.exports;
const call = (op, input, opts) => bpCall(ex, op, typeof input === 'string' ? new TextEncoder().encode(input) : input, opts);
const tmp = fs.mkdtempSync(path.join(os.tmpdir(), 'blockplan-'));
const cli = (...args) => {
  try { return execFileSync(bin, args, { encoding: 'utf8', stdio: ['ignore', 'pipe', 'pipe'] }); }
  catch (e) { return e.stdout; } // exit 1 when choices are left out
};
const strip = (o) => { const { input, inputs, ok, findings, elapsed_ms, ...rest } = o; return rest; };

// registrations in three shapes, the same 192 students
const csv = exampleCsv();
const rows = csv.trim().split('\r\n').map((l) => l.split(','));
const courses = rows[0].slice(4);
const kids = rows.slice(1).map((r) => ({ id: `${r[0]}${r[1].padStart(2, '0')}${r[2].padStart(2, '0')}`, name: r[3], picks: courses.filter((_, i) => r[4 + i] === 'O') }));
const names = ['학번\t이름\t선택1\t선택2\t선택3\t선택4', ...kids.map((k) => [k.id, k.name, ...k.picks].join('\t'))].join('\n');
const perChoice = ['학번,이름,과목', ...kids.flatMap((k) => k.picks.map((c) => `${k.id},${k.name},${c}`))].join('\n');
const regs = [['example.csv', csv, 'marks'], ['pasted.tsv', names, 'names'], ['rows.csv', perChoice, 'rows']];
const TITLE = '예시 고등학교 2학년 선택과목';
const projects = [];
for (const [file, text, layout] of regs) {
  const f = path.join(tmp, file);
  fs.writeFileSync(f, text);
  const w = call('import', text, { rooms: 8, title: TITLE }).meta;
  const n = JSON.parse(cli('import', f, '--rooms', '8', '--title', TITLE, '--json'));
  if (w.error) { fail(`${file}: ${w.error}`); continue; }
  if (!same(w, strip(n))) fail(`${file}: import differs from the CLI`);
  if (w.registration.layout !== layout) fail(`${file}: read as ${w.registration.layout}, not ${layout}`);
  if (w.registration.students !== 192 || w.registration.choices !== 768) fail(`${file}: ${w.registration.students} students, ${w.registration.choices} choices`);
  projects.push(w.project);
}
// the three shapes are the same students with the same choices
const key = (p) => JSON.stringify(p.students.map((s) => [s.id, s.name ?? '', [...s.courses].sort()]).sort());
if (projects.length === 3 && !(key(projects[0]) === key(projects[1]) && key(projects[1]) === key(projects[2]))) fail('the three shapes give different students');
console.log(`blockplan app: example school read in three shapes (marks CSV, pasted names, a row per choice) = CLI import, 192 students, 768 choices`);

// 선택군 labels over its courses: the page's blocks after them (op group_blocks on the
// project op import drafted) = CLI import --by-groups
{
  const text = [',,,,과학 (택1~2),,,,사회,,,,,,수학·정보,,,,외국어,', ...csv.trim().split('\r\n')].join('\r\n');
  const f = path.join(tmp, '선택군.csv');
  fs.writeFileSync(f, text);
  const w = call('import', text, { rooms: 8, title: TITLE }).meta;
  const g = call('group_blocks', JSON.stringify(w.project), { groups: w.registration.groups }).meta;
  const n = JSON.parse(cli('import', f, '--rooms', '8', '--title', TITLE, '--by-groups', '--json'));
  if (g.error) fail(`group_blocks: ${g.error}`);
  else if (!same(g.project, n.project) || !same(g.groups, n.group_blocks)) fail('blocks after 선택군 differ from the CLI import --by-groups');
  else console.log(`blockplan app: blocks after 선택군 (${g.groups.map((x) => `${x.name || '그 밖'} ${x.blocks.join('·')}`).join(', ')}) = CLI import --by-groups`);
}

// the example school through every operation
const project = JSON.stringify(projects[0]);
const pf = path.join(tmp, 'project.json');
fs.writeFileSync(pf, project);
const b = call('bound', project).meta;
if (!same(b, strip(JSON.parse(cli('bound', pf, '--json'))))) fail('bound differs from the CLI');
const POLLS = 3000;
t0 = performance.now();
const w = call('solve', project, { polls: POLLS }).meta;
const ms = performance.now() - t0;
const n = JSON.parse(cli('solve', pf, '--polls', String(POLLS), '--json'));
if (w.error) fail(`solve: ${w.error}`);
else {
  if (!same(strip(w), strip(n))) fail(`solve differs from the CLI: wasm ${w.status}/${w.cost} native ${n.status}/${n.cost}`);
  const plan = { sections: w.result.plan.sections, dropped: w.result.plan.dropped };
  const planFile = path.join(tmp, 'plan.json');
  fs.writeFileSync(planFile, JSON.stringify(plan));
  const c = call('check', project, plan).meta;
  if (!same(c, strip(JSON.parse(cli('check', pf, planFile, '--json'))))) fail('check differs from the CLI');
  if (!same(c, w.result)) fail('check of the plan differs from the solve report');
  if (c.dropped.length !== w.cost) fail(`${c.dropped.length} choices explained for a cost of ${w.cost}`);
  // the workbook, with the title and notes the page adds
  const withNotes = { ...plan, title: TITLE, notes: [w.words, '두 번째 줄'] };
  const x = call('xlsx', project, withNotes);
  const nf = path.join(tmp, 'plan-notes.json');
  fs.writeFileSync(nf, JSON.stringify(withNotes));
  const out = path.join(tmp, 'cli.xlsx');
  cli('xlsx', pf, nf, '-o', out);
  if (!Buffer.from(x.data).equals(fs.readFileSync(out))) fail('workbook bytes differ from the CLI');
  if (x.meta.filename !== `${TITLE}.xlsx`) fail(`workbook named ${x.meta.filename}`);
  console.log(`blockplan app: example school: bound, solve (${w.status}, ${w.cost} left out, lower bound ${w.lower_bound}, ${w.result.plan.sections.length} sections; ${POLLS} polls in ${(ms / 1000).toFixed(1)} s), check and .xlsx = CLI`);
  // solving again from that plan (what the page does after pinning a course): never worse
  const again = call('solve', project, { polls: 1000, start: plan }).meta;
  const againCli = JSON.parse(cli('solve', pf, '--polls', '1000', '--start', planFile, '--json'));
  if (again.error) fail(`solve from a plan: ${again.error}`);
  else {
    if (!same(strip(again), strip(againCli))) fail(`solve from a plan differs from the CLI: wasm ${again.started}/${again.cost} native ${againCli.started}/${againCli.cost}`);
    if (again.started !== w.cost) fail(`began from ${again.started}, the plan leaves out ${w.cost}`);
    if (!(again.cost <= w.cost)) fail(`ended at ${again.cost}, worse than the start plan's ${w.cost}`);
    const fresh = call('solve', project, { polls: 1000, start: { sections: [{ course: '없는 과목', block: 'A', students: [] }] } }).meta;
    if (fresh.error || fresh.started !== null) fail(`a start plan that does not fit should be dropped: ${fresh.error || fresh.started}`);
    console.log(`blockplan app: solving again from that plan (1000 polls): began at ${again.started}, ended at ${again.cost} = CLI --start; a plan that does not fit is dropped`);
  }

  // 수강 정정: six students leave, six come, four change a choice; solving again keeping
  // that plan, comparing a plan with it and its workbook sheet = the CLI's --keep
  {
    const p0 = projects[0], ids = p0.courses.map((c) => c.id);
    const students = p0.students.slice(6).map((x) => ({ ...x, courses: [...x.courses] }));
    for (let i = 0; i < 4; i++) {
      const st = students[10 + i * 30];
      st.courses[0] = ids.find((c) => !st.courses.includes(c));
    }
    p0.students.slice(100, 106).forEach((x, i) => students.push({ ...x, id: `209${String(i + 1).padStart(2, '0')}`, name: `새학생${i + 1}` }));
    const changed = JSON.stringify({ ...p0, students });
    const cf = path.join(tmp, 'changed.json');
    fs.writeFileSync(cf, changed);
    const k = call('solve', changed, { polls: 2000, keep: plan }).meta;
    const kCli = JSON.parse(cli('solve', cf, '--polls', '2000', '--keep', planFile, '--json'));
    if (k.error || !k.keep) fail(`solve keeping: ${k.error || 'no comparison'}`);
    else {
      if (!same(strip(k), strip(kCli))) fail(`solve keeping differs from the CLI: wasm ${k.cost}/${k.keep.moved} native ${kCli.cost}/${kCli.keep?.moved} (${Object.keys(strip(k)).filter((x) => !same(k[x], kCli[x])).join(", ")})`);
      const kk = k.keep;
      if (kk.same + kk.section + kk.block + kk.left !== kk.earlier || kk.moved !== kk.section + kk.block + kk.left) fail(`keeping counts ${JSON.stringify({ ...kk, changes: kk.changes.length })}`);
      if (kk.changes.filter((x) => x.fate === 'placed').length !== kk.placed) fail('placed choices not listed');
      if (k.started !== null) fail('a solve keeping an earlier plan tells no start');
      const kp = { sections: k.result.plan.sections, dropped: k.result.plan.dropped };
      const kf = path.join(tmp, 'kept.json');
      fs.writeFileSync(kf, JSON.stringify(kp));
      const cmp = call('compare', changed, { plan: kp, earlier: plan }).meta;
      if (cmp.error) fail(`compare: ${cmp.error}`);
      else {
        if (!same(cmp, strip(JSON.parse(cli('check', cf, kf, '--keep', planFile, '--json'))))) fail('compare differs from the CLI check --keep');
        if (!same(cmp.keep, k.keep) || !same(cmp.report, k.result.report)) fail('compare of the kept plan differs from the solve');
      }
      const kx = call('xlsx', changed, { ...kp, title: TITLE, earlier: plan });
      const kxf = path.join(tmp, 'kept.xlsx');
      cli('xlsx', cf, kf, '--title', TITLE, '--keep', planFile, '-o', kxf);
      if (!Buffer.from(kx.data).equals(fs.readFileSync(kxf))) fail('workbook with the moved choices differs from the CLI');
      const o = k.other;
      const words = o ? `, or ${o.cost} left out with ${o.keep.moved} moved` : '';
      console.log(`blockplan app: 수강 정정 (6 out, 6 in, 4 changed): ${k.cost} left out with ${kk.moved} of ${kk.earlier} earlier choices moved${words} = CLI solve --keep; check --keep and the workbook too`);
    }
  }

  // the exam week of that plan, with two exams everyone sits and a course without one:
  // draft, bound, solve, check, the workbook and solving again from a timetable = the CLI
  const DAYS = ['7/6(화)', '7/7(수)', '7/8(목)', '7/9(금)', '7/12(월)'];
  const ed = call('exam_draft', project, { plan, days: DAYS, common: ['문학', '영어Ⅰ'], skip: ['정보'] }).meta;
  const edCli = JSON.parse(cli('exam-draft', pf, planFile, '--days', DAYS.join(','), '--common', '문학,영어Ⅰ', '--skip', '정보', '--json'));
  if (ed.error) fail(`exam_draft: ${ed.error}`);
  else {
    if (!same(ed, strip(edCli))) fail('exam_draft differs from the CLI');
    const ids = ed.exam.exams.map((e) => e.id);
    if (ids.includes('정보') || !ids.includes('문학') || ed.exams.find((e) => e.id === '영어Ⅰ')?.takers !== 192) fail(`exam week: ${ids.join(', ')}`);
    const exam = JSON.stringify(ed.exam);
    const ef = path.join(tmp, 'exam.json');
    fs.writeFileSync(ef, exam);
    if (!same(call('exam_bound', exam).meta, strip(JSON.parse(cli('exam-bound', ef, '--json'))))) fail('exam_bound differs from the CLI');
    // two grades as one week (this one and a 3학년 copy with 학번 3xxxx) = the CLI's merge
    const third = exam.replace(/"id":"2/g, '"id":"3');
    const f3 = path.join(tmp, 'exam3.json');
    fs.writeFileSync(f3, third);
    const mw = call('exam_merge', `[${exam},${third}]`, { shared: ['영어Ⅰ'], title: '전교' }).meta;
    if (mw.error) fail(`exam_merge: ${mw.error}`);
    else {
      if (!same(mw, strip(JSON.parse(cli('exam-merge', ef, f3, '--shared', '영어Ⅰ', '--title', '전교', '--json'))))) fail('exam_merge differs from the CLI');
      if (mw.students !== 384 || mw.exams.length !== 2 * ids.length - 1 || mw.renamed.length !== 2 * (ids.length - 1)) fail(`exam_merge: ${mw.students} students, ${mw.exams.length} exams, ${mw.renamed.length} renamed`);
      if (mw.exams.find((e) => e.id === '영어Ⅰ')?.takers !== 384) fail('the shared exam is not one paper for both grades');
    }
    // 1학년 from its list of students (학번 1xxxx), every student sitting the common exams =
    // CLI exam-roster; the school's week drafted at once (with "grades": that list's week and
    // the 3학년 copy, each with its own common exams) = CLI exam-draft and exam-merge
    const roster1 = ['학년,반,번호,이름', ...rows.slice(1).map((r) => ['1', r[1], r[2], r[3]].join(','))].join('\n');
    const rf = path.join(tmp, 'roster1.csv');
    fs.writeFileSync(rf, roster1);
    const COMMON1 = ['공통국어1', '공통수학1', '공통영어1', '한국사1'];
    const r1 = call('exam_roster', new TextEncoder().encode(roster1), { common: COMMON1, days: DAYS }).meta;
    if (r1.error) fail(`exam_roster: ${r1.error}`);
    else {
      if (!same(r1, strip(JSON.parse(cli('exam-roster', rf, '--common', COMMON1.join(','), '--days', DAYS.join(','), '--json'))))) fail('exam_roster differs from the CLI');
      if (r1.roster.students !== 192 || r1.roster.grade !== 1 || r1.exams.some((e) => e.takers !== 192)) fail(`exam_roster: ${JSON.stringify(r1.roster)}`);
      const bare = call('exam_roster', new TextEncoder().encode(roster1), {}).meta;
      const grades = [{ week: bare.exam, common: COMMON1 }, { week: JSON.parse(third), common: ['문학', '영어Ⅰ'], skip: ['정보'] }];
      const sw = call('exam_draft', project, { plan, days: DAYS, common: ['문학', '영어Ⅰ'], skip: ['정보'], grades, shared: ['영어Ⅰ'] }).meta;
      const f1 = path.join(tmp, 'exam1.json');
      fs.writeFileSync(f1, JSON.stringify(r1.exam));
      const swCli = strip(JSON.parse(cli('exam-merge', ef, f1, f3, '--shared', '영어Ⅰ', '--json')));
      if (sw.error) fail(`exam_draft with grades: ${sw.error}`);
      else if (!same(sw, swCli)) fail('exam_draft with grades differs from exam-draft and exam-merge');
      else if (sw.students !== 576 || sw.exams.find((e) => e.id === '영어Ⅰ')?.takers !== 384 || sw.exams.find((e) => e.id === '공통국어1')?.takers !== 192) fail(`the school's week: ${sw.students} students`);
    }
    const es = call('exam_solve', exam, { polls: POLLS }).meta;
    const esCli = JSON.parse(cli('exam-solve', ef, '--polls', String(POLLS), '--json'));
    if (es.error || !es.result) fail(`exam_solve: ${es.error || es.words}`);
    else {
      if (!same(strip(es), strip(esCli))) fail(`exam_solve differs from the CLI: wasm ${es.status}/${es.cost} native ${esCli.status}/${esCli.cost}`);
      const tt = { exams: es.result.timetable };
      const tf = path.join(tmp, 'tt.json');
      fs.writeFileSync(tf, JSON.stringify(tt));
      const ec = call('exam_check', exam, tt).meta;
      if (!same(ec, strip(JSON.parse(cli('exam-check', ef, tf, '--json'))))) fail('exam_check differs from the CLI');
      if (!same(ec, es.result)) fail('check of the timetable differs from the solve report');
      if (!ec.report.feasible) fail(`the timetable breaks ${ec.report.hard} rules`);
      const EXAM_TITLE = '2027학년도 1학기 기말고사';
      const withNotes = { ...tt, title: EXAM_TITLE, notes: [es.words, '두 번째 줄'] };
      const xx = call('exam_xlsx', exam, withNotes);
      const nf2 = path.join(tmp, 'tt-notes.json');
      fs.writeFileSync(nf2, JSON.stringify(withNotes));
      const out2 = path.join(tmp, 'cli-exam.xlsx');
      cli('exam-xlsx', ef, nf2, '-o', out2);
      if (!Buffer.from(xx.data).equals(fs.readFileSync(out2))) fail('exam workbook bytes differ from the CLI');
      if (xx.meta.filename !== `${EXAM_TITLE}.xlsx`) fail(`exam workbook named ${xx.meta.filename}`);
      // the workbook for the proctor app, with the dates of the school days from 7/6
      const withDay = { ...tt, title: EXAM_TITLE, first_day: '2027-07-06' };
      const px = call('exam_proctor', exam, withDay);
      const pf3 = path.join(tmp, 'tt-day.json');
      fs.writeFileSync(pf3, JSON.stringify(tt));
      const out3 = path.join(tmp, 'cli-proctor.xlsx');
      cli('exam-proctor', ef, pf3, '--first-day', '2027-07-06', '--title', EXAM_TITLE, '-o', out3);
      if (px.meta.error) fail(`exam_proctor: ${px.meta.error}`);
      else {
        if (!Buffer.from(px.data).equals(fs.readFileSync(out3))) fail('proctoring workbook bytes differ from the CLI');
        if (px.meta.filename !== `${EXAM_TITLE} 감독 배정 양식.xlsx`) fail(`proctoring workbook named ${px.meta.filename}`);
        if (px.meta.dates.join(',') !== '2027-07-06,2027-07-07,2027-07-08,2027-07-09,2027-07-12') fail(`dates ${px.meta.dates}`);
        if (px.meta.rooms.length !== 8 || px.meta.grades.join() !== '2') fail(`rooms ${px.meta.rooms} grades ${px.meta.grades}`);
        // the days the page names from the same first day are those dates
        const named = px.meta.dates.map((d) => { const [y, m, dd] = d.split('-').map(Number); return `${m}/${dd}(${'일월화수목금토'[new Date(y, m - 1, dd).getDay()]})`; });
        if (named.join() !== DAYS.join()) fail(`dates ${named} are not the days ${DAYS}`);
      }
      const bad = call('exam_proctor', exam, { ...tt, first_day: '2027-02-30' }).meta;
      if (!bad.error || !bad.error.includes('2027-02-30')) fail(`a first day that is no date: ${bad.error}`);
      // its exam rooms, a room for each period in the students' classrooms: the same
      // seating as the CLI's, checked the same, and the workbook by exam room the same bytes
      const SEAT_POLLS = 200;
      const sr = call('exam_rooms', exam, { timetable: tt, mode: 'move', polls: SEAT_POLLS }).meta;
      const srCli = JSON.parse(cli('exam-rooms', ef, tf, '--mode', 'move', '--polls', String(SEAT_POLLS), '--json'));
      if (sr.error || !sr.result) fail(`exam_rooms: ${sr.error || sr.words}`);
      else {
        if (!same(strip(sr), strip(srCli))) fail(`exam_rooms differs from the CLI: wasm ${sr.status}/${sr.cost} native ${srCli.status}/${srCli.cost}`);
        const sf = path.join(tmp, 'seat.json');
        fs.writeFileSync(sf, JSON.stringify(sr.result.seating));
        const src = call('exam_rooms_check', exam, { ...sr.result.seating, timetable: tt }).meta;
        if (!same(src, strip(JSON.parse(cli('exam-rooms-check', ef, tf, sf, '--json'))))) fail('exam_rooms_check differs from the CLI');
        if (!same(src.result.report, sr.result.report)) fail('check of the seating differs from the solve report');
        const sx = call('exam_xlsx', exam, { ...withNotes, seating: sr.result.seating });
        const out4 = path.join(tmp, 'cli-seat.xlsx');
        cli('exam-xlsx', ef, nf2, '--seating', sf, '-o', out4);
        if (sx.meta.error) fail(`exam_xlsx with a seating: ${sx.meta.error}`);
        else {
          if (!Buffer.from(sx.data).equals(fs.readFileSync(out4))) fail('workbook by exam room bytes differ from the CLI');
          if (sx.meta.filename !== `${EXAM_TITLE} 고사실 배정.xlsx` || sx.meta.sheets.length !== 8) fail(`workbook by exam room named ${sx.meta.filename}, ${sx.meta.sheets.length} sheets`);
        }
        // the proctoring workbook of the seating: its rooms period by period, the CLI's bytes
        const sp = call('exam_proctor', exam, { ...withDay, seating: sr.result.seating });
        const out5 = path.join(tmp, 'cli-seat-proctor.xlsx');
        cli('exam-proctor', ef, pf3, '--seating', sf, '--first-day', '2027-07-06', '--title', EXAM_TITLE, '-o', out5);
        if (sp.meta.error) fail(`exam_proctor with a seating: ${sp.meta.error}`);
        else {
          if (!Buffer.from(sp.data).equals(fs.readFileSync(out5))) fail('proctoring workbook of the seating differs from the CLI');
          const uses = sr.result.rooms.reduce((a, r) => a + r.uses.length, 0);
          if (sp.meta.filename !== `${EXAM_TITLE} 감독 배정 양식 (고사실 배정).xlsx` || sp.meta.sheets.join() !== '시험 시간표,교사 명단,고사실 사용,학부모 감독,쓰는 법' || sp.meta.uses !== uses) fail(`proctoring workbook of the seating: ${sp.meta.filename}, ${sp.meta.sheets}, ${sp.meta.uses} room periods (the seating has ${uses})`);
        }
        // its seat charts to print, a chart a room and period: the CLI's bytes
        const sc = call('exam_seatmap', exam, { ...tt, title: EXAM_TITLE, columns: 5, seating: sr.result.seating });
        const out6 = path.join(tmp, 'cli-seatmap.html');
        cli('exam-seatmap', ef, tf, '--seating', sf, '--title', EXAM_TITLE, '--columns', '5', '-o', out6);
        if (sc.meta.error) fail(`exam_seatmap: ${sc.meta.error}`);
        else {
          if (!Buffer.from(sc.data).equals(fs.readFileSync(out6))) fail('seat charts differ from the CLI');
          const periods = sr.result.rooms.reduce((a, r) => a + r.uses.length, 0);
          if (sc.meta.filename !== `${EXAM_TITLE} 좌석 배치도.html` || sc.meta.charts !== periods || sc.meta.mode !== 'move' || sc.meta.columns !== 5) fail(`seat charts: ${sc.meta.filename}, ${sc.meta.charts} charts (the seating has ${periods} room periods), ${sc.meta.mode}, ${sc.meta.columns} columns`);
          const none = call('exam_seatmap', exam, { ...tt }).meta;
          if (!none.error || !none.error.includes('고사실 배정')) fail(`seat charts without a seating: ${none.error}`);
        }
        // each student's slip (개인별 시험 안내), with the room and seat of each period and
        // without a seating: the CLI's bytes
        const students = JSON.parse(exam).students.length;
        for (const seated of [true, false]) {
          const sl = call('exam_slips', exam, { ...tt, title: EXAM_TITLE, ...(seated ? { seating: sr.result.seating } : {}) });
          const out7 = path.join(tmp, `cli-slips-${seated}.html`);
          cli('exam-slips', ef, tf, ...(seated ? ['--seating', sf] : []), '--title', EXAM_TITLE, '-o', out7);
          if (sl.meta.error) fail(`exam_slips: ${sl.meta.error}`);
          else {
            if (!Buffer.from(sl.data).equals(fs.readFileSync(out7))) fail(`slips (seated: ${seated}) differ from the CLI`);
            const html = new TextDecoder().decode(sl.data);
            const slips = html.split('<div class="slip">').length - 1;
            if (sl.meta.filename !== `${EXAM_TITLE} 개인별 시험 안내.html` || sl.meta.mode !== (seated ? 'move' : null) || sl.meta.students + sl.meta.left !== students || slips !== sl.meta.students || html.includes('class="at"') !== seated) fail(`slips (seated: ${seated}): ${sl.meta.filename}, ${sl.meta.mode}, ${sl.meta.students} + ${sl.meta.left} of ${students} students, ${slips} slips`);
          }
        }
        console.log(`blockplan app: exam rooms of that timetable, room by period in the 8 classrooms: ${sr.status}, ${sr.cost} proctors (bound ${sr.lower_bound}), check, the workbook by exam room, the seat charts and the slips = CLI`);
      }
      const again = call('exam_solve', exam, { polls: 500, start: tt.exams }).meta;
      const againCli = JSON.parse(cli('exam-solve', ef, '--polls', '500', '--start', tf, '--json'));
      if (!same(strip(again), strip(againCli))) fail('exam_solve from a timetable differs from the CLI');
      if (again.started !== es.cost || !(again.cost <= es.cost)) fail(`exam_solve from a timetable began at ${again.started}, ended at ${again.cost}; the timetable costs ${es.cost}`);
      console.log(`blockplan app: the exam week of that plan (${ids.length} exams, ${DAYS.length} days of 3 periods, 문학 and 영어Ⅰ for everyone, no exam for 정보): draft, bound, merging it with a 3학년 copy and a 1학년 roster, solve (${es.status}, ${es.cost} over two a day), check, .xlsx, the proctoring workbook and solving again from the timetable = CLI`);
    }
  }
}

// what one change would buy (op_whatif): X's one section of 10 leaves 5 of its 15 out, a
// second section needs a classroom in the block without Y; the same changes, counts, edits
// and plans as the CLI, word after each search, and a change's plan passes the check of the
// project with its edit made
{
  const students = Array.from({ length: 30 }, (_, i) => ({ id: `2${String(i).padStart(4, '0')}`, courses: [i < 15 ? 'X' : 'Z', 'Y'] }));
  const small = { blocks: [{ id: 'A', rooms: 2 }, { id: 'B', rooms: 2 }], courses: [{ id: 'X', max: 10, sections: 1 }, { id: 'Y', max: 30 }, { id: 'Z', max: 30 }], students };
  const text = JSON.stringify(small);
  const sf = path.join(tmp, 'small.json');
  fs.writeFileSync(sf, text);
  const sv = call('solve', text, { polls: 4000 }).meta;
  const plan = { sections: sv.result.plan.sections, dropped: sv.result.plan.dropped };
  const spf = path.join(tmp, 'small-plan.json');
  fs.writeFileSync(spf, JSON.stringify(plan));
  heard = [];
  const wi = call('whatif', text, { plan, polls: 2000 }).meta;
  const wiCli = JSON.parse(cli('whatif', sf, spf, '--polls', '2000', '--json'));
  if (wi.error) fail(`whatif: ${wi.error}`);
  else {
    if (!same(wi, strip(wiCli))) fail('whatif differs from the CLI');
    if (wi.before !== 5 || wi.trials.length !== 3) fail(`whatif: ${wi.before} left out, ${wi.trials.length} changes`);
    if (heard.length !== wi.trials.length + 1 || heard.some((m, i) => m.done !== i + 1 || m.of !== heard.length)) fail(`whatif: heard ${JSON.stringify(heard.map((m) => [m.done, m.of]))}`);
    const best = wi.trials[0];
    if (best.kind !== 'section_room' || best.cost !== 0 || best.gain !== 5 || !best.plan) fail(`whatif: best ${JSON.stringify(best).slice(0, 200)}`);
    const edited = JSON.parse(text);
    for (const part of best.edit) Object.assign(part.course !== undefined ? edited.courses.find((c) => c.id === part.course) : edited.blocks.find((b) => b.id === part.block), part.set);
    const c = call('check', JSON.stringify(edited), best.plan).meta;
    if (c.error || c.report.hard || c.dropped.length !== 0) fail(`whatif: the best change's plan with its edit: ${c.error || JSON.stringify(c.report).slice(0, 200)}`);
    const none = call('whatif', text, {}).meta;
    if (!none.error || !/[가-힣]/.test(none.error)) fail(`whatif without a plan: ${JSON.stringify(none)}`);
    console.log(`blockplan app: what one change would buy on a small school (${wi.before} left out): ${wi.trials.map((t) => `${t.words} → ${t.cost}`).join('; ')} = CLI, word after each of ${heard.length} searches, the best change's plan checks with its edit made`);
  }
}

// special rooms (a rooms rule): 물리학 (20 takers in sections of 10) and 화학 (10) share one
// 과학실 in two blocks, so one of three sections cannot open; the bound, the plan (at most
// one lab section a block), its check and one more 과학실 the same as the CLI
{
  const students = Array.from({ length: 30 }, (_, i) => ({ id: `2${String(i).padStart(4, '0')}`, courses: [i < 20 ? '물리학' : '화학'] }));
  const lab = { blocks: ['A', 'B'], courses: [{ id: '물리학', max: 10 }, { id: '화학', max: 10 }], rules: [{ type: 'rooms', name: '과학실', rooms: 1, courses: ['물리학', '화학'] }], students };
  const text = JSON.stringify(lab);
  const lf = path.join(tmp, 'lab.json');
  fs.writeFileSync(lf, text);
  const lb = call('bound', text).meta;
  if (!same(lb, strip(JSON.parse(cli('bound', lf, '--json'))))) fail('bound with a 과학실 differs from the CLI');
  if (lb.bound.drops !== 10 || !lb.bound.messages.some((m) => /^과학실 1개를 함께 쓰는 물리학, 화학은/.test(m))) fail(`bound with a 과학실: ${JSON.stringify(lb).slice(0, 300)}`);
  const ls = call('solve', text, { polls: 2000 }).meta;
  const lsCli = JSON.parse(cli('solve', lf, '--polls', '2000', '--json'));
  if (ls.error) fail(`solve with a 과학실: ${ls.error}`);
  else {
    if (!same(strip(ls), strip(lsCli))) fail('solve with a 과학실 differs from the CLI');
    const plan = { sections: ls.result.plan.sections, dropped: ls.result.plan.dropped };
    const perBlock = ['A', 'B'].map((b) => plan.sections.filter((x) => x.block === b).length);
    if (ls.cost !== 10 || perBlock.some((n) => n > 1)) fail(`solve with a 과학실: ${ls.cost} left out, lab sections per block ${perBlock}`);
    const lpf = path.join(tmp, 'lab-plan.json');
    fs.writeFileSync(lpf, JSON.stringify(plan));
    const lc = call('check', text, plan).meta;
    if (!same(lc, strip(JSON.parse(cli('check', lf, lpf, '--json'))))) fail('check with a 과학실 differs from the CLI');
    const over = { sections: [...plan.sections.map((x) => ({ ...x, students: [] })), { course: '화학', block: plan.sections[0].block, students: [] }], dropped: [] };
    const bad = call('check', text, over).meta;
    if (!bad.report.violations.some((v) => v.kind === 'special_rooms' && /과학실을 쓰는 반 2개, 과학실 1개보다 많음/.test(v.message))) fail(`two lab sections in a block not reported: ${JSON.stringify(bad.report).slice(0, 300)}`);
    const wi = call('whatif', text, { plan, polls: 2000 }).meta;
    if (wi.error) fail(`whatif with a 과학실: ${wi.error}`);
    else {
      if (!same(wi, strip(JSON.parse(cli('whatif', lf, lpf, '--polls', '2000', '--json'))))) fail('whatif with a 과학실 differs from the CLI');
      const best = wi.trials[0];
      if (best.kind !== 'lab' || best.words !== '과학실 하나 더 (1개 → 2개)' || best.cost !== 0) fail(`whatif with a 과학실: best ${JSON.stringify(best).slice(0, 200)}`);
      const edited = JSON.parse(text);
      for (const part of best.edit) Object.assign(edited.rules.find((r) => r.type === 'rooms' && r.name === part.rule), part.set);
      const c = call('check', JSON.stringify(edited), best.plan).meta;
      if (c.error || c.report.hard || c.dropped.length !== 0) fail(`whatif with a 과학실: the plan with two 과학실: ${c.error || JSON.stringify(c.report).slice(0, 200)}`);
    }
    console.log(`blockplan app: 물리학 and 화학 sharing one 과학실: bound ${lb.bound.drops}, plan ${ls.cost} left out with lab sections per block ${perBlock.join(', ')}, check (two in a block reported) and '${wi.trials?.[0]?.words}' → ${wi.trials?.[0]?.cost} = CLI`);
  }
}

// a part-time teacher: 김 teaches X but comes on A's and B's days only, and X may meet in B
// or C; the five who are free for X only in C are left out. The bound (naming 김's blocks, and
// that 김 can take one section of X), the plan, its check (a section of 김's in C reported) and
// 김 coming on C's day too the same as the CLI
{
  const students = Array.from({ length: 15 }, (_, i) => ({ id: `2${String(i).padStart(4, '0')}`, courses: i < 10 ? ['X', 'Y', 'V'] : ['X', 'Y', 'W'] }));
  const school = {
    blocks: ['A', 'B', 'C'],
    courses: [{ id: 'X', max: 10, sections: { min: 1, max: 2 }, blocks: ['B', 'C'] }, { id: 'Y', blocks: ['A'] }, { id: 'W', blocks: ['B'] }, { id: 'V', blocks: ['C'] }],
    teachers: [{ id: '김', courses: ['X'], max: 2, blocks: ['A', 'B'] }],
    students,
  };
  const text = JSON.stringify(school);
  const tf = path.join(tmp, 'part-time.json');
  fs.writeFileSync(tf, text);
  const tb = call('bound', text).meta;
  if (!same(tb, strip(JSON.parse(cli('bound', tf, '--json'))))) fail('bound with a part-time teacher differs from the CLI');
  const staffWords = '김이 맡는 X은(는) 반을 1개까지 열 수 있는데 (김 B 블록에만 와서 1개), 신청 인원대로 열려면 반이 2개 필요해요. 반 1개를 줄이면 가장 적게 빠지는 경우에도 5명이 빠져요 (X 반 2→1개 5명)';
  const tm = tb.bound.messages;
  if (tb.bound.drops !== 5 || tm.length !== 6 || !tm.slice(0, 5).every((m) => /X은\(는\) 교사가 올 수 있는 B 블록에만\)$/.test(m)) || tm[5] !== staffWords) fail(`bound with a part-time teacher: ${JSON.stringify(tb.bound).slice(0, 600)}`);
  const ts = call('solve', text, { polls: 2000 }).meta;
  if (ts.error) fail(`solve with a part-time teacher: ${ts.error}`);
  else {
    if (!same(strip(ts), strip(JSON.parse(cli('solve', tf, '--polls', '2000', '--json'))))) fail('solve with a part-time teacher differs from the CLI');
    const plan = { sections: ts.result.plan.sections, dropped: ts.result.plan.dropped };
    if (ts.cost !== 5 || plan.sections.some((x) => x.teacher === '김' && x.block === 'C')) fail(`solve with a part-time teacher: ${ts.cost} left out, ${JSON.stringify(plan.sections)}`);
    const tpf = path.join(tmp, 'part-time-plan.json');
    fs.writeFileSync(tpf, JSON.stringify(plan));
    const tc = call('check', text, plan).meta;
    if (!same(tc, strip(JSON.parse(cli('check', tf, tpf, '--json'))))) fail('check with a part-time teacher differs from the CLI');
    const away = { sections: plan.sections.map((x) => (x.course === 'X' ? { ...x, block: 'C' } : x)), dropped: plan.dropped };
    const bad = call('check', text, away).meta;
    if (!bad.report.violations.some((v) => v.kind === 'teacher_away' && /김은 C 블록에 올 수 없음 \(올 수 있는 블록: A, B\)/.test(v.message))) fail(`a section in a block its teacher does not come to not reported: ${JSON.stringify(bad.report).slice(0, 300)}`);
    const wi = call('whatif', text, { plan, polls: 2000 }).meta;
    if (wi.error) fail(`whatif with a part-time teacher: ${wi.error}`);
    else {
      if (!same(wi, strip(JSON.parse(cli('whatif', tf, tpf, '--polls', '2000', '--json'))))) fail('whatif with a part-time teacher differs from the CLI');
      const best = wi.trials[0];
      if (best.kind !== 'come' || best.words !== '김 C 블록에도 수업 (A, B → A, B, C)' || best.cost !== 0) fail(`whatif with a part-time teacher: best ${JSON.stringify(best).slice(0, 200)}`);
      const edited = JSON.parse(text);
      for (const part of best.edit) Object.assign(edited.teachers.find((t) => t.id === part.teacher), part.set);
      const c = call('check', JSON.stringify(edited), best.plan).meta;
      if (c.error || c.report.hard || c.dropped.length !== 0) fail(`whatif with a part-time teacher: the plan with 김 on C's day: ${c.error || JSON.stringify(c.report).slice(0, 200)}`);
    }
    console.log(`blockplan app: a part-time teacher (김 on A's and B's days): bound ${tb.bound.drops}, plan ${ts.cost} left out, check (a section of 김's in C reported) and '${wi.trials?.[0]?.words}' → ${wi.trials?.[0]?.cost} = CLI`);
  }
}

// a week the annealing phase works on (courses that run in two blocks: no timetable gives
// everyone two exams a day), the same answer in WebAssembly as natively for a poll budget
{
  let seed = 7;
  const rnd = (n) => { seed = (seed * 1103515245 + 12345) >>> 0; return ((seed >>> 8) % n); };
  const offer = Array.from({ length: 6 }, (_, b) => ['A', 'B', 'C', 'D'].map((c) => `과목${b}${c}`));
  for (let b = 0; b < 3; b++) offer[b + 1].push(offer[b][0]);
  const students = Array.from({ length: 300 }, (_, s) => {
    const mine = [];
    for (const list of offer) {
      const open = list.filter((c) => !mine.includes(c));
      const w = open.map((c) => (c.endsWith('A') ? 3 : 1));
      let r = rnd(w.reduce((a, x) => a + x, 0)), k = 0;
      while (r >= w[k]) r -= w[k++];
      mine.push(open[k]);
    }
    return { id: `2${String(Math.floor(s / 30) + 1).padStart(2, '0')}${String((s % 30) + 1).padStart(2, '0')}`, exams: [...mine, '문학', '영어Ⅰ'] };
  });
  const exams = [...new Set(students.flatMap((x) => x.exams))].sort().map((id) => ({ id }));
  const week = JSON.stringify({ title: '두 블록에 열린 과목', days: [1, 2, 3, 4].map((d) => ({ name: `${d}일차`, periods: 3 })), max_per_day: 3, easy_per_day: 2, exams, students });
  const wf = path.join(tmp, 'spread.json');
  fs.writeFileSync(wf, week);
  const ws = call('exam_solve', week, { polls: 1500 }).meta;
  const ns = JSON.parse(cli('exam-solve', wf, '--polls', '1500', '--json'));
  if (ws.error || !ws.result) fail(`exam_solve on the spread week: ${ws.error || ws.words}`);
  else if (!same(strip(ws), strip(ns))) fail(`exam_solve on the spread week differs from the CLI: wasm ${ws.status}/${ws.cost} native ${ns.status}/${ns.cost}`);
  else console.log(`blockplan app: a week with courses in two blocks (300 students, 26 exams, 12 periods): annealing reaches ${ws.cost} over two a day (lower bound ${ws.lower_bound}) = CLI, the same timetable`);
}

// wcnf and errors
const wc = call('wcnf', project, {});
const wtext = new TextDecoder().decode(wc.data);
if (!wtext.startsWith('c ') || !wtext.includes(`${wc.meta.vars}`)) fail('wcnf header: ' + wtext.slice(0, 80));
if (wtext.split('\n').filter((l) => /^(h|\d)/.test(l)).length !== wc.meta.hard + wc.meta.soft) fail('wcnf clause count');
const noDays = JSON.stringify({ days: [], exams: [], students: [] });
for (const [op, input, opts] of [['import', '', {}], ['import', 'PK\u0003\u0004broken', {}], ['bound', '{', {}], ['solve', '{"blocks": []}', {}], ['check', project, { sections: [{ course: '없는 과목', block: 'A' }] }], ['xlsx', 'null', {}],
  ['exam_draft', '{', {}], ['exam_draft', project, { grades: [{ common: ['국어'] }] }], ['exam_roster', 'a,b', {}], ['exam_merge', '[]', {}], ['exam_bound', noDays, {}], ['exam_solve', '[]', {}], ['exam_check', noDays, { exams: [{ exam: '없는 과목', day: '월', period: 1 }] }], ['exam_xlsx', 'null', {}], ['exam_proctor', 'null', {}], ['exam_rooms', 'null', {}], ['exam_rooms_check', 'null', {}], ['exam_seatmap', 'null', {}], ['exam_slips', 'null', {}], ['group_blocks', 'null', {}], ['group_blocks', project, {}], ['compare', project, {}], ['compare', 'null', { plan: { sections: [] }, earlier: { sections: [] } }]]) {
  const r = call(op, input, opts).meta;
  if (!r.error) fail(`${op} on bad input should answer {"error"}`);
  else if (!/[가-힣]/.test(r.error)) fail(`${op}: the error is not in Korean: ${r.error}`);
}
if (progressCalls === 0) fail('no progress reports reached the host');

// time limit: a clock-bounded solve ends on time
if (process.env.BLOCKPLAN_TIMING !== '0') {
  const t = performance.now();
  const r = call('solve', project, { seconds: 2 }).meta;
  const el = performance.now() - t;
  if (el > 3500) fail(`a 2 s limit took ${el.toFixed(0)} ms`);
  console.log(`blockplan app: example school with a 2 s limit: ${r.status}, ${r.cost} left out, ended after ${(el / 1000).toFixed(2)} s, wasm memory ${ex.memory.buffer.byteLength >> 20} MB`);
}
fs.rmSync(tmp, { recursive: true, force: true });
if (fails) { console.error(`blockplan app: ${fails} failures`); process.exit(1); }
console.log('blockplan app: the engine in dist/blockplan.html matches the CLI');
