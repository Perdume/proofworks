{
// The engine (crates/proctor as WebAssembly, zlib-deflated and base64, filled in by build.py)
// runs in a Web Worker so a long search does not freeze the page; where a worker cannot
// start, it runs here.
const WASM_DEFLATE_B64 = '__WASM_B64__';
const SAMPLE = __SAMPLE__;
const $ = (id) => document.getElementById(id);
const esc = (s) => String(s ?? '').replace(/[&<>"']/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' })[c]);
const enc = new TextEncoder();
const num = (n) => Number(n).toLocaleString('ko-KR');

// ---- the engine
let engine = null, worker = null, module_ = null;
async function getEngine() {
  if (engine) return engine;
  if (!module_) {
    const z = Uint8Array.from(atob(WASM_DEFLATE_B64), (c) => c.charCodeAt(0));
    const bin = await new Response(new Blob([z]).stream().pipeThrough(new DecompressionStream('deflate'))).arrayBuffer();
    module_ = await WebAssembly.compile(bin);
  }
  engine = await startWorker(module_).catch(() => null);
  if (!engine) {
    const inst = await WebAssembly.instantiate(module_, {});
    engine = { call: async (op, bytes, opts) => proctorCall(inst.exports, op, bytes, opts), local: true };
  }
  return engine;
}
function stopEngine() {
  if (worker) { worker.terminate(); worker = null; }
  engine = null;
}
function startWorker(mod) {
  return new Promise((resolve, reject) => {
    const src = proctorCall.toString() + `
let ex = null;
onmessage = async (e) => {
  const m = e.data;
  if (m.module) {
    try { ex = (await WebAssembly.instantiate(m.module, {})).exports; postMessage({ ready: true }); }
    catch (err) { postMessage({ failed: String(err) }); }
    return;
  }
  try { const r = proctorCall(ex, m.op, m.bytes, m.opts); postMessage({ id: m.id, meta: r.meta, data: r.data }, [r.data.buffer]); }
  catch (err) { postMessage({ id: m.id, error: String(err) }); }
};`;
    let w;
    try { w = new Worker(URL.createObjectURL(new Blob([src], { type: 'text/javascript' }))); } catch (e) { reject(e); return; }
    const waiting = new Map();
    let n = 0;
    const timer = setTimeout(() => reject(new Error('worker timeout')), 8000);
    w.onerror = (e) => { clearTimeout(timer); reject(e); };
    w.onmessage = (e) => {
      const m = e.data;
      if (m.ready) {
        clearTimeout(timer);
        worker = w;
        resolve({ call: (op, bytes, opts) => new Promise((ok, bad) => { const id = ++n; waiting.set(id, { ok, bad }); w.postMessage({ id, op, bytes, opts }, [bytes.buffer]); }), cancel: () => { for (const p of waiting.values()) p.bad(new Error('stopped')); waiting.clear(); } });
        return;
      }
      if (m.failed) { clearTimeout(timer); reject(new Error(m.failed)); return; }
      const p = waiting.get(m.id); waiting.delete(m.id);
      if (!p) return;
      // a trap (out of memory) leaves the instance unusable: start a fresh one next time
      if (m.error) { p.bad(new Error(m.error)); stopEngine(); } else p.ok({ meta: m.meta, data: m.data });
    };
    w.postMessage({ module: mod });
  });
}
async function call(op, input, opts) {
  const eng = await getEngine();
  const bytes = typeof input === 'string' ? enc.encode(input) : input instanceof Uint8Array ? input.slice() : enc.encode(JSON.stringify(input));
  const r = await eng.call(op, bytes, opts || {});
  if (r.meta && r.meta.error) throw new Error(r.meta.error);
  return r;
}

// ---- saving: the artifact viewer's downloads capability, else a plain download link
let downloads;
const dlReady = (async () => { try { downloads = await window.claude?.use?.('downloads'); } catch { downloads = null; } })();
async function save(name, bytes, mime) {
  const blob = new Blob([bytes], { type: mime || 'application/octet-stream' });
  if (window.claude?.use) {
    await Promise.race([dlReady, new Promise((r) => setTimeout(r, 1500))]);
    if (downloads) { await downloads.save({ filename: name, data: blob }); return; }
  }
  const a = document.createElement('a');
  a.href = URL.createObjectURL(blob);
  a.download = name;
  document.body.append(a);
  a.click();
  setTimeout(() => { URL.revokeObjectURL(a.href); a.remove(); }, 4000);
}

// ---- state
const DEFAULT_TIMES = { 1: ['09:00', '09:50'], 2: ['10:10', '11:00'], 3: ['11:20', '12:10'], 4: ['12:30', '13:20'], 5: ['14:10', '15:00'], 6: ['15:20', '16:10'] };
const newSeed = () => crypto.getRandomValues(new Uint32Array(1))[0];
const S = {
  exams: [], teachers: [], parents: [], rooms: [], halls: [], times: { ...DEFAULT_TIMES }, year: new Date().getFullYear(), title: '',
  rules: { own_subject: 'slot', homeroom: true, max_per_day: 2, max_consecutive: 2 },
  soft: { edge: true, hall: true, role: true, repeat: true },
  seed: newSeed(), locks: [], info: null, pre: null, result: null, duties: null, check: null, tab: 'teacher', pasteKind: 'timetable', running: false,
  // 바뀐 곳만 고치기: the problem of the timetable on screen, the timetable handed out (kept
  // when the data changes) and the posts changed from it
  shown: null, base: null, changes: null,
};

function problem(extra) {
  const w = { edge: S.soft.edge ? 20 : 0, hall: S.soft.hall ? 10 : 0, role: S.soft.role ? 3 : 0, repeat: S.soft.repeat ? 5 : 0 };
  return {
    title: S.title, year: S.year, exams: S.exams, times: S.times, rooms: S.rooms, halls: S.halls,
    teachers: S.teachers.map((t) => ({ name: t.name, subjects: t.subjects, homeroom: t.homeroom, reduce: t.reduce, off: t.off, ...(String(t.prior ?? '').trim() ? { prior: t.prior } : {}) })),
    ...(S.parents.length ? { parents: S.parents.map((x) => ({ name: x.name, child: x.child, available: x.available, duties: x.duties })) } : {}),
    rules: { ...S.rules }, weights: w, locks: S.locks, seed: S.seed, ...extra,
  };
}

// ---- step 1: data in
function teacherRow(t) {
  return { name: String(t.name || '').trim(), subjects: Array.isArray(t.subjects) ? t.subjects : String(t.subjects || '').split(/[,/·]/).map((x) => x.trim()).filter(Boolean),
    homeroom: String(t.homeroom || ''), reduce: String(t.reduce ?? ''), off: Array.isArray(t.off) ? t.off.join(', ') : String(t.off || ''), prior: String(t.prior ?? '') };
}
/** A parent proctor (학부모 감독): 부감독 only, never in a room where their child's class sits. */
function parentRow(x) {
  const s = (v) => (Array.isArray(v) ? v.join(', ') : String(v ?? '').trim());
  return { name: s(x.name), child: s(x.child ?? x.class), available: s(x.available ?? x.come), duties: s(x.duties ?? x.count) };
}
function setData(d, note) {
  keepBase();
  if (d.exams && d.exams.length) {
    S.exams = d.exams.map((e) => ({ day: e.day, period: e.period, grade: e.grade, subject: e.subject, ...(e.start ? { start: e.start } : {}), ...(e.end ? { end: e.end } : {}) }));
    for (const e of S.exams) if (e.start) S.times[e.period] = [e.start, e.end || S.times[e.period]?.[1] || ''];
    const y = S.exams.map((e) => /^(\d{4})-/.exec(e.day)).find(Boolean);
    if (y) S.year = +y[1];
  }
  if (d.times) for (const [k, v] of Object.entries(d.times)) S.times[k] = v;
  if (d.teachers && d.teachers.length) S.teachers = d.teachers.map(teacherRow).filter((t) => t.name);
  if (d.parents && d.parents.length) S.parents = d.parents.map(parentRow).filter((x) => x.name);
  // a seating's rooms (고사실 사용) carry their use period by period
  if (d.rooms && d.rooms.length) S.rooms = d.rooms.map((r) => ({ name: r.name, grade: r.grade ?? 0, chief: r.chief ?? 1, assistant: r.assistant ?? 0, ...(Array.isArray(r.uses) ? { uses: r.uses } : {}) }));
  if (d.halls && (d.halls.length || (d.rooms && d.rooms.length))) S.halls = d.halls.map((h) => ({ name: h.name, grades: h.grades || [], count: h.count ?? 1 }));
  if (d.rules) S.rules = { ...S.rules, ...d.rules };
  if (d.title) S.title = d.title;
  if (d.year) S.year = d.year;
  if (!S.rooms.length && S.exams.length) autoRooms();
  S.locks = []; S.result = null; S.duties = null;
  $('out').hidden = true;
  const st = $('data-status');
  st.className = 'status';
  st.textContent = note || '';
  syncRuleInputs();
  renderData();
  schedulePrepare();
}
/** Rooms from the homerooms in the teacher list (1-1 .. 1-n for each grade with exams). */
function autoRooms() {
  const grades = [...new Set(S.exams.map((e) => +e.grade))].sort((a, b) => a - b);
  const most = {};
  for (const t of S.teachers) {
    const m = /^(\d+)\D+(\d+)/.exec(t.homeroom);
    if (m) most[+m[1]] = Math.max(most[+m[1]] || 0, +m[2]);
  }
  S.rooms = [];
  for (const g of grades) for (let c = 1; c <= (most[g] || 0); c++) S.rooms.push({ name: `${g}-${c}`, grade: g, chief: 1, assistant: 0 });
}
async function takeFiles(files) {
  const st = $('data-status');
  st.className = 'status';
  st.textContent = '읽는 중…';
  const got = { exams: [], teachers: [], rooms: [], halls: [], parents: [] };
  const found = [], warns = [];
  try {
    for (const f of files) {
      const bytes = new Uint8Array(await f.arrayBuffer());
      const work = workOf(bytes);
      if (work) { await openWork(work, f.name); return; }
      const r = await call('read', bytes, {});
      // files dropped together add up: a timetable and rooms for each grade, a teacher list
      for (const k of Object.keys(got)) got[k].push(...(r.meta[k] || []));
      for (const x of r.meta.found) found.push(`${x.sheet ? `'${x.sheet}'` : f.name}: ${kindWord(x.kind)} ${x.rows}줄`);
      warns.push(...r.meta.warnings);
    }
    const once = (list, key) => { const seen = new Set(); return list.filter((x) => { const k = key(x); return !seen.has(k) && seen.add(k); }); };
    got.exams = once(got.exams, (e) => [e.day, e.period, e.grade, e.subject].join('\u0001'));
    got.rooms = once(got.rooms, (x) => x.name);
    got.halls = once(got.halls, (x) => x.name);
    got.parents = once(got.parents, (x) => [x.name, x.child, x.available, x.duties].join('\u0001'));
    setData(got, `읽었어요 · ${found.join(' · ')}${warns.length ? ` · 참고: ${warns.slice(0, 3).join(' / ')}` : ''}`);
  } catch (e) {
    st.className = 'status err';
    st.textContent = String(e.message || e);
  }
}
/** A saved work file (getWork), or null. */
function workOf(bytes) {
  if (bytes[0] !== 0x7b) return null;
  try {
    const j = JSON.parse(new TextDecoder().decode(bytes));
    if (j && j.proctor === 1 && j.problem) return j;
    // the command line's PROBLEM.json
    return j && Array.isArray(j.exams) && Array.isArray(j.teachers) ? { proctor: 1, problem: j } : null;
  } catch { return null; }
}
async function openWork(w, name) {
  const p = w.problem;
  S.times = { ...DEFAULT_TIMES };
  S.parents = [];
  S.duties = null; S.base = null;
  setData({ exams: p.exams || [], times: p.times, teachers: p.teachers || [], parents: p.parents || [], rooms: p.rooms || [], halls: p.halls || [], rules: p.rules, title: w.title || p.title, year: p.year }, '');
  const wt = p.weights || {};
  for (const k of ['edge', 'hall', 'role', 'repeat']) S.soft[k] = wt[k] === undefined || wt[k] > 0;
  if (p.seed !== undefined) S.seed = p.seed;
  syncRuleInputs();
  clearTimeout(prepTimer);
  await prepare();
  $('title').value = S.title;
  const st = $('data-status');
  if (!S.info) return;
  if (!Array.isArray(w.duties) || !w.duties.length) { st.textContent = `작업 파일 ${name}을(를) 열었어요`; return; }
  S.duties = w.duties.map((d) => ({ slot: d.slot, place: d.place, role: d.role, teacher: d.teacher }));
  S.locks = (p.locks || []).map((d) => ({ ...d }));
  S.result = { status: 'assigned', duties: S.duties };
  S.shown = problem(); S.changes = null;
  await recheck();
  $('out').hidden = false; $('result-body').hidden = false;
  $('headline').textContent = `${w.saved ? w.saved.slice(0, 10) + '에 ' : ''}저장한 배정을 열었어요`;
  $('facts').innerHTML = `<li class="info"><span class="mk">·</span><span>${S.check?.ok ? '이 배정은 지금 규칙을 모두 지켜요' : '이 배정에 지금 규칙과 맞지 않는 칸이 있어요(아래 목록)'}</span></li>`;
  renderTech({ stats: {} });
  st.textContent = `작업 파일 ${name}을(를) 열었어요: 시간표, 명단${S.parents.length ? `, 학부모 ${S.parents.length}명` : ''}, 규칙, 배정${S.locks.length ? `, 고정 ${S.locks.length}칸` : ''}`;
}
const ROLE_ORDER = ['chief', 'assistant', 'hall']; // 정감독 first in a room's cell
const kindWord = (k) => ({ timetable: '시험 시간표', teachers: '교사 명단', rooms: '고사실', uses: '고사실 사용', parents: '학부모 감독' })[k] || k;
/** The object particle after a word: 을 after a final consonant (명단을), 를 after a vowel (시간표를). */
const objectOf = (w) => { const c = w.charCodeAt(w.length - 1) - 0xac00; return w + (c >= 0 && c < 11172 && c % 28 ? '을' : '를'); };
/** The rooms come from a seating: each room has its own exams and posts period by period. */
const seated = () => S.rooms.some((r) => Array.isArray(r.uses));
async function takePaste() {
  const text = $('paste').value;
  if (!text.trim()) return;
  const st = $('data-status');
  try {
    const r = await call('read', text, { kind: S.pasteKind });
    const m = r.meta;
    setData({ exams: m.exams, teachers: m.teachers, rooms: m.rooms, halls: m.halls, parents: m.parents }, `붙여넣은 ${objectOf(kindWord(S.pasteKind))} 읽었어요${m.warnings.length ? ` · 참고: ${m.warnings.slice(0, 3).join(' / ')}` : ''}`);
    $('paste').value = '';
  } catch (e) {
    st.className = 'status err';
    st.textContent = String(e.message || e);
  }
}
// ---- 지난 감독: duties in earlier exams this year, from those exams' files
const nameKey = (n) => String(n || '').replace(/\s+/g, '');
/** `3`, `3번`, `1+2` -> 3; blank -> null (as the engine reads 지난 감독). */
function priorNum(v) {
  const t = String(v ?? '').trim();
  if (!t || t === '-') return null;
  if (t === '없음') return 0;
  const n = t.split('+').reduce((a, x) => a + parseFloat(x.trim().replace(/[번회]$/, '')), 0);
  return Number.isFinite(n) && n >= 0 ? n : null;
}
/** Each teacher's duties up to and with an earlier exam, by name: from its work file (지난
 * 감독 as counted then, a blank as the others' average, and its duties) or this tool's
 * workbook (누적, or 합계 when it had none; a teacher list's 지난 감독 alike). */
async function yearOf(f) {
  const bytes = new Uint8Array(await f.arrayBuffer());
  const work = workOf(bytes), out = new Map();
  if (work) {
    const p = work.problem, ts = p.teachers || [];
    let before = [];
    if (ts.some((t) => priorNum(t.prior) !== null)) before = (await call('prepare', { ...p, locks: [] })).meta.teachers.map((t) => t.prior || 0);
    ts.forEach((t, i) => out.set(nameKey(t.name), before[i] || 0));
    for (const d of work.duties || []) if (d.teacher < ts.length) { const k = nameKey(ts[d.teacher].name); out.set(k, out.get(k) + 1); }
    return { map: out, chained: before.length > 0 };
  }
  const r = await call('read', bytes, { kind: 'teachers' });
  for (const t of r.meta.teachers || []) {
    const v = priorNum(t.prior);
    // a parent's row of the timetable (과목 학부모) is no teacher's
    if (v !== null && !(t.subjects.length === 1 && t.subjects[0] === '학부모')) out.set(nameKey(t.name), (out.get(nameKey(t.name)) || 0) + v);
  }
  return { map: out, chained: false };
}
async function takePrior(files) {
  const st = $('prior-status');
  st.className = 'status';
  st.textContent = '읽는 중…';
  try {
    const sum = new Map();
    let chained = false;
    for (const f of files) {
      const y = await yearOf(f);
      if (!y.map.size) throw new Error(`${f.name}에서 선생님별 감독 횟수를 찾지 못했어요. 이 도구로 짠 작업 파일(.json)이나 엑셀, 또는 '지난 감독' 열이 있는 명단을 골라 주세요`);
      chained ||= y.chained;
      for (const [k, v] of y.map) sum.set(k, (sum.get(k) || 0) + v);
    }
    // the file says it all: a teacher it does not name is new (counted as the others' average)
    const blank = [];
    let got = 0;
    for (const t of S.teachers) {
      const v = sum.get(nameKey(t.name));
      if (v === undefined) { t.prior = ''; blank.push(t.name); } else { t.prior = String(Math.round(v * 100) / 100); got++; }
    }
    const gone = [...sum.keys()].filter((k) => !S.teachers.some((t) => nameKey(t.name) === k)).length;
    renderData();
    invalidate();
    st.textContent = `파일 ${files.length}개에서 선생님 ${got}명의 지난 감독을 넣었어요` +
      (blank.length ? ` · 파일에 없는 ${blank.length}명(${blank.slice(0, 3).join(', ')}${blank.length > 3 ? ' 등' : ''})은 다른 선생님 평균으로 쳐요` : '') +
      (gone ? ` · 명단에 없는 ${gone}명은 뺐어요` : '') +
      (chained && files.length > 1 ? ' · 참고: 지난 감독을 넣고 짠 파일은 그 전 고사까지 이미 셌어요. 그 전 고사 파일을 함께 고르면 두 번 세요' : '');
  } catch (e) {
    st.className = 'status err';
    st.textContent = String(e.message || e);
  }
}
const PASTE_HINT = {
  timetable: '엑셀에서 날짜·교시·1학년·2학년… 열을 제목 줄과 함께 복사해 붙여넣으세요.\n예) 날짜	교시	1학년	2학년\n12/15	1	국어	수학',
  teachers: '엑셀에서 이름·과목·담임·감면·제외(·지난 감독) 열을 제목 줄과 함께 복사해 붙여넣으세요.\n예) 이름	과목	담임	감면	제외\n김하늘	국어	1-1		12/16',
  rooms: '고사실·학년·정감독·부감독 열을 붙여넣으세요. 이름에 "복도"가 들어간 줄은 복도 감독이에요.\n예) 고사실	학년	정감독	부감독\n1-1	1	1	0',
  parents: '이름·자녀 반·올 수 있는 날짜·교시·횟수 열을 제목 줄과 함께 붙여넣으세요. 학부모는 부감독만 맡고 자녀 반 학생이 있는 고사실은 맡지 않아요. 횟수를 비우면 오는 시간마다 맡아요.\n예) 이름	자녀 반	올 수 있는 날짜·교시	횟수\n김민지	1-3	12/15 1,2교시	1',
};

/** The exams grade g sits in slot s: "국어", or "물리학Ⅰ, 화학Ⅰ" for electives. */
const examsOf = (s, g) => s.exams.filter((x) => x[0] === g).map((x) => x[1]).join(', ');
function renderData() {
  const has = S.exams.length > 0 || S.teachers.length > 0;
  $('data-cards').hidden = !has;
  $('step-rules').hidden = !(S.exams.length && S.teachers.length && (S.rooms.length || S.halls.length));
  if (!has) return;
  // timetable
  const days = [...new Set(S.exams.map((e) => e.day))];
  const grades = [...new Set(S.exams.map((e) => +e.grade))].sort((a, b) => a - b);
  const slots = [...new Set(S.exams.map((e) => `${e.day}\u0001${e.period}`))];
  $('sum-exams').innerHTML = S.exams.length
    ? `${days.length}일 · ${slots.length}개 교시 · ${grades.map((g) => `${g}학년`).join(', ')} · 시험 ${S.exams.length}개`
    : '<span class="w">아직 없어요. 양식의 \'시험 시간표\' 시트나 붙여넣기로 넣어 주세요</span>';
  const info = S.info;
  if (info) {
    $('exam-table').innerHTML = `<thead><tr><th>날짜</th><th>교시</th><th>시간</th>${grades.map((g) => `<th>${g}학년</th>`).join('')}<th>감독 자리</th></tr></thead><tbody>` +
      info.slots.map((s) => `<tr><td>${esc(info.days[s.day].label)}</td><td>${s.period}교시</td><td>${esc(s.start || '')}${s.end ? '~' + esc(s.end) : ''}</td>${grades.map((g) => `<td>${esc(examsOf(s, g))}</td>`).join('')}<td>${s.posts}</td></tr>`).join('') + '</tbody>';
  }
  // teachers
  const red = S.teachers.filter((t) => +String(t.reduce).replace(/[^\d.]/g, '') > 0).length;
  const off = S.teachers.filter((t) => t.off.trim()).length;
  const hr = S.teachers.filter((t) => t.homeroom.trim()).length;
  const pr = S.teachers.filter((t) => t.prior.trim()).length;
  $('sum-teachers').innerHTML = (S.teachers.length
    ? `${S.teachers.length}명 · 담임 ${hr}명 · 감면 ${red}명 · 빠지는 날 있는 분 ${off}명${pr ? ` · 지난 감독 ${pr}명` : ''}`
    : '<span class="w">아직 없어요. 양식의 \'교사 명단\' 시트나 붙여넣기로 넣어 주세요</span>') +
    (S.parents.length ? ` · 학부모 ${S.parents.length}명` : '');
  // parent proctors: when they come and how many duties (부감독 only)
  const need = info ? info.teachers.filter((t) => t.parent).reduce((a, t) => a + t.need, 0) : 0;
  $('sum-parents').textContent = S.parents.length ? `${S.parents.length}명${info ? ` · 부감독 ${need}자리` : ''}` : '없음';
  // 지난 감독: how many have theirs, a blank counted as the others' average
  const avg = info?.teachers.find((t) => t.prior_avg && t.reduce === 0);
  $('sum-prior').textContent = pr ? `${pr}명${pr < S.teachers.length ? ` · 빈 칸 ${S.teachers.length - pr}명은 평균${avg ? ` ${avg.prior}번` : ''}으로` : ''}` : '넣지 않음';
  $('prior-clear').hidden = !pr;
  $('parent-rows').innerHTML = S.parents.map((x, i) => `<tr data-i="${i}">
    <td><input data-k="name" value="${esc(x.name)}" aria-label="학부모 이름"></td>
    <td><input data-k="child" value="${esc(x.child)}" aria-label="자녀 반" class="n" placeholder="예: 1-3"></td>
    <td><input data-k="available" value="${esc(x.available)}" aria-label="올 수 있는 날짜·교시" placeholder="비우면 언제나 · 예: 12/15 1,2교시"></td>
    <td><input data-k="duties" value="${esc(x.duties)}" aria-label="맡을 횟수" class="n" placeholder="전부"></td>
    <td><button type="button" class="x" data-del="${i}" aria-label="${esc(x.name)} 빼기">✕</button></td></tr>`).join('');
  $('teacher-rows').innerHTML = S.teachers.map((t, i) => `<tr data-i="${i}">
    <td><input data-k="name" value="${esc(t.name)}" aria-label="이름"></td>
    <td><input data-k="subjects" value="${esc(t.subjects.join(', '))}" aria-label="과목"></td>
    <td><input data-k="homeroom" value="${esc(t.homeroom)}" aria-label="담임 반" class="n"></td>
    <td><input data-k="reduce" value="${esc(t.reduce)}" aria-label="감면 %" class="n"></td>
    <td><input data-k="prior" value="${esc(t.prior)}" aria-label="지난 감독 횟수" class="n" placeholder="${pr ? '평균' : ''}"></td>
    <td><input data-k="off" value="${esc(t.off)}" aria-label="빠지는 날짜·교시" placeholder="예: 12/16, 12/15 3교시"></td>
    <td><button type="button" class="x" data-del="${i}" aria-label="${esc(t.name)} 빼기">✕</button></td></tr>`).join('');
  // rooms
  const posts = info ? info.slots.map((s) => s.posts) : [];
  const roomGrades = [...new Set(S.rooms.filter((r) => !r.uses).map((r) => +r.grade))].sort((a, b) => a - b);
  const used = S.rooms.filter((r) => r.uses);
  $('sum-rooms').innerHTML = (S.rooms.length || S.halls.length)
    ? (used.length ? `고사실 ${S.rooms.length}개(고사실 배정: 교시마다 그 방의 시험 과목과 정·부감독 수대로)`
      : `고사실 ${S.rooms.length}개(${roomGrades.map((g) => `${g}학년 ${S.rooms.filter((r) => +r.grade === g).length}`).join(', ')})` +
      (S.rooms.some((r) => +r.assistant > 0) ? ` · 부감독 있는 곳 ${S.rooms.filter((r) => +r.assistant > 0).length}` : '')) +
      (S.halls.length ? ` · 복도 ${S.halls.length}곳` : '') + (posts.length ? `<span class="w">교시마다 감독 ${Math.min(...posts)}~${Math.max(...posts)}명이 필요해요</span>` : '')
    : '<span class="w">고사실이 없어요. 아래 \'학년별 반 수로 만들기\'를 써 주세요</span>';
  const useWords = (r) => {
    const on = r.uses.filter((u) => +u.chief + +u.assistant > 0);
    return `교시 ${on.length}개에 감독 ${on.reduce((a, u) => a + +u.chief + +u.assistant, 0)}명(고사실 사용대로)`;
  };
  $('room-rows').innerHTML = S.rooms.map((r, i) => `<tr data-i="${i}">
    <td><input data-k="name" value="${esc(r.name)}" aria-label="고사실" class="n"></td>` +
    (r.uses ? `<td colspan="3" class="w">${esc(useWords(r))}</td>` : `
    <td><input data-k="grade" type="number" min="1" max="12" value="${esc(r.grade)}" aria-label="학년"></td>
    <td><input data-k="chief" type="number" min="0" max="9" value="${esc(r.chief)}" aria-label="정감독 수"></td>
    <td><input data-k="assistant" type="number" min="0" max="9" value="${esc(r.assistant)}" aria-label="부감독 수"></td>`) + `
    <td><button type="button" class="x" data-del="${i}" aria-label="${esc(r.name)} 빼기">✕</button></td></tr>`).join('');
  // with a seating the rules read by room: the room's own exams, its students' classes
  $('r-subject').options[1].textContent = used.length ? '그 과목 시험 보는 고사실만 피하기' : '그 과목 시험 보는 학년만 피하기';
  $('r-homeroom-text').textContent = used.length ? '담임 반 학생이 있는 고사실은 감독하지 않기' : '담임 반 고사실은 감독하지 않기';
  $('hall-rows').innerHTML = S.halls.map((h, i) => `<tr data-i="${i}">
    <td><input data-k="name" value="${esc(h.name)}" aria-label="복도 감독 이름"></td>
    <td><input data-k="grades" value="${esc((h.grades || []).join(', '))}" aria-label="맡는 학년" class="n" placeholder="모두"></td>
    <td><input data-k="count" type="number" min="0" max="9" value="${esc(h.count)}" aria-label="인원"></td>
    <td><button type="button" class="x" data-del="${i}" aria-label="${esc(h.name)} 빼기">✕</button></td></tr>`).join('');
  const egrades = grades.length ? grades : [1, 2, 3];
  $('make-rooms').innerHTML = `<b>학년별 반 수로 만들기</b>` + egrades.map((g) => `<label>${g}학년 <input type="number" min="0" max="30" data-g="${g}" value="${S.rooms.filter((r) => +r.grade === g).length}">반</label>`).join('') +
    `<label>부감독 <select id="mk-asst"><option value="0">없음</option><option value="1">1학년만</option><option value="all">모든 고사실</option></select></label>` +
    `<label><input type="checkbox" id="mk-hall"${S.halls.length ? ' checked' : ''}> 학년마다 복도 감독 1명</label><button type="button" class="secondary small-btn" id="mk-go">만들기</button>`;
  renderTimes();
}
function renderTimes() {
  const periods = [...new Set(S.exams.map((e) => +e.period))].sort((a, b) => a - b);
  $('times').innerHTML = periods.map((p) => `<label>${p}교시 <input type="text" class="wide" data-p="${p}" data-k="0" value="${esc((S.times[p] || [])[0] || '')}" aria-label="${p}교시 시작">~<input type="text" class="wide" data-p="${p}" data-k="1" value="${esc((S.times[p] || [])[1] || '')}" aria-label="${p}교시 끝"></label>`).join('');
  $('year').value = S.year;
}
function syncRuleInputs() {
  $('r-subject').value = S.rules.own_subject;
  $('r-homeroom').checked = !!S.rules.homeroom;
  $('r-day').value = S.rules.max_per_day;
  $('r-run').value = S.rules.max_consecutive;
  for (const k of ['edge', 'hall', 'role', 'repeat']) $('w-' + k).checked = S.soft[k];
}

// ---- step 2: the rule check (counting, before any search)
let prepTimer = null, prepSeq = 0, prepDue = false, prepNow = null;
function schedulePrepare() {
  clearTimeout(prepTimer);
  prepDue = true;
  prepTimer = setTimeout(prepare, 250);
}
/** Read the problem as it stands now (assign waits for it: the tables use what it read). */
function prepare() {
  clearTimeout(prepTimer);
  prepDue = false;
  prepNow = prepareNow();
  return prepNow;
}
async function prepareNow() {
  if (!(S.exams.length && S.teachers.length && (S.rooms.length || S.halls.length))) { S.info = null; renderData(); return; }
  const seq = ++prepSeq;
  try {
    const r = await call('prepare', problem({ locks: [] }));
    if (seq !== prepSeq) return;
    S.info = r.meta; S.pre = r.meta.precheck;
    renderData();
    renderPrecheck(r.meta);
  } catch (e) {
    if (seq !== prepSeq) return;
    S.info = null;
    $('precheck').innerHTML = `<h3 class="bad">입력을 확인해 주세요</h3><p class="bad">${esc(e.message || e)}</p>`;
    $('step-rules').hidden = false;
  }
}
function renderPrecheck(m) {
  const share = m.teachers.reduce((a, t) => a + (t.target || 0), 0);
  // parents take the 부감독 duties they offered; the teachers share the rest
  const parents = m.teachers.filter((t) => t.parent), staff = m.teachers.filter((t) => !t.parent && t.reduce < 100);
  const given = parents.reduce((a, t) => a + t.need, 0), rest = m.total_posts - given;
  const working = staff.length;
  const avg = working ? rest / staff.reduce((a, t) => a + (100 - t.reduce) / 100, 0) : 0;
  let h = `<h3>규칙 체크</h3><p>감독 자리 <b>${num(m.total_posts)}</b>개` +
    (parents.length ? ` 가운데 학부모 <b>${parents.length}</b>명이 부감독 <b>${num(given)}</b>자리를 맡고, 나머지 <b>${num(rest)}</b>개` : '') +
    `를 선생님 <b>${working}</b>명이 나눠요: 감면 없는 선생님은 한 분에 <b>${avg.toFixed(1)}</b>번쯤이에요.` +
    (m.level !== undefined ? ` 지난 고사 감독을 더해 한 해 <b>${(+m.level).toFixed(1)}</b>번쯤이 되도록 나눠서, 지난번에 많이 한 분은 이번에 덜 맡아요.` : '') + '</p>';
  if (Math.abs(share - m.total_posts) > 0.5) h += `<p class="bad">빠지는 날과 하루 최대 횟수 때문에 모두 맡을 수 있는 횟수가 모자라요.</p>`;
  if (m.precheck) {
    h += `<p class="bad">✗ 이대로는 배정할 수 없어요: ${esc(m.precheck.reason || '')}</p>`;
  } else {
    h += `<p>✓ 교시마다, 날마다 감독할 수 있는 ${parents.length ? '사람' : '선생님'} 수는 충분해요. 나머지는 배정하면서 확인해요.</p>`;
  }
  if (m.warnings.length) h += `<ul>${m.warnings.slice(0, 8).map((w) => `<li class="warn">${esc(w)}</li>`).join('')}${m.warnings.length > 8 ? `<li class="warn">외 ${m.warnings.length - 8}개</li>` : ''}</ul>`;
  $('precheck').innerHTML = h;
}

// ---- step 3: assign, in rounds of growing budget, the best so far shown at once
let stopFlag = false;
async function assign(keepLocks, repair) {
  if (S.running) return;
  // an edit a moment ago: read it first, or the tables would show the data before it
  if (!S.info || prepDue) await prepare();
  else await prepNow;
  if (!S.info) return;
  if (!keepLocks) S.locks = [];
  // 바뀐 곳만 고치기: the timetable handed out, changed in as few places as can be
  const from = repair && S.base ? S.base : null;
  S.running = true; stopFlag = false;
  $('go').disabled = true; $('again').disabled = true; $('repair').disabled = true; $('stop').hidden = false; $('progress').hidden = false;
  const limit = (+$('limit').value || 30) * 1000;
  const t0 = performance.now();
  const budgets = [200, 1500, 8000, 40000, 200000, 1000000, 5000000];
  let best = null, last = 0, round = 0;
  const tick = setInterval(() => {
    const el = performance.now() - t0;
    $('pfill').style.width = `${Math.min(100, (el / limit) * 100).toFixed(1)}%`;
    $('status').textContent = statusText(best, round, el);
  }, 200);
  try {
    for (const polls of budgets) {
      const left = limit - (performance.now() - t0);
      if (stopFlag || left <= 0 || (best && last * 5 > left)) break;
      round++;
      const ts = performance.now();
      const p = problem(from ? { polls, from } : { polls });
      let r;
      try {
        r = await withTimeout(call('solve', p), left);
      } catch (e) {
        if (e.message === 'timeout' || e.message === 'stopped') { stopEngine(); break; }
        throw e;
      }
      last = performance.now() - ts;
      const m = r.meta;
      if (m.status !== 'assigned') { if (!best) best = m; break; }
      // repairing, the fewest places changed come first
      const fewer = from && best?.status === 'assigned' && m.changed !== best.changed;
      if (!best || best.status !== 'assigned' || (fewer ? m.changed < best.changed : m.cost < best.cost || (m.cost === best.cost && m.optimal !== false))) { best = m; best.problem = p; show(best, true); }
      else if (!from && m.lower_bound > best.lower_bound) {
        // the same model under another order: its lower bound holds for the answer on screen
        best.lower_bound = m.lower_bound;
        if (best.lower_bound >= best.cost) best.optimal = true;
      }
      if (best.optimal !== false) break;
    }
  } catch (e) {
    best = best || { status: 'error', error: String(e.message || e) };
  } finally {
    clearInterval(tick);
    S.running = false;
    $('go').disabled = false; $('again').disabled = false; $('repair').disabled = false; $('stop').hidden = true; $('progress').hidden = true;
  }
  if (best) show(best, false);
  // a fresh timetable is the one to hand out (and to keep when the data changes next)
  if (!from && best?.status === 'assigned') S.base = null;
  $('repair').hidden = !S.base;
  bump();
}
/** Counts finished answers and checks (the end-to-end test waits on it). */
function bump() { $('out').dataset.runs = String((+$('out').dataset.runs || 0) + 1); }
function withTimeout(pr, ms) {
  let t;
  return Promise.race([pr, new Promise((_, bad) => { t = setTimeout(() => bad(new Error('timeout')), Math.max(50, ms)); })]).finally(() => clearTimeout(t));
}
function statusText(best, round, el) {
  const s = (el / 1000).toFixed(0);
  if (!best) return `배정하는 중… ${s}초`;
  return `더 고르게 다듬는 중… ${round}단계 · ${s}초 · 지금까지 가장 고른 배정을 아래에 보여 주고 있어요`;
}

// ---- results
function show(m, running) {
  $('out').hidden = false;
  S.result = m;
  if (m.problem) S.shown = m.problem;
  S.changes = m.status === 'assigned' && m.changes ? m.changes : null;
  const facts = [];
  if (m.status === 'assigned') {
    S.duties = m.duties.map((d) => ({ ...d }));
    S.locks = S.locks.filter((l) => S.duties.some((d) => same(d, l)));
    S.check = { ok: m.ok, violations: m.violations, tally: m.tally };
    $('result-body').hidden = false;
    $('headline').textContent = S.changes
      ? (m.optimal === false ? (running ? '규칙을 모두 지키며 바뀐 곳을 줄이는 중이에요' : '규칙을 모두 지킨 배정이에요 (시간 안에 찾은, 가장 적게 바꾼 배정)') : '나눠 준 배정에서 가장 적게 바꾸고, 그중 가장 고르게 나눈 배정이에요')
      : m.optimal === false
        ? (running ? '규칙을 모두 지킨 배정을 찾았어요. 더 고르게 다듬는 중이에요' : '규칙을 모두 지킨 배정이에요 (시간 안에 찾은 가장 고른 배정)')
        : '규칙을 모두 지키고, 가장 고르게 나눈 배정이에요';
    const tally = m.tally, info = S.info;
    const full = info.teachers.map((t, i) => ({ t, x: tally[i] })).filter((o) => !o.t.parent && o.t.reduce === 0 && !o.t.off.length);
    const cs = full.map((o) => o.x.count);
    facts.push(['ok', '✓', `감독 ${num(m.duties.length)}자리를 모두 채웠어요`, '']);
    if (S.changes) facts.push(['ok', '✓', changeWords(), '']);
    for (const w of rulesWords()) facts.push(['ok', '✓', w, '']);
    if (cs.length) facts.push(['info', '·', `감면·제외 없는 선생님 ${cs.length}명은 ${Math.min(...cs)}~${Math.max(...cs)}번씩 맡아요`, '']);
    if (info.level !== undefined) {
      const ys = full.map((o) => (o.t.prior || 0) + o.x.count);
      if (ys.length) facts.push(['info', '·', `지난 고사 감독을 더하면 ${Math.round(Math.min(...ys) * 10) / 10}~${Math.round(Math.max(...ys) * 10) / 10}번이에요(지난번에 많이 한 분은 이번에 덜)`, '']);
    }
    const ps = info.teachers.map((t, i) => (t.parent ? tally[i].count : -1)).filter((c) => c >= 0);
    if (ps.length) facts.push(['info', '·', `학부모 ${ps.length}명이 부감독 ${ps.reduce((a, c) => a + c, 0)}자리를 맡아요`, '']);
    const reps = tally.reduce((a, x) => a + x.repeats, 0);
    if (S.soft.repeat) facts.push(['info', '·', reps ? `같은 교실을 다시 맡는 경우 ${reps}번` : '같은 교실을 두 번 맡는 선생님이 없어요', '']);
  } else if (m.status === 'conflict') {
    S.duties = null; S.check = null;
    $('result-body').hidden = true;
    $('headline').textContent = '이 조건들은 함께 지킬 수 없어요';
    const c = m.conflict;
    if (c.reason) facts.push(['bad', '✗', c.reason, '']);
    for (const r of c.rules) facts.push(['bad', '·', r.label, fixFor(r)]);
    facts.push(['info', '·', c.minimal ? '이 가운데 하나만 풀어도 다시 찾아볼 수 있어요' : '이 조건들 가운데 일부를 풀어야 해요', '']);
    if (c.proof) facts.push(['info', '·', `컴퓨터가 확인한 증명: ${c.proof.verified ? '검사 통과' : '검사 실패'} (${num(c.proof.lemmas)}단계)`, '']);
  } else if (m.status === 'unknown') {
    $('result-body').hidden = true;
    $('headline').textContent = '정한 시간 안에 배정을 찾지 못했어요';
    facts.push(['info', '·', '시간을 늘리거나 하루 최대·연속 제한을 조금 풀어 보세요', '']);
  } else {
    $('result-body').hidden = true;
    $('headline').textContent = '배정하지 못했어요';
    facts.push(['bad', '✗', m.error || '알 수 없는 문제', '']);
  }
  $('facts').innerHTML = facts.map(([k, mk, t, fix]) => `<li class="${k}"><span class="mk">${mk}</span><span>${esc(t)}</span>${fix}</li>`).join('');
  renderResult();
  renderTech(m);
}
function rulesWords() {
  const v = [];
  if (S.rules.own_subject === 'slot') v.push('자기 과목 시험 시간에는 감독하지 않아요');
  if (S.rules.own_subject === 'grade') v.push(seated() ? '자기 과목 시험 보는 고사실은 감독하지 않아요' : '자기 과목 시험 보는 학년은 감독하지 않아요');
  if (S.rules.homeroom) v.push(seated() ? '담임 반 학생이 있는 고사실은 감독하지 않아요' : '담임 반 고사실은 감독하지 않아요');
  v.push('빠지는 날짜·교시와 감독 면제를 지켰어요');
  if (S.parents.length) v.push('학부모는 오는 시간에 정한 횟수만큼 부감독만 맡고, 자녀 반 학생이 있는 고사실은 맡지 않아요');
  if (+S.rules.max_per_day) v.push(`하루 최대 ${S.rules.max_per_day}번`);
  if (+S.rules.max_consecutive) v.push(`연속 최대 ${S.rules.max_consecutive}교시`);
  if (S.locks.length) v.push(`고정한 칸 ${S.locks.length}개를 그대로 두었어요`);
  return v;
}
function fixFor(r) {
  const b = (act, text) => `<button type="button" class="secondary small-btn" data-fix="${act}" data-i="${r.index}">${text}</button>`;
  switch (r.kind) {
    case 'daily': return b('daily', `하루 최대 ${+S.rules.max_per_day + 1}번으로`);
    case 'run': return b('run', `연속 최대 ${+S.rules.max_consecutive + 1}교시로`);
    case 'subject': return S.rules.own_subject === 'slot' ? b('subject', seated() ? '그 고사실만 피하기로' : '그 학년만 피하기로') : b('subject-off', '자기 과목 규칙 끄기');
    case 'homeroom': return b('homeroom', '담임 반 피하기 끄기');
    case 'lock': return b('lock', '이 고정 풀기');
    default: return '';
  }
}
function applyFix(act, i) {
  if (act === 'daily') S.rules.max_per_day = +S.rules.max_per_day + 1;
  if (act === 'run') S.rules.max_consecutive = +S.rules.max_consecutive + 1;
  if (act === 'subject') S.rules.own_subject = 'grade';
  if (act === 'subject-off') S.rules.own_subject = 'off';
  if (act === 'homeroom') S.rules.homeroom = false;
  if (act === 'lock') S.locks.splice(i, 1);
  syncRuleInputs();
  schedulePrepare();
  assign(true);
}
const same = (a, b) => a.slot === b.slot && a.place === b.place && a.role === b.role && a.teacher === b.teacher;
const isLocked = (d) => S.locks.some((l) => same(l, d));
/** Who held or holds a changed post: a name, `(학부모)` after a parent's, `-` for nobody. */
function holder(t, gone) {
  if (gone) return `${gone}(명단에서 빠짐)`;
  if (t === null || t === undefined) return '-';
  const x = S.info.teachers[t];
  return x.parent ? `${x.name}(학부모)` : x.name;
}
/** People to tell of the changes: who held a changed post and who holds it now. */
function changePeople() {
  const set = new Set();
  for (const c of S.changes || []) { if (c.gone) set.add(`-${c.gone}`); else if (c.before !== null) set.add(c.before); if (c.after !== null) set.add(c.after); }
  return set.size;
}
function changeWords() {
  const n = S.changes.length;
  return n ? `나눠 준 배정에서 감독 ${n}자리만 바꿨어요 (알릴 사람 ${changePeople()}명)` : '나눠 준 배정과 같아요 (바뀐 곳 없음)';
}
/** A post in words: `2-3 정`, `2-3` (one proctor), `1층 복도`. */
function postName(slot, place, role) {
  const p = S.info.places[place];
  const two = p.kind !== 'hall' && (p.uses ? (p.uses[slot]?.assistant || 0) > 0 : p.assistant > 0);
  return two ? `${p.name} ${role === 'chief' ? '정' : '부'}` : p.name;
}
/** The list of posts that changed hands, under the facts. */
function renderChanges() {
  const box = $('changes');
  box.hidden = !S.changes?.length;
  if (box.hidden) return;
  const info = S.info;
  box.querySelector('summary').textContent = `바뀐 곳 ${S.changes.length}자리 · 알릴 사람 ${changePeople()}명`;
  box.querySelector('ul').innerHTML = S.changes.map((c) => {
    return `<li>${esc(info.slots[c.slot].label)} ${esc(postName(c.slot, c.place, c.role))}: ${esc(holder(c.before, c.gone))} → <b>${esc(holder(c.after))}</b></li>`;
  }).join('');
}

function renderResult() {
  const info = S.info;
  if (!S.duties || !info) return;
  $('again').textContent = S.locks.length ? `고정한 ${S.locks.length}칸은 두고 다시 배정` : '다시 배정';
  $('unlock').hidden = !S.locks.length;
  for (const b of document.querySelectorAll('.tabs [data-tab]')) b.setAttribute('aria-selected', String(b.dataset.tab === S.tab));
  $('by-teacher').hidden = S.tab !== 'teacher'; $('by-room').hidden = S.tab !== 'room'; $('fair').hidden = S.tab !== 'fair';
  $('edit-hint').textContent = S.tab === 'teacher' ? '감독 칸을 누르면 📌 고정해요. 고정한 칸은 다시 배정해도 그대로예요.'
    : S.tab === 'room' ? '이름을 누르면 그 감독을 맡을 수 있는 선생님이 나와요: 맞바꾸기(그 시간은 비고 다른 감독을 맡음)와 대신 맡기, 규칙을 모두 지키는 것만 고르게 나뉜 순서로요. 직접 골라도 되고(그 시간에 다른 곳에 있던 분이면 서로 바꿔요), 바꾸면 바로 규칙을 다시 확인해요. 📌는 고정이에요.' : '';
  const title = $('title').value || S.title || '시험 감독 배정표';
  $('print-title').textContent = `${title} · ${S.tab === 'room' ? '고사실별' : S.tab === 'fair' ? '감독 횟수' : '교사별'}`;
  const bad = new Set((S.check?.violations || []).map((v) => `${v.slot}|${v.teacher}`));
  // 바뀐 곳만 고치기: the posts that changed hands, their new holders marked
  const moved = new Set((S.changes || []).map((c) => `${c.slot}|${c.after}`));
  renderChanges();
  const viol = S.check?.violations || [];
  $('violations').innerHTML = viol.length ? viol.slice(0, 30).map((v) => `<li>${esc(v.text)}</li>`).join('') : (S.edited ? '<li class="good">고친 감독표도 규칙을 모두 지켜요</li>' : '');
  // 정·부 told apart where the room has 부감독 (that period, for a seating's room)
  const twoRoles = (p, si) => (p.uses ? (p.uses[si]?.assistant || 0) > 0 : p.assistant > 0);
  const cellOf = (d) => {
    const p = info.places[d.place];
    if (p.kind === 'hall') return p.name;
    return twoRoles(p, d.slot) ? `${p.name} ${d.role === 'chief' ? '정' : '부'}` : p.name;
  };
  const head = info.slots.map((s, i) => `<th scope="col">${esc(info.days[s.day].label)}<small>${s.period}교시</small></th>`).join('');
  if (S.tab === 'teacher') {
    const rows = info.teachers.map((t, ti) => {
      const x = S.check.tally[ti];
      const cells = info.slots.map((s, si) => {
        const mine = S.duties.filter((d) => d.teacher === ti && d.slot === si);
        if (mine.length) return `<td>${mine.map((d) => `<button type="button" class="cell duty ${d.role}${isLocked(d) ? ' locked' : ''}${bad.has(`${si}|${ti}`) ? ' bad' : ''}${moved.has(`${si}|${ti}`) ? ' changed' : ''}" data-lock="${S.duties.indexOf(d)}" aria-pressed="${isLocked(d)}" title="${esc(t.name)} · ${esc(s.label)} · ${esc(cellOf(d))}">${esc(cellOf(d))}</button>`).join('')}</td>`;
        // a parent's row shows only their duties: they come when they said, no subject
        if (t.parent) return '<td></td>';
        if (t.off.includes(si) || t.reduce >= 100) return `<td><span class="cell away" title="빠짐">제외</span></td>`;
        const own = s.exams.some((e) => t.subjects.some((sub) => sameSubject(sub, e[1])));
        if (own && S.rules.own_subject !== 'off') return `<td><span class="cell own" title="자기 과목 시험">과목</span></td>`;
        return '<td></td>';
      }).join('');
      const head = t.parent && !info.teachers[ti - 1]?.parent
        ? `<tr class="grade"><th scope="row" class="name">학부모 감독</th><td colspan="${info.slots.length + (info.level !== undefined ? 2 : 1)}">부감독만 · 자녀 반 학생이 있는 고사실은 맡지 않아요</td></tr>` : '';
      const year = info.level !== undefined ? `<td class="n">${t.parent ? '' : `${Math.round(((t.prior || 0) + x.count) * 10) / 10}번`}</td>` : '';
      return `${head}<tr${t.parent ? ' class="parent"' : ''}><th scope="row" class="name">${esc(t.name)}</th>${cells}<td class="n">${x.count}번</td>${year}</tr>`;
    }).join('');
    $('by-teacher').innerHTML = `<div class="legend"><span class="lc">정감독</span><span class="la">부감독</span><span class="lh">복도</span><span class="lx">빠지는 시간</span>${S.changes?.length ? '<span class="lv">새로 맡은 칸</span>' : ''}</div>` +
      `<table class="tt"><thead><tr><th class="name" scope="col">이름</th>${head}<th scope="col">합계</th>${info.level !== undefined ? '<th scope="col" title="지난 고사 감독 + 이번 합계">누적</th>' : ''}</tr></thead><tbody>${rows}</tbody></table>`;
  } else if (S.tab === 'room') {
    const grades = [...new Set(info.places.filter((p) => p.kind === 'room' && !p.uses).map((p) => p.grade))].sort((a, b) => a - b);
    const names = info.teachers.map((t) => (t.parent ? `${t.name}(학부모)` : t.name));
    const placeRow = (pi) => {
      const p = info.places[pi];
      const cells = info.slots.map((s, si) => {
        const here = S.duties.map((d, i) => [d, i]).filter(([d]) => d.slot === si && d.place === pi).sort((a, b) => ROLE_ORDER.indexOf(a[0].role) - ROLE_ORDER.indexOf(b[0].role));
        if (!here.length) return '<td class="none">-</td>';
        const what = p.uses?.[si] ? `<div class="subj">${esc(p.uses[si].subjects.join(', ') || '자습')}</div>` : '';
        return `<td>${what}${here.map(([d, i]) => `<div class="post"><span class="role">${d.role === 'assistant' ? '부' : d.role === 'hall' ? '' : (twoRoles(p, si) ? '정' : '')}</span>` +
          `<button type="button" class="cell duty ${d.role}${bad.has(`${si}|${d.teacher}`) ? ' bad' : ''}${moved.has(`${si}|${d.teacher}`) ? ' changed' : ''}" data-edit="${i}" title="${esc(s.label)} ${esc(p.name)}: 눌러서 바꾸기">${esc(names[d.teacher])}</button>` +
          `<button type="button" class="pin" data-lock="${i}" aria-pressed="${isLocked(d)}" aria-label="고정">📌</button></div>`).join('')}</td>`;
      }).join('');
      return `<tr><th scope="row" class="name">${esc(p.name)}</th>${cells}</tr>`;
    };
    let body = '';
    for (const g of grades) {
      body += `<tr class="grade"><th scope="row" class="name">${g}학년 시험</th>${info.slots.map((s) => `<td>${esc(examsOf(s, g))}</td>`).join('')}</tr>`;
      info.places.forEach((p, pi) => { if (p.kind === 'room' && !p.uses && p.grade === g) body += placeRow(pi); });
    }
    if (info.places.some((p) => p.uses)) {
      // a seating's rooms: each cell names the exams sat there that period
      const count = (si) => info.places.filter((p) => p.uses?.[si]).length;
      body += `<tr class="grade"><th scope="row" class="name">고사실 배정</th>${info.slots.map((s, si) => `<td>고사실 ${count(si)}곳</td>`).join('')}</tr>`;
      info.places.forEach((p, pi) => { if (p.uses) body += placeRow(pi); });
    }
    if (info.places.some((p) => p.kind === 'hall')) {
      body += `<tr class="grade"><th scope="row" class="name">복도 감독</th>${info.slots.map(() => '<td></td>').join('')}</tr>`;
      info.places.forEach((p, pi) => { if (p.kind === 'hall') body += placeRow(pi); });
    }
    $('by-room').innerHTML = `<table class="tt"><thead><tr><th class="name" scope="col">고사실</th>${head}</tr></thead><tbody>${body}</tbody></table>`;
  } else {
    renderFair();
  }
  // ics choices
  const sel = $('ics-who');
  const keep = sel.value;
  sel.innerHTML = `<option value="">모든 선생님(zip)</option>` + info.teachers.map((t, i) => S.check.tally[i].count ? `<option value="${i}">${esc(t.name)}${t.parent ? ' (학부모)' : ''}</option>` : '').join('');
  sel.value = keep;
}
function sameSubject(a, b) {
  const k = (s) => String(s).replace(/[\s·()]/g, '').replace(/Ⅰ/g, '1').replace(/Ⅱ/g, '2').replace(/Ⅲ/g, '3').toLowerCase().replace(/([^\x00-\x7f])iii$/, '$13').replace(/([^\x00-\x7f])ii$/, '$12').replace(/([^\x00-\x7f])i$/, '$11');
  const x = k(a), y = k(b);
  return x && y && (x === y || y.startsWith(x));
}
function renderFair() {
  const info = S.info, tally = S.check.tally;
  // 지난 감독: the bar starts where the earlier exams left each teacher, the mark at the year's share
  const year = info.level !== undefined;
  const pre = (t) => (year ? t.prior || 0 : 0);
  const r1 = (x) => Math.round(x * 10) / 10;
  const rows = info.teachers.map((t, i) => ({ t, x: tally[i], i })).filter((o) => !o.t.parent && o.t.reduce < 100);
  const parents = info.teachers.map((t, i) => ({ t, x: tally[i] })).filter((o) => o.t.parent);
  const max = Math.max(1, ...rows.map((o) => pre(o.t) + Math.max(o.x.count, o.t.target)));
  const over = rows.filter((o) => o.x.count > Math.ceil(o.t.target - 1e-9)).length;
  const under = rows.filter((o) => o.x.count < Math.floor(o.t.target + 1e-9)).length;
  const head = `<div class="fair-head"><b>${over || under ? `몫보다 많은 분 ${over}명 · 적은 분 ${under}명` : '모두 자기 몫만큼 맡았어요'}</b><span class="hint">${year ? '몫은 지난 고사 감독을 더한 한 해 횟수가 감면 비율대로 고르도록 나눈 이번 횟수예요' : '몫은 감독 자리를 감면 비율대로, 빠지는 날을 빼고 나눈 횟수예요'}</span></div>`;
  const list = rows.map(({ t, x }) => {
    const p0 = pre(t), w0 = (p0 / max) * 100, w = (x.count / max) * 100, tk = ((p0 + t.target) / max) * 100;
    const mark = x.count > Math.ceil(t.target - 1e-9) ? '▲ 많음' : x.count < Math.floor(t.target + 1e-9) ? '▼ 적음' : '';
    const detail = `1교시 ${x.first} · 끝 교시 ${x.last} · 정 ${x.chief} · 부 ${x.assistant} · 복도 ${x.hall}`;
    const before = year ? ` · 지난 ${r1(p0)}${t.prior_avg ? '(평균)' : ''} → 누적 ${r1(p0 + x.count)}` : '';
    return `<li title="${esc(t.name)}: ${x.count}번 (몫 ${t.target})${before} · ${detail}${t.reduce ? ` · 감면 ${t.reduce}%` : ''}"><span class="nm">${esc(t.name)}</span>` +
      `<span class="track" aria-hidden="true">${year ? `<span class="pre" style="width:${w0.toFixed(1)}%"></span>` : ''}<span class="bar" style="left:${w0.toFixed(1)}%;width:${w.toFixed(1)}%"></span><span class="tick" style="left:calc(${tk.toFixed(1)}% - 1px)"></span></span>` +
      `<span class="val"><b>${x.count}번</b> · 몫 ${t.target}${before}${t.reduce ? ` (감면 ${t.reduce}%)` : ''} <span class="mark">${mark}</span></span></li>`;
  }).join('');
  const pl = parents.length ? `<p class="fair-key">학부모 ${parents.length}명은 몫 계산에서 빼고, 정한 횟수만큼 맡아요: ${parents.map(({ t, x }) => `${esc(t.name)} ${x.count}번${x.count !== t.need ? ` (정한 횟수 ${t.need})` : ''}`).join(', ')}</p>` : '';
  $('fair').innerHTML = head + `<ul class="fairlist${year ? ' year' : ''}">${list}</ul><p class="fair-key">막대: ${year ? '<s></s> 지난 고사 · ' : ''}맡은 횟수 · <i></i> ${year ? '누적 몫' : '몫'} · 한 분씩 자세한 수(1교시·끝 교시·정·부·복도)는 막대에 마우스를 올리거나 교사별 표의 합계를 보세요</p>` + pl;
}
function renderTech(m) {
  const st = m.stats || {};
  $('tech').innerHTML = `<p>모델: 변수 ${num(st.vars || 0)}개, 꼭 지킬 절 ${num(st.clauses || 0)}개, 되도록 맞출 절 ${num(st.soft || 0)}개 · SAT 충돌 ${num(st.conflicts || 0)}번, 풀이 ${num(st.sat_calls || 0)}번</p>` +
    (m.status === 'assigned' ? `<p>고르게 나눈 정도(비용, 작을수록 고름): ${num(m.cost)} · 증명된 하한 ${num(m.lower_bound)}${m.optimal ? ' · 더 고를 수 없음이 증명됨' : ''}</p>` : '') +
    `<p>배정은 SAT(satkit)로 규칙을 모두 지키는 답을 찾고, MaxSAT로 횟수를 고르게 다듬은 뒤, 교시마다 고사실을 짝짓기(헝가리안 방법)로 나눠요. 어떤 답이든 따로 만든 검사기가 규칙을 처음부터 다시 확인해요.</p>`;
}

// ---- hand edits
async function recheck() {
  try {
    const r = await call('check', { problem: problem(S.changes ? { from: S.base } : {}), duties: S.duties });
    S.check = r.meta;
    if (S.changes) S.changes = r.meta.changes || S.changes;
    S.edited = true;
  } catch (e) {
    $('save-status').className = 'status err';
    $('save-status').textContent = String(e.message || e);
  }
  renderResult();
  bump();
}
// 맞바꾸기 찾기: the ways to take a duty off its holder's hands, leaving them free in its
// period, with every rule kept (the engine runs each through the checker), fairest first
async function offersFor(i) {
  try {
    const r = await Promise.race([call('offers', { problem: problem(), duties: S.duties, duty: i }), new Promise((ok) => setTimeout(() => ok(null), 4000))]);
    return r ? r.meta.offers : null;
  } catch { return null; }
}
const OFFERS_SHOWN = 40;
async function openEditor(btn) {
  const i = +btn.dataset.edit;
  const duties = S.duties, d = duties[i], info = S.info;
  const s = info.slots[d.slot];
  btn.disabled = true;
  btn.classList.add('busy');
  const offers = await offersFor(i);
  // the timetable changed meanwhile (a search ended): this cell is gone
  if (S.duties !== duties || !document.body.contains(btn)) return;
  const busy = new Map(S.duties.filter((x) => x.slot === d.slot).map((x) => [x.teacher, x]));
  const names = info.teachers.map((t) => t.name + (t.parent ? '(학부모)' : ''));
  const mark = (delta) => (delta < 0 ? ' · 더 고르게' : delta > 0 ? ' · 덜 고르게' : '');
  const shown = (offers || []).slice(0, OFFERS_SHOWN);
  const swaps = shown.map((o, k) => [o, k]).filter(([o]) => o.back !== null);
  const covers = shown.map((o, k) => [o, k]).filter(([o]) => o.back === null);
  const count = (t) => S.check?.tally?.[t]?.count ?? 0;
  const swapGroup = swaps.length ? `<optgroup label="맞바꾸기: ${esc(names[d.teacher])}은(는) 이 시간이 비고 그 감독을 맡아요">` + swaps.map(([o, k]) => {
    const e = S.duties[o.back];
    return `<option value="o${k}">${esc(names[o.teacher])} ↔ ${esc(info.slots[e.slot].label)} ${esc(postName(e.slot, e.place, e.role))}${mark(o.delta)}</option>`;
  }).join('') + '</optgroup>' : '';
  const coverGroup = covers.length ? `<optgroup label="대신 맡기: 맡는 횟수가 하나씩 바뀌어요">` + covers.map(([o, k]) => `<option value="o${k}">${esc(names[o.teacher])} (${count(o.teacher)}→${count(o.teacher) + 1}번)${mark(o.delta)}</option>`).join('') + '</optgroup>' : '';
  // the group with the fairest offer first (a swap when as fair)
  const coverFirst = covers.length > 0 && (!swaps.length || covers[0][0].delta < swaps[0][0].delta);
  const head = offers === null ? ''
    : !offers.length ? `<optgroup label="${esc(names[d.teacher])} 대신 맡을 수 있는 선생님"><option disabled>규칙을 모두 지키며 맡을 수 있는 선생님이 없어요</option></optgroup>`
    : coverFirst ? coverGroup + swapGroup : swapGroup + coverGroup;
  const opts = info.teachers.map((t, ti) => {
    let why = '';
    if (t.parent && t.off.includes(d.slot)) why = ' (학부모, 오지 않는 시간)';
    else if (t.parent && d.role !== 'assistant') why = ' (학부모는 부감독만)';
    else if (t.parent && t.homeroom === d.place && !info.places[d.place].uses) why = ' (학부모, 자녀 반)';
    else if (t.off.includes(d.slot) || t.reduce >= 100) why = ' (빠짐)';
    else if (s.exams.some((e) => t.subjects.some((sub) => sameSubject(sub, e[1]))) && S.rules.own_subject !== 'off') why = ' (자기 과목)';
    else if (busy.has(ti) && ti !== d.teacher) why = ` (${info.places[busy.get(ti).place].name}와 바꾸기)`;
    return `<option value="${ti}"${ti === d.teacher ? ' selected' : ''}>${esc(t.name)}${why}</option>`;
  }).join('');
  const sel = document.createElement('select');
  sel.innerHTML = head ? `${head}<optgroup label="직접 고르기 (바꾸면 규칙을 다시 확인해요)">${opts}</optgroup>` : opts;
  sel.setAttribute('aria-label', `${s.label} ${info.places[d.place].name} 감독 바꾸기`);
  btn.replaceWith(sel);
  sel.focus();
  let closed = false;
  const done = async () => {
    if (closed) return;
    closed = true;
    if (sel.value.startsWith('o')) {
      // an offer keeps every rule (locks included): the duty, and the one handed back
      const o = shown[+sel.value.slice(1)], a = d.teacher;
      d.teacher = o.teacher;
      if (o.back !== null) S.duties[o.back].teacher = a;
      await recheck();
      return;
    }
    const t = +sel.value;
    if (t !== d.teacher) {
      const other = S.duties.find((x) => x.slot === d.slot && x.teacher === t);
      if (other) other.teacher = d.teacher;
      // a lock on either duty no longer holds
      S.locks = S.locks.filter((l) => !(l.slot === d.slot && (l.teacher === t || l.teacher === d.teacher)));
      d.teacher = t;
      await recheck();
    } else renderResult();
  };
  sel.addEventListener('change', done);
  // re-rendering removes the select, which blurs it: only a real blur (no change) closes it here
  sel.addEventListener('blur', () => { if (!closed && document.body.contains(sel)) { closed = true; renderResult(); } });
}
function toggleLock(i) {
  const d = S.duties[i];
  if (!d) return;
  const k = S.locks.findIndex((l) => same(l, d));
  if (k >= 0) S.locks.splice(k, 1); else S.locks.push({ ...d });
  renderResult();
}

// ---- files out
async function getXlsx() {
  const st = $('save-status');
  try {
    const r = await call('xlsx', { problem: problem(S.changes ? { from: S.base } : {}), duties: S.duties, title: $('title').value || S.title });
    await save(r.meta.filename, r.data, r.meta.mime);
    st.className = 'status'; st.textContent = `${r.meta.filename}을(를) 받았어요 (교사별·고사실별${S.changes ? '·바뀐 곳 세' : ' 두'} 시트)`;
  } catch (e) { st.className = 'status err'; st.textContent = String(e.message || e); }
}
async function getWork() {
  const st = $('save-status');
  try {
    const title = $('title').value || S.title || '시험 감독 배정표';
    const w = { proctor: 1, saved: new Date().toISOString(), title, problem: problem({ title }), duties: S.duties };
    const name = `${title.replace(/[\\/:*?"<>|\x00-\x1f]/g, '_').trim() || '시험 감독 배정표'}.proctor.json`;
    await save(name, enc.encode(JSON.stringify(w, null, 1)), 'application/json');
    st.className = 'status'; st.textContent = `${name}을(를) 받았어요. 나중에 1단계에 놓으면 이 배정을 이어서 고칠 수 있어요`;
  } catch (e) { st.className = 'status err'; st.textContent = String(e.message || e); }
}
function stamp() {
  const d = new Date(), p = (n) => String(n).padStart(2, '0');
  return `${d.getUTCFullYear()}${p(d.getUTCMonth() + 1)}${p(d.getUTCDate())}T${p(d.getUTCHours())}${p(d.getUTCMinutes())}${p(d.getUTCSeconds())}Z`;
}
async function getIcs() {
  const st = $('save-status');
  try {
    const who = $('ics-who').value;
    const body = { problem: problem(), duties: S.duties, title: $('title').value || S.title || '시험 감독', stamp: stamp() };
    if (who !== '') body.teacher = +who;
    const r = await call('ics', body);
    await save(r.meta.filename, r.data, r.meta.mime);
    st.className = 'status'; st.textContent = `${r.meta.filename}을(를) 받았어요. 휴대폰·PC 달력에서 열면 감독 일정이 들어가요`;
  } catch (e) { st.className = 'status err'; st.textContent = String(e.message || e); }
}

// ---- wiring
/** 바뀐 곳만 고치기: before the data changes, keep the timetable on screen (the one handed out). */
function keepBase() {
  if (!S.base && S.duties?.length && S.shown) {
    const { from, polls, ...problem } = S.shown;
    S.base = { problem, duties: S.duties.map((d) => ({ slot: d.slot, place: d.place, role: d.role, teacher: d.teacher })) };
  }
  $('repair').hidden = !S.base;
}
function invalidate() {
  keepBase();
  S.result = null; S.duties = null; S.locks = []; S.edited = false;
  $('out').hidden = true;
  schedulePrepare();
}
$('in').addEventListener('change', (e) => { if (e.target.files.length) takeFiles([...e.target.files]); e.target.value = ''; });
const drop = $('drop');
drop.addEventListener('dragover', (e) => { e.preventDefault(); drop.classList.add('over'); });
drop.addEventListener('dragleave', () => drop.classList.remove('over'));
drop.addEventListener('drop', (e) => { e.preventDefault(); drop.classList.remove('over'); if (e.dataTransfer.files.length) takeFiles([...e.dataTransfer.files]); });
$('get-template').addEventListener('click', async () => {
  try { const r = await call('template', new Uint8Array(0)); await save(r.meta.filename, r.data, r.meta.mime); $('data-status').textContent = '빈 양식을 받았어요. 채워서 위에 놓으세요'; }
  catch (e) { $('data-status').className = 'status err'; $('data-status').textContent = String(e.message || e); }
});
$('paste-open').addEventListener('click', () => { $('paste-box').hidden = !$('paste-box').hidden; $('paste').placeholder = PASTE_HINT[S.pasteKind]; });
for (const b of document.querySelectorAll('[data-kind]')) b.addEventListener('click', () => {
  S.pasteKind = b.dataset.kind;
  for (const x of document.querySelectorAll('[data-kind]')) x.setAttribute('aria-checked', String(x === b));
  $('paste').placeholder = PASTE_HINT[S.pasteKind];
});
$('paste-go').addEventListener('click', takePaste);
$('sample').addEventListener('click', () => { S.parents = []; S.duties = null; S.base = null; setData(JSON.parse(JSON.stringify(SAMPLE)), '예시 학교(중학교 18학급, 선생님 42명, 4일)를 불러왔어요. 표를 고쳐 보거나 바로 배정해 보세요'); $('title').value = SAMPLE.title; });
$('teacher-rows').addEventListener('input', (e) => {
  const tr = e.target.closest('tr'); if (!tr) return;
  const t = S.teachers[+tr.dataset.i], k = e.target.dataset.k;
  t[k] = k === 'subjects' ? e.target.value.split(/[,/·]/).map((x) => x.trim()).filter(Boolean) : e.target.value;
  invalidate();
});
$('teacher-rows').addEventListener('click', (e) => { const b = e.target.closest('[data-del]'); if (b) { S.teachers.splice(+b.dataset.del, 1); renderData(); invalidate(); } });
$('prior-go').addEventListener('click', () => $('prior-in').click());
$('prior-in').addEventListener('change', (e) => { if (e.target.files.length) takePrior([...e.target.files]); e.target.value = ''; });
$('prior-clear').addEventListener('click', () => { for (const t of S.teachers) t.prior = ''; $('prior-status').textContent = '지난 감독을 지웠어요: 이번 고사만 고르게 나눠요'; renderData(); invalidate(); });
$('add-teacher').addEventListener('click', () => { S.teachers.push(teacherRow({ name: `선생님${S.teachers.length + 1}` })); renderData(); invalidate(); });
$('parent-rows').addEventListener('input', (e) => {
  const tr = e.target.closest('tr'); if (!tr) return;
  S.parents[+tr.dataset.i][e.target.dataset.k] = e.target.value;
  invalidate();
});
$('parent-rows').addEventListener('click', (e) => { const b = e.target.closest('[data-del]'); if (b) { S.parents.splice(+b.dataset.del, 1); renderData(); invalidate(); } });
$('add-parent').addEventListener('click', () => { S.parents.push(parentRow({ name: `학부모${S.parents.length + 1}`, duties: 1 })); renderData(); invalidate(); });
$('room-rows').addEventListener('input', (e) => {
  const tr = e.target.closest('tr'); if (!tr) return;
  const r = S.rooms[+tr.dataset.i], k = e.target.dataset.k;
  r[k] = k === 'name' ? e.target.value : +e.target.value;
  invalidate();
});
$('room-rows').addEventListener('click', (e) => { const b = e.target.closest('[data-del]'); if (b) { S.rooms.splice(+b.dataset.del, 1); renderData(); invalidate(); } });
$('hall-rows').addEventListener('input', (e) => {
  const tr = e.target.closest('tr'); if (!tr) return;
  const h = S.halls[+tr.dataset.i], k = e.target.dataset.k;
  h[k] = k === 'name' ? e.target.value : k === 'grades' ? e.target.value.split(/[,\s]+/).map((x) => parseInt(x, 10)).filter((x) => x > 0) : +e.target.value;
  invalidate();
});
$('hall-rows').addEventListener('click', (e) => { const b = e.target.closest('[data-del]'); if (b) { S.halls.splice(+b.dataset.del, 1); renderData(); invalidate(); } });
$('add-hall').addEventListener('click', () => { S.halls.push({ name: `복도${S.halls.length + 1}`, grades: [], count: 1 }); renderData(); invalidate(); });
$('make-rooms').addEventListener('click', (e) => {
  if (e.target.id !== 'mk-go') return;
  const asst = $('mk-asst').value, hall = $('mk-hall').checked;
  S.rooms = []; S.halls = hall ? [] : S.halls;
  for (const inp of document.querySelectorAll('#make-rooms [data-g]')) {
    const g = +inp.dataset.g, n = +inp.value;
    for (let c = 1; c <= n; c++) S.rooms.push({ name: `${g}-${c}`, grade: g, chief: 1, assistant: asst === 'all' || (asst === '1' && g === 1) ? 1 : 0 });
    if (hall && n > 0) S.halls.push({ name: `${g}학년 복도`, grades: [g], count: 1 });
  }
  renderData(); invalidate();
});
$('times').addEventListener('input', (e) => { const p = e.target.dataset.p; if (!p) return; S.times[p] = S.times[p] || ['', '']; S.times[p][+e.target.dataset.k] = e.target.value; schedulePrepare(); });
$('year').addEventListener('input', () => { S.year = +$('year').value || S.year; schedulePrepare(); });
$('r-subject').addEventListener('change', () => { S.rules.own_subject = $('r-subject').value; invalidate(); });
$('r-homeroom').addEventListener('change', () => { S.rules.homeroom = $('r-homeroom').checked; invalidate(); });
$('r-day').addEventListener('input', () => { S.rules.max_per_day = Math.max(0, +$('r-day').value || 0); invalidate(); });
$('r-run').addEventListener('input', () => { S.rules.max_consecutive = Math.max(0, +$('r-run').value || 0); invalidate(); });
for (const k of ['edge', 'hall', 'role', 'repeat']) $('w-' + k).addEventListener('change', () => { S.soft[k] = $('w-' + k).checked; });
$('go').addEventListener('click', () => { S.seed = newSeed(); S.edited = false; assign(false); });
$('repair').addEventListener('click', () => { S.edited = false; assign(false, true); });
$('again').addEventListener('click', () => { S.seed = newSeed(); S.edited = false; assign(true, !!S.changes); });
$('stop').addEventListener('click', () => { stopFlag = true; if (engine?.cancel) engine.cancel(); });
$('unlock').addEventListener('click', () => { S.locks = []; renderResult(); });
$('facts').addEventListener('click', (e) => { const b = e.target.closest('[data-fix]'); if (b) applyFix(b.dataset.fix, +b.dataset.i); });
for (const b of document.querySelectorAll('.tabs [data-tab]')) b.addEventListener('click', () => { S.tab = b.dataset.tab; renderResult(); });
$('by-teacher').addEventListener('click', (e) => { const b = e.target.closest('[data-lock]'); if (b) toggleLock(+b.dataset.lock); });
$('by-room').addEventListener('click', (e) => {
  const p = e.target.closest('.pin'); if (p) { toggleLock(+p.dataset.lock); return; }
  const b = e.target.closest('[data-edit]'); if (b) openEditor(b);
});
$('title').addEventListener('input', () => { S.title = $('title').value; });
$('print').addEventListener('click', () => window.print());
$('get-xlsx').addEventListener('click', getXlsx);
$('get-ics').addEventListener('click', getIcs);
$('get-work').addEventListener('click', getWork);
// warm the engine up while the teacher reads the page
getEngine().catch(() => {});
}
