{
// The WASM engine (base64, filled in by build.py). Solving runs in a Web Worker started for
// each search (so "stop" can end it at once and keep the best roster reported so far);
// checking a hand edit and writing the workbook run on a copy here, they take milliseconds.
const WASM_B64 = '__WASM_B64__';
const $ = (id) => document.getElementById(id);
const el = (tag, props = {}, ...kids) => {
  const e = document.createElement(tag);
  for (const [k, v] of Object.entries(props)) {
    if (k === 'class') e.className = v;
    else if (k === 'text') e.textContent = v;
    else if (k.startsWith('on')) e.addEventListener(k.slice(2), v);
    else if (v !== undefined && v !== null && v !== false) e.setAttribute(k, v === true ? '' : v);
  }
  for (const c of kids) if (c != null) e.append(c);
  return e;
};
const WEEK = ['일', '월', '화', '수', '목', '금', '토'];
const OFF = 'O';
const FIXED_HOLIDAYS = { 1: [1], 3: [1], 5: [5], 6: [6], 8: [15], 10: [3, 9], 12: [25] };

// ---- engine
let modP = null;
const getModule = () => (modP ??= WebAssembly.compile(Uint8Array.from(atob(WASM_B64), (c) => c.charCodeAt(0))));
let local = null;
async function engine() {
  if (!local) {
    const inst = await WebAssembly.instantiate(await getModule(), { env: { now_ms: () => performance.now(), progress: () => {} } });
    local = inst.exports;
  }
  return local;
}
async function call(op, text, opts) {
  try { return drCall(await engine(), op, new TextEncoder().encode(text), opts); }
  catch (e) { local = null; throw e; }
}
const WORKER = drCall.toString() + `
let ex = null;
onmessage = async (e) => {
  const m = e.data;
  try {
    const inst = await WebAssembly.instantiate(m.module, { env: {
      now_ms: () => performance.now(),
      progress: (p, l) => postMessage({ progress: JSON.parse(new TextDecoder().decode(new Uint8Array(ex.memory.buffer, p >>> 0, l).slice())) }),
    } });
    ex = inst.exports;
    const r = drCall(ex, 'solve', new TextEncoder().encode(m.model), m.opts);
    postMessage({ done: r.meta });
  } catch (err) { postMessage({ failed: String(err) }); }
};`;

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
const RULES = [
  { key: 'cover_min', text: '필요 인원 채우기', soft: true },
  { key: 'cover_max', text: '최대 인원 넘기지 않기', soft: true },
  { key: 'skill', text: '경력자 인원 채우기 (2번에서 정함)', soft: true },
  { key: 'forbid', text: '하지 않을 순서', input: ['patterns', 'text'] },
  { key: 'night_row', text: '밤 근무 연속 최대 {max}일', nums: { max: 3 } },
  { key: 'off_after_night', text: '밤 근무 묶음 뒤 {days}일 쉬기', nums: { days: 2 }, soft: true },
  { key: 'work_row', text: '연속 근무 최대 {max}일', nums: { max: 5 } },
  { key: 'off_count', text: '한 달 휴무 {min}~{max}일', nums: { min: 9, max: 11 }, soft: true },
  { key: 'night_count', text: '한 달 밤 근무 최대 {max}번', nums: { max: 7 }, soft: true },
  { key: 'fair_nights', text: '밤 근무 고르게 나누기', fair: true },
  { key: 'fair_weekends', text: '주말 근무 고르게 나누기', fair: true },
  { key: 'fair_holidays', text: '공휴일 근무 고르게 나누기', fair: true },
];
const WEIGHTS = { cover_min: 100, cover_max: 20, skill: 60, forbid: 50, night_row: 50, off_after_night: 30, work_row: 40, off_count: 20, night_count: 20, requests: 10, fair_nights: 3, fair_weekends: 2, fair_holidays: 2 };
const WEIGHT_NAMES = { cover_min: '필요 인원 1명 부족', cover_max: '최대 인원 1명 초과', skill: '경력자 1명 부족', forbid: '하지 않을 순서 1번', night_row: '밤 근무 연속 초과 1번', off_after_night: '밤 근무 뒤 쉬는 날에 근무 1번', work_row: '연속 근무 초과 1번', off_count: '휴무 범위 밖 1일', night_count: '밤 근무 최대 초과 1번', requests: '가능하면 요청 1개 못 들어줌', fair_nights: '밤 근무 고른 몫에서 1번 벗어남', fair_weekends: '주말 근무 고른 몫에서 1번 벗어남', fair_holidays: '공휴일 근무 고른 몫에서 1번 벗어남' };

function defaultRules() {
  const r = {};
  for (const d of RULES) {
    r[d.key] = { on: true, hard: !d.soft && !d.fair, weight: WEIGHTS[d.key], ...(d.nums || {}) };
  }
  r.forbid.patterns = 'N-D, N-E, E-D, N-O-D';
  r.requests = { on: true, hard: false, weight: WEIGHTS.requests };
  return r;
}
const S = {
  year: 0, month: 0, holidays: new Set(),
  shifts: [
    { code: 'D', name: '낮', night: false, min: 4, max: 5, wmin: 3, wmax: 4 },
    { code: 'E', name: '저녁', night: false, min: 4, max: 5, wmin: 3, wmax: 4 },
    { code: 'N', name: '밤', night: true, min: 3, max: 3, wmin: 3, wmax: 3 },
  ],
  grades: ['신규', '일반', '책임'],
  people: [],
  skill: { on: true, grade: 2, min: 1 },
  rules: defaultRules(),
  brush: { code: OFF, hard: false },
  result: null, // { rows, meta (check report), status, solved }
};
const days = () => new Date(S.year, S.month, 0).getDate();
const dow = (d) => new Date(S.year, S.month - 1, d).getDay();
const isWeekend = (d) => dow(d) === 0 || dow(d) === 6;
const codes = () => [...S.shifts.map((s) => s.code), OFF];
const codeClass = (c) => {
  if (c === OFF) return 'c-O';
  if (['D', 'E', 'N'].includes(c)) return 'c-' + c;
  const i = S.shifts.findIndex((s) => s.code === c);
  return 'c-x' + ((i % 3) + 1);
};
const newPerson = (name = '', grade = 1) => ({ name, grade, cannot: [], prev: ['', '', ''], req: {}, pin: {} });

function fixedHolidays() {
  S.holidays = new Set((FIXED_HOLIDAYS[S.month] || []).filter((d) => d <= days()));
}
function offDefaults() {
  let n = 0;
  for (let d = 1; d <= days(); d++) if (isWeekend(d) || S.holidays.has(d)) n++;
  S.rules.off_count.min = n;
  S.rules.off_count.max = n + 2;
}

// ---- model JSON (the settings file is this, plus the roster when there is one)
function modelJSON() {
  const mm = String(S.month).padStart(2, '0');
  const cover = {};
  for (const s of S.shifts) {
    const n = (v) => (v === '' || v == null || Number.isNaN(+v) ? null : +v);
    cover[s.code] = { min: n(s.min) ?? 0, max: n(s.max), weekend_min: n(s.wmin) ?? n(s.min) ?? 0, weekend_max: n(s.wmax) };
  }
  const requests = [], pins = [];
  S.people.forEach((p, who) => {
    for (const [d, q] of Object.entries(p.req)) requests.push({ who, day: +d, code: q.code, hard: q.hard });
    for (const [d, c] of Object.entries(p.pin)) pins.push({ who, day: +d, code: c });
  });
  const r = S.rules;
  const rule = (k, extra = {}) => ({ on: r[k].on, hard: r[k].hard, weight: +r[k].weight || 0, ...extra });
  return {
    app: 'anollim-dutyroster', version: 1,
    start: `${S.year}-${mm}-01`, days: days(),
    holidays: [...S.holidays].sort((a, b) => a - b),
    shifts: S.shifts.map((s) => ({ code: s.code, name: s.name, night: s.night })),
    off: { code: OFF, name: '휴무' },
    grades: S.grades,
    people: S.people.map((p, i) => {
      const prev = [];
      for (const c of p.prev) { if (c) prev.push(c); else prev.length = 0; }
      return { name: p.name.trim() || `${i + 1}번`, grade: p.grade, cannot: p.cannot, prev };
    }),
    cover,
    skill: S.skill.on ? S.shifts.map((s) => ({ shift: s.code, grade: S.skill.grade, min: +S.skill.min || 1 })) : [],
    requests, pins,
    rules: {
      cover_min: rule('cover_min'), cover_max: rule('cover_max'), skill: rule('skill', { on: r.skill.on && S.skill.on }),
      forbid: rule('forbid', { patterns: String(r.forbid.patterns || '').split(/[,\s]+/).filter(Boolean) }),
      night_row: rule('night_row', { max: +r.night_row.max }), off_after_night: rule('off_after_night', { days: +r.off_after_night.days }),
      work_row: rule('work_row', { max: +r.work_row.max }), off_count: rule('off_count', { min: +r.off_count.min, max: +r.off_count.max }),
      night_count: rule('night_count', { max: +r.night_count.max }), requests: rule('requests'),
      fair_nights: rule('fair_nights'), fair_weekends: rule('fair_weekends'), fair_holidays: rule('fair_holidays'),
    },
  };
}

function applyModel(j) {
  const [y, m] = String(j.start || '').split('-').map(Number);
  if (!y || !m) throw new Error('시작 날짜가 없어요');
  S.year = y; S.month = m;
  S.holidays = new Set((j.holidays || []).map(Number));
  S.grades = Array.isArray(j.grades) && j.grades.length ? j.grades.map(String) : ['일반'];
  S.shifts = (j.shifts || []).map((s) => {
    const c = (j.cover || {})[s.code] || {};
    return { code: s.code, name: s.name || s.code, night: !!s.night, min: c.min ?? 0, max: c.max ?? '', wmin: c.weekend_min ?? c.min ?? 0, wmax: c.weekend_max ?? c.max ?? '' };
  });
  const gradeIndex = (g) => (typeof g === 'string' ? Math.max(0, S.grades.indexOf(g)) : Math.min(+g || 0, S.grades.length - 1));
  S.people = (j.people || []).map((p) => {
    const q = newPerson(p.name || '', gradeIndex(p.grade));
    q.cannot = (p.cannot || []).filter((c) => S.shifts.some((s) => s.code === c));
    const prev = (p.prev || []).slice(-3);
    q.prev = [...Array(3 - prev.length).fill(''), ...prev];
    return q;
  });
  for (const q of j.requests || []) if (S.people[q.who]) S.people[q.who].req[q.day] = { code: q.code, hard: !!q.hard };
  for (const q of j.pins || []) if (S.people[q.who]) S.people[q.who].pin[q.day] = q.code;
  const sk = (j.skill || [])[0];
  S.skill = sk ? { on: true, grade: gradeIndex(sk.grade), min: sk.min || 1 } : { on: false, grade: S.grades.length - 1, min: 1 };
  S.rules = defaultRules();
  for (const [k, v] of Object.entries(j.rules || {})) {
    if (!S.rules[k]) continue;
    Object.assign(S.rules[k], v);
    if (k === 'forbid' && Array.isArray(v.patterns)) S.rules.forbid.patterns = v.patterns.join(', ');
  }
  S.result = null;
  if (j.roster && Array.isArray(j.roster.rows) && j.roster.rows.length === S.people.length) S.result = { rows: j.roster.rows, status: 'loaded' };
}

// ---- inputs
function fillMonthPickers() {
  const ys = $('year'), ms = $('month');
  ys.replaceChildren(...[-1, 0, 1, 2].map((k) => { const y = new Date().getFullYear() + k; return el('option', { value: y, text: `${y}년` }); }));
  ms.replaceChildren(...Array.from({ length: 12 }, (_, i) => el('option', { value: i + 1, text: `${i + 1}월` })));
}
function renderMonth() {
  if (![...$('year').options].some((o) => +o.value === S.year)) $('year').append(el('option', { value: S.year, text: `${S.year}년` }));
  $('year').value = S.year; $('month').value = S.month;
  let we = 0;
  for (let d = 1; d <= days(); d++) if (isWeekend(d) || S.holidays.has(d)) we++;
  $('month-info').textContent = `${days()}일 · 주말·공휴일 ${we}일`;
}
function changed() { // inputs changed after a roster was made: it no longer matches
  if (S.result && S.result.rows.length !== S.people.length) S.result = null;
  if (S.result) recheck();
}

function renderPeople() {
  const t = $('people');
  const head = el('tr', {}, el('th', { text: '이름' }), el('th', { text: '등급' }), el('th', { text: '못 하는 근무' }), el('th', { text: '지난달 마지막 사흘' }), el('th'));
  const rows = S.people.map((p, i) => {
    const name = el('input', { type: 'text', value: p.name, 'aria-label': `${i + 1}번째 사람 이름`, oninput: (e) => { p.name = e.target.value; } , onchange: () => { renderReq(); if (S.result) renderResult(); } });
    const grade = el('select', { 'aria-label': `${p.name || i + 1} 등급`, onchange: (e) => { p.grade = +e.target.value; changed(); } }, ...S.grades.map((g, gi) => el('option', { value: gi, text: g, selected: gi === p.grade })));
    const cannot = el('span', {}, ...S.shifts.map((s) => el('label', { class: 'chk' }, el('input', { type: 'checkbox', checked: p.cannot.includes(s.code), onchange: (e) => { p.cannot = e.target.checked ? [...p.cannot, s.code] : p.cannot.filter((c) => c !== s.code); changed(); } }), s.code)));
    const prev = el('span', {}, ...p.prev.map((c, k) => el('select', { 'aria-label': `지난달 끝에서 ${3 - k}번째 날`, onchange: (e) => { p.prev[k] = e.target.value; changed(); } }, el('option', { value: '', text: '–' }), ...codes().map((x) => el('option', { value: x, text: x, selected: x === c })))));
    const del = el('button', { type: 'button', class: 'x', 'aria-label': `${p.name || i + 1} 빼기`, text: '✕', onclick: () => { S.people.splice(i, 1); S.result = null; renderAll(); } });
    return el('tr', {}, el('td', {}, name), el('td', {}, grade), el('td', {}, cannot), el('td', {}, prev), el('td', {}, del));
  });
  t.replaceChildren(el('thead', {}, head), el('tbody', {}, ...rows));
  $('grades').value = S.grades.join(', ');
}

function renderShifts() {
  const t = $('shifts');
  const head = el('tr', {}, ...['코드', '이름', '밤 근무', '평일 최소', '평일 최대', '주말·공휴일 최소', '주말·공휴일 최대', ''].map((h) => el('th', { text: h })));
  const rows = S.shifts.map((s, i) => {
    const num = (k) => el('input', { type: 'number', min: 0, max: 99, value: s[k], 'aria-label': `${s.code} ${k}`, onchange: (e) => { s[k] = e.target.value; changed(); } });
    return el('tr', {},
      el('td', {}, el('input', { type: 'text', value: s.code, maxlength: 4, style: 'width:4em', 'aria-label': '근무 코드', onchange: (e) => {
        const v = e.target.value.trim();
        if (!v || v === OFF || S.shifts.some((x, k) => k !== i && x.code === v)) { e.target.value = s.code; return; }
        const old = s.code; s.code = v;
        for (const p of S.people) {
          p.cannot = p.cannot.map((c) => (c === old ? v : c)); p.prev = p.prev.map((c) => (c === old ? v : c));
          for (const q of Object.values(p.req)) if (q.code === old) q.code = v;
          for (const d of Object.keys(p.pin)) if (p.pin[d] === old) p.pin[d] = v;
        }
        S.result = null; renderAll();
      } })),
      el('td', {}, el('input', { type: 'text', value: s.name, style: 'width:6em', 'aria-label': '근무 이름', onchange: (e) => { s.name = e.target.value; } })),
      el('td', {}, el('input', { type: 'checkbox', checked: s.night, 'aria-label': `${s.code} 밤 근무`, onchange: (e) => { s.night = e.target.checked; changed(); } })),
      el('td', {}, num('min')), el('td', {}, num('max')), el('td', {}, num('wmin')), el('td', {}, num('wmax')),
      el('td', {}, S.shifts.length > 1 ? el('button', { type: 'button', class: 'x', 'aria-label': `${s.code} 빼기`, text: '✕', onclick: () => {
        S.shifts.splice(i, 1);
        for (const p of S.people) {
          p.cannot = p.cannot.filter((c) => c !== s.code); p.prev = p.prev.map((c) => (c === s.code ? '' : c));
          for (const [d, q] of Object.entries(p.req)) if (q.code === s.code) delete p.req[d];
          for (const [d, c] of Object.entries(p.pin)) if (c === s.code) delete p.pin[d];
        }
        S.result = null; renderAll();
      } }) : null));
  });
  t.replaceChildren(el('thead', {}, head), el('tbody', {}, ...rows));
  $('skill-on').checked = S.skill.on;
  $('skill-grade').replaceChildren(...S.grades.map((g, i) => el('option', { value: i, text: `'${g}'`, selected: i === S.skill.grade })));
  $('skill-min').value = S.skill.min;
}

function renderRules() {
  const box = $('rules');
  box.replaceChildren(...RULES.map((d) => {
    const r = S.rules[d.key];
    const parts = [];
    const re = /\{(\w+)\}/g;
    let last = 0, m;
    while ((m = re.exec(d.text))) {
      parts.push(d.text.slice(last, m.index));
      const k = m[1];
      parts.push(el('input', { type: 'number', min: 0, max: 62, value: r[k], 'aria-label': `${d.text.replace(/\{\w+\}/g, '…')} ${k}`, onchange: (e) => { r[k] = +e.target.value; changed(); } }));
      last = re.lastIndex;
    }
    parts.push(d.text.slice(last));
    if (d.input) parts.push(' ', el('input', { type: 'text', value: r.patterns, class: 'pat', 'aria-label': '하지 않을 순서', title: '근무 코드를 -로 잇고 쉼표로 나눠요. O는 휴무', onchange: (e) => { r.patterns = e.target.value; changed(); } }));
    const kids = [el('input', { type: 'checkbox', checked: r.on, 'aria-label': d.text.replace(/\{\w+\}/g, '…'), onchange: (e) => { r.on = e.target.checked; changed(); } }), el('span', { class: 'txt' }, ...parts)];
    if (!d.fair) kids.push(el('select', { class: 'kind', 'aria-label': '꼭 또는 가능하면', onchange: (e) => { r.hard = e.target.value === 'hard'; changed(); } }, el('option', { value: 'hard', text: '꼭', selected: r.hard }), el('option', { value: 'soft', text: '가능하면', selected: !r.hard })));
    return el('div', { class: 'rule' }, ...kids);
  }));
  $('weights').replaceChildren(...Object.keys(WEIGHTS).map((k) => el('label', {}, WEIGHT_NAMES[k], el('input', { type: 'number', min: 0, max: 100000, value: S.rules[k].weight, onchange: (e) => { S.rules[k].weight = +e.target.value; changed(); } }))));
}

function renderBrushes() {
  const list = [{ code: OFF, hard: false, text: '휴무 요청' }, { code: OFF, hard: true, text: '꼭 휴무 (연차)' }, ...S.shifts.map((s) => ({ code: s.code, hard: false, text: `${s.code} 요청` })), { code: null, text: '지우개' }];
  $('brushes').replaceChildren(...list.map((b) => el('button', { type: 'button', role: 'radio', 'aria-checked': String(S.brush.code === b.code && !!S.brush.hard === !!b.hard), text: b.text, onclick: () => { S.brush = { code: b.code, hard: !!b.hard }; renderBrushes(); } })));
}

function dayHead(d, clickable) {
  const cls = [S.holidays.has(d) ? 'hol' : '', isWeekend(d) ? 'we' : ''].join(' ').trim();
  const label = el('span', {}, `${d}`, el('br'), WEEK[dow(d)]);
  if (!clickable) return el('th', { class: cls, scope: 'col' }, label);
  return el('th', { class: cls, scope: 'col' }, el('button', { type: 'button', class: 'dh', title: '공휴일 표시', 'aria-label': `${d}일 공휴일 ${S.holidays.has(d) ? '해제' : '표시'}`, 'aria-pressed': String(S.holidays.has(d)), onclick: () => { S.holidays.has(d) ? S.holidays.delete(d) : S.holidays.add(d); renderMonth(); renderReq(); changed(); if (S.result) renderResult(); } }, label));
}

function renderReq() {
  const n = days();
  const head = el('tr', {}, el('th', { class: 'name', text: '이름' }), ...Array.from({ length: n }, (_, i) => dayHead(i + 1, true)));
  const rows = S.people.map((p, pi) => el('tr', {}, el('th', { class: 'name', scope: 'row', text: p.name || `${pi + 1}번` }), ...Array.from({ length: n }, (_, i) => {
    const d = i + 1, q = p.req[d];
    const b = el('button', { type: 'button', class: q ? codeClass(q.code) + (q.hard ? ' req-hard' : '') : '', 'aria-label': `${p.name} ${d}일 ${q ? q.code + (q.hard ? ' 꼭' : ' 요청') : '요청 없음'}`, text: q ? (q.hard ? q.code + '!' : q.code) : '', onclick: () => {
      const br = S.brush;
      if (br.code === null || (q && q.code === br.code && q.hard === br.hard)) delete p.req[d];
      else p.req[d] = { code: br.code, hard: br.hard };
      renderReq(); changed();
    } });
    return el('td', {}, b);
  })));
  $('req').replaceChildren(el('thead', {}, head), el('tbody', {}, ...rows));
}

function renderAll() {
  renderMonth(); renderPeople(); renderShifts(); renderRules(); renderBrushes(); renderReq();
  if (S.result) renderResult(); else $('result').hidden = true;
}

// ---- solving
let worker = null, best = null, timer = null;
function setBusy(on) {
  $('solve').disabled = on; $('resolve').disabled = on;
  $('stop').hidden = !on; $('progress').hidden = !on;
}
function validate(model) {
  if (!model.people.length) return '사람을 먼저 넣어 주세요 (1번).';
  if (!model.shifts.length) return '근무 종류가 없어요 (2번).';
  return null;
}
async function solve() {
  const model = modelJSON();
  const err = validate(model);
  const st = $('solve-status');
  st.className = 'status';
  if (err) { st.textContent = err; st.className = 'status err'; return; }
  const seconds = +$('seconds').value;
  const text = JSON.stringify(model);
  best = null;
  setBusy(true);
  st.textContent = '';
  const t0 = performance.now();
  const tick = () => {
    const el_ = (performance.now() - t0) / 1000;
    $('bar').style.width = Math.min(100, (el_ / seconds) * 100) + '%';
    $('progress-text').textContent = best ? `더 나은 근무표를 찾는 중… 지금 벌점 ${best.cost} (${Math.floor(el_)}초 / ${seconds}초)` : `근무표를 찾는 중… (${Math.floor(el_)}초 / ${seconds}초)`;
  };
  tick();
  timer = setInterval(tick, 250);
  const finish = async (meta) => {
    clearInterval(timer); timer = null; worker = null;
    setBusy(false);
    if (meta.error) { st.textContent = meta.error; st.className = 'status err'; return; }
    if (!meta.result) { st.textContent = '시간 안에 근무표를 찾지 못했어요. 찾는 시간을 늘리거나 꼭 지킬 조건을 줄여 보세요.'; st.className = 'status err'; return; }
    S.result = { rows: meta.result.rows, meta: meta.result, status: meta.status, solved: meta };
    renderResult();
    $('result').scrollIntoView({ behavior: 'smooth', block: 'start' });
  };
  let w;
  try {
    w = new Worker(URL.createObjectURL(new Blob([WORKER], { type: 'text/javascript' })));
  } catch {
    w = null;
  }
  if (!w) { // no worker: solve here (the page waits)
    await new Promise((r) => setTimeout(r, 50));
    try { finish(drCall(await engine(), 'solve', new TextEncoder().encode(text), { seconds }).meta); } catch (e) { finish({ error: String(e) }); }
    return;
  }
  worker = w;
  w.onmessage = (e) => {
    const m = e.data;
    if (m.progress) { best = m.progress; showLive(best.rows); return; }
    if (m.done) { w.terminate(); finish(m.done); return; }
    if (m.failed) { w.terminate(); finish({ error: '계산 중 문제가 생겼어요: ' + m.failed }); }
  };
  w.onerror = (e) => { w.terminate(); finish({ error: '계산을 시작하지 못했어요: ' + (e.message || e) }); };
  w.postMessage({ module: await getModule(), model: text, opts: { seconds } });
}
async function stop() {
  if (!worker) return;
  worker.terminate(); worker = null;
  clearInterval(timer); timer = null;
  setBusy(false);
  if (!best) { $('solve-status').textContent = '멈췄어요. 아직 찾은 근무표가 없어요.'; return; }
  S.result = { rows: best.rows, status: 'stopped' };
  await recheck();
}
let liveAt = 0;
async function showLive(rows) {
  const now = performance.now();
  if (now - liveAt < 600) return;
  liveAt = now;
  S.result = { rows, status: 'searching' };
  await recheck();
}

// ---- result
async function recheck() {
  if (!S.result) return;
  try {
    const { meta } = await call('check', JSON.stringify(modelJSON()), { rows: S.result.rows });
    if (meta.error) { $('solve-status').textContent = meta.error; $('solve-status').className = 'status err'; return; }
    S.result.meta = meta;
  } catch (e) { $('solve-status').textContent = String(e); return; }
  renderResult();
}

function headline(meta, status) {
  const v = meta.violations;
  const short = v.filter((x) => x.rule === 'cover_min').reduce((a, x) => a + x.how_much, 0);
  const hard = v.filter((x) => x.hard);
  if (status === 'searching') return '찾는 중… 지금까지 가장 좋은 근무표';
  if (hard.length) {
    if (status === 'conflict') return `꼭 지킬 조건끼리 부딪혀요. 가장 적게 어긴 근무표예요 (${hard.length}곳)`;
    return `꼭 지킬 조건을 ${hard.length}곳 어겼어요`;
  }
  if (short) return `사람이 모자라 ${short}자리가 비어요`;
  if (!v.length) return '정한 조건을 모두 지킨 근무표예요';
  const tail = status === 'optimal' ? ' (이보다 나은 근무표는 없어요)' : '';
  return `근무표를 짰어요. 가능하면 조건 ${v.length}곳은 못 지켰어요${tail}`;
}

function renderResult() {
  const R = S.result;
  if (!R || !R.meta) return;
  const meta = R.meta, n = days(), cs = codes();
  $('result').hidden = false;
  $('headline').textContent = headline(meta, R.status);
  const st = meta.stats;
  const v = meta.violations;
  const reqTotal = S.people.reduce((a, p) => a + Object.keys(p.req).length, 0);
  const reqMiss = v.filter((x) => x.rule === 'request').length;
  const facts = [];
  const short = v.filter((x) => x.rule === 'cover_min').reduce((a, x) => a + x.how_much, 0);
  facts.push([short ? `부족 <b>${short}</b>자리` : '부족 <b>0</b>', !short]);
  if (reqTotal) facts.push([`요청 <b>${reqTotal - reqMiss}</b>/${reqTotal}개 반영`, !reqMiss]);
  if (S.shifts.some((s) => s.night)) facts.push([`밤 근무 차이 <b>${st.spread.nights}</b>번`, st.spread.nights <= 1]);
  facts.push([`주말 근무 차이 <b>${st.spread.weekends}</b>번`, st.spread.weekends <= 1]);
  facts.push([`벌점 <b>${meta.cost}</b>`, meta.cost === 0]);
  const cap = R.solved?.capacity;
  if (cap && cap.short > 0) facts.push([`필요한 근무 ${cap.needed}칸, 휴무를 지키면 할 수 있는 근무 ${cap.possible}칸`, false]);
  $('facts').replaceChildren(...facts.map(([h, good]) => { const li = el('li', { class: good ? 'good' : '' }); li.innerHTML = h; return li; }));

  // problems per cell / person / day
  const cellWhy = new Map(), personWhy = new Map(), dayWhy = new Map(), reqMissSet = new Set();
  const add = (map, k, t) => { if (!map.has(k)) map.set(k, []); map.get(k).push(t); };
  for (const x of v) {
    if (x.rule === 'request') reqMissSet.add(`${x.who}:${x.day}`);
    if (['cover_min', 'cover_max', 'skill'].includes(x.rule)) { add(dayWhy, x.day, x.text); continue; }
    if (x.who == null) continue;
    if (x.day != null) {
      const len = Math.max(1, x.span - x.prev);
      for (let d = x.day; d < x.day + len && d <= n; d++) add(cellWhy, `${x.who}:${d}`, x.text);
    } else add(personWhy, x.who, x.text);
  }

  const head = el('tr', {}, el('th', { class: 'name', text: '이름' }), ...Array.from({ length: n }, (_, i) => dayHead(i + 1, false)), ...cs.map((c) => el('th', { text: c })), el('th', { text: '주말' }), el('th', { text: '공휴' }));
  const rows = S.people.map((p, pi) => {
    const pw = personWhy.get(pi);
    const nameCell = el('th', { class: 'name' + (pw ? ' bad-name' : ''), scope: 'row', title: pw ? pw.join('\n') : '' }, p.name || `${pi + 1}번`, pw ? ' ⚠' : '');
    const cells = Array.from({ length: n }, (_, i) => {
      const d = i + 1, c = R.rows[pi][i];
      const why = cellWhy.get(`${pi}:${d}`);
      const cls = [codeClass(c), why ? 'bad' : '', p.pin[d] ? 'pinned' : '', reqMissSet.has(`${pi}:${d}`) ? 'req-miss' : ''].filter(Boolean).join(' ');
      return el('td', {}, el('button', { type: 'button', class: cls, text: c, title: why ? why.join('\n') : '', 'data-p': pi, 'data-d': d, 'aria-label': `${p.name} ${d}일 ${c}${p.pin[d] ? ' 고정' : ''}${why ? ' 문제: ' + why.join(', ') : ''}`, onclick: (e) => openMenu(e.currentTarget, pi, d, why) }));
    });
    const s = st.people[pi];
    const stats = [...s.per_code.map((k, ci) => el('td', { class: 'stat' + (pw && ci === cs.length - 1 && v.some((x) => x.who === pi && x.rule === 'off_count') ? ' bad' : ''), text: k })), el('td', { class: 'stat', text: s.weekends }), el('td', { class: 'stat', text: s.holidays })];
    return el('tr', {}, nameCell, ...cells, ...stats);
  });
  const counts = S.shifts.map((s, si) => el('tr', { class: 'count' }, el('th', { class: 'name', scope: 'row', text: `${s.code} 인원` }), ...Array.from({ length: n }, (_, i) => {
    const why = dayWhy.get(i + 1)?.filter((t) => t.includes(` ${s.code} `) || t.includes(` ${s.code}에`));
    return el('td', { class: why && why.length ? 'short' : '', title: why ? why.join('\n') : '', text: st.per_day[si][i] });
  })));
  $('roster').replaceChildren(el('thead', {}, head), el('tbody', {}, ...rows, ...counts));

  const hard = v.filter((x) => x.hard), soft = v.filter((x) => !x.hard);
  $('problems-title').textContent = v.length ? `지키지 못한 조건 ${v.length}곳` : '지키지 못한 조건이 없어요';
  const items = [...hard, ...soft].slice(0, 400).map((x) => el('li', { class: x.hard ? 'hard' : '' }, el('span', { class: 'tag', text: x.hard ? '꼭' : '가능하면' }), x.text));
  if (v.length > 400) items.push(el('li', { text: `…그리고 ${v.length - 400}곳 더 (엑셀 파일의 '점검' 시트에 모두 있어요)` }));
  $('problems').replaceChildren(...items);
  const sv = R.solved;
  $('tech-text').textContent = sv ? `변수 ${sv.size.vars.toLocaleString()}개, 꼭 지킬 절 ${sv.size.hard.toLocaleString()}개, 가능하면 절 ${sv.size.soft.toLocaleString()}개 · ${(sv.elapsed_ms / 1000).toFixed(1)}초 동안 ${sv.improvements}번 나아짐 · 벌점 ${sv.cost ?? '-'} (증명된 아래 한계 ${sv.lower_bound}) · 결과: ${{ optimal: '최적', best: '시간 안 최선', conflict: '꼭 지킬 조건 완화', notfound: '못 찾음' }[sv.status] || sv.status}` : '손으로 고친 근무표 (점검만 했어요)';
}

// ---- cell menu: change the code, fix or unfix
const menu = $('menu');
function closeMenu() { menu.hidden = true; menu.replaceChildren(); }
function openMenu(btn, p, d, why) {
  const person = S.people[p];
  const kids = [];
  kids.push(el('p', { text: `${person.name} · ${d}일(${WEEK[dow(d)]})` }));
  if (why) for (const w of why) kids.push(el('p', { class: 'why', text: w }));
  for (const c of codes()) kids.push(el('button', { type: 'button', class: codeClass(c), text: c, 'aria-label': `${c}로 바꾸고 고정`, onclick: () => { setCell(p, d, c); } }));
  const pinned = !!person.pin[d];
  kids.push(el('button', { type: 'button', class: 'wide', text: pinned ? '고정 풀기' : '📌 이 칸 고정', onclick: () => { if (pinned) delete person.pin[d]; else person.pin[d] = S.result.rows[p][d - 1]; closeMenu(); renderResult(); } }));
  menu.replaceChildren(...kids);
  menu.hidden = false;
  const r = btn.getBoundingClientRect(), host = $('result').offsetParent || document.body;
  const hr = host.getBoundingClientRect();
  menu.style.left = Math.max(4, Math.min(r.left - hr.left, hr.width - 260)) + 'px';
  menu.style.top = (r.bottom - hr.top + 4) + 'px';
  menu.querySelector('button')?.focus();
}
async function setCell(p, d, c) {
  S.result.rows[p][d - 1] = c;
  S.people[p].pin[d] = c; // a hand edit is kept when solving again
  S.result.status = 'edited';
  S.result.solved = null;
  closeMenu();
  await recheck();
  $('roster').querySelector(`button[data-p="${p}"][data-d="${d}"]`)?.focus();
}
document.addEventListener('click', (e) => { if (!menu.hidden && !menu.contains(e.target) && !e.target.closest('#roster')) closeMenu(); });
document.addEventListener('keydown', (e) => { if (e.key === 'Escape' && !menu.hidden) closeMenu(); });

// ---- files
const stamp = () => `${S.year}년 ${S.month}월`;
async function getXlsx() {
  const gs = $('get-status');
  try {
    const r = await call('xlsx', JSON.stringify(modelJSON()), { rows: S.result.rows, title: `${stamp()} 근무표` });
    if (r.meta.error) throw new Error(r.meta.error);
    await save(r.meta.filename, r.data, 'application/vnd.openxmlformats-officedocument.spreadsheetml.sheet');
    gs.textContent = `${r.meta.filename}을(를) 받았어요.`; gs.className = 'status';
  } catch (e) { gs.textContent = String(e.message || e); gs.className = 'status err'; }
}
function settingsText() {
  const j = modelJSON();
  if (S.result) j.roster = { rows: S.result.rows };
  return JSON.stringify(j, null, 1);
}
async function getSettings() {
  await save(`근무표 설정 ${stamp()}.json`, new TextEncoder().encode(settingsText()), 'application/json');
  $('get-status').textContent = '설정 파일을 받았어요. 다음 달에 "설정 파일 열기"로 다시 쓰세요.';
}
async function getWcnf() {
  const r = await call('wcnf', JSON.stringify(modelJSON()), {});
  if (r.meta.error) { $('get-status').textContent = r.meta.error; return; }
  await save(`근무표 ${stamp()}.wcnf`, r.data, 'text/plain');
}
const KEY = 'anollim-dutyroster-v1';
function saveLocal() {
  try { localStorage.setItem(KEY, settingsText()); $('get-status').textContent = '이 브라우저에 저장했어요. 다음에 "이 브라우저에 저장한 설정"을 누르면 불러와요.'; }
  catch { $('get-status').textContent = '이 브라우저에는 저장할 수 없어요. "설정 파일 받기"를 쓰세요.'; }
}
async function loadLocal() {
  let t = null;
  try { t = localStorage.getItem(KEY); } catch { t = null; }
  if (!t) { $('file-status').textContent = '이 브라우저에 저장한 설정이 없어요.'; return; }
  await loadText(t, '이 브라우저에 저장한 설정');
}
async function loadText(t, label) {
  const fs = $('file-status');
  try {
    applyModel(JSON.parse(t));
    renderAll();
    if (S.result) await recheck();
    fs.textContent = `${label}을(를) 불러왔어요.`; fs.className = 'status';
  } catch (e) { fs.textContent = `${label}을(를) 읽을 수 없어요: ${e.message || e}`; fs.className = 'status err'; }
}
function nextMonth() {
  const rows = S.result?.rows;
  if (rows) S.people.forEach((p, i) => { p.prev = rows[i].slice(-3); });
  for (const p of S.people) { p.req = {}; p.pin = {}; }
  S.month += 1;
  if (S.month > 12) { S.month = 1; S.year += 1; }
  fixedHolidays(); offDefaults();
  S.result = null;
  renderAll();
  $('people-card').scrollIntoView({ behavior: 'smooth' });
  $('file-status').textContent = `${stamp()}로 넘겼어요. 지난달 마지막 사흘을 옮겨 적었어요. 요청을 새로 넣어 주세요.`;
}

const EXAMPLE_NAMES = ['김민지', '이서연', '박지우', '최하은', '정수빈', '강예린', '조다은', '윤유진', '장가영', '임소희', '한나연', '오보람', '서지혜', '신은지'];
function example() {
  S.grades = ['신규', '일반', '책임'];
  S.shifts = [
    { code: 'D', name: '낮', night: false, min: 3, max: 4, wmin: 2, wmax: 3 },
    { code: 'E', name: '저녁', night: false, min: 3, max: 4, wmin: 2, wmax: 3 },
    { code: 'N', name: '밤', night: true, min: 2, max: 3, wmin: 2, wmax: 2 },
  ];
  const prevs = [['D', 'D', 'O'], ['N', 'N', 'O'], ['E', 'E', 'E'], ['O', 'N', 'N'], ['D', 'E', 'O'], ['N', 'O', 'O'], ['E', 'O', 'D']];
  S.people = EXAMPLE_NAMES.map((name, i) => {
    const p = newPerson(name, i < 6 ? 2 : i >= 11 ? 0 : 1);
    p.prev = [...prevs[i % prevs.length]];
    return p;
  });
  S.people[13].cannot = ['N'];
  S.people[2].req = { 10: { code: OFF, hard: true }, 11: { code: OFF, hard: true }, 12: { code: OFF, hard: true } };
  S.people[5].req = { 3: { code: OFF, hard: false }, 17: { code: OFF, hard: false } };
  S.people[8].req = { 20: { code: 'D', hard: false }, 21: { code: 'D', hard: false } };
  S.people[11].req = { 25: { code: OFF, hard: false } };
  S.skill = { on: true, grade: 2, min: 1 };
  S.rules = defaultRules();
  offDefaults();
  S.result = null;
  renderAll();
  $('file-status').textContent = '예시 병동(14명, 3교대)을 채웠어요. 이름은 지어낸 것이에요.';
}

// ---- wiring
fillMonthPickers();
{
  const t = new Date();
  S.year = t.getFullYear(); S.month = t.getMonth() + 2;
  if (S.month > 12) { S.month = 1; S.year += 1; }
}
fixedHolidays(); offDefaults();
$('year').addEventListener('change', (e) => { S.year = +e.target.value; fixedHolidays(); offDefaults(); S.result = null; renderAll(); });
$('month').addEventListener('change', (e) => { S.month = +e.target.value; fixedHolidays(); offDefaults(); S.result = null; renderAll(); });
$('add-person').addEventListener('click', () => { S.people.push(newPerson('', 1)); S.result = null; renderAll(); $('people').querySelector('tbody tr:last-child input')?.focus(); });
$('paste-people-open').addEventListener('click', () => { $('paste-people-box').hidden = !$('paste-people-box').hidden; });
$('paste-people-go').addEventListener('click', () => {
  const lines = $('paste-people').value.split(/\r?\n/).map((l) => l.split('\t').map((x) => x.trim())).filter((l) => l[0]);
  if (!lines.length) return;
  S.people = lines.map(([name, g]) => {
    let gi = 1;
    if (g) { const k = S.grades.indexOf(g); gi = k >= 0 ? k : Number.isInteger(+g) ? Math.min(+g, S.grades.length - 1) : 1; }
    return newPerson(name, Math.min(gi, S.grades.length - 1));
  });
  S.result = null; renderAll();
  $('file-status').textContent = `${S.people.length}명을 넣었어요.`;
});
$('grades').addEventListener('change', (e) => {
  const g = e.target.value.split(',').map((x) => x.trim()).filter(Boolean);
  if (!g.length) return;
  S.grades = g.slice(0, 10);
  for (const p of S.people) p.grade = Math.min(p.grade, S.grades.length - 1);
  S.skill.grade = Math.min(S.skill.grade, S.grades.length - 1);
  renderAll(); changed();
});
$('add-shift').addEventListener('click', () => {
  if (S.shifts.length >= 8) return;
  let k = 1; while (S.shifts.some((s) => s.code === 'S' + k)) k++;
  S.shifts.push({ code: 'S' + k, name: '근무' + k, night: false, min: 0, max: '', wmin: 0, wmax: '' });
  S.result = null; renderAll();
});
$('skill-on').addEventListener('change', (e) => { S.skill.on = e.target.checked; changed(); });
$('skill-grade').addEventListener('change', (e) => { S.skill.grade = +e.target.value; changed(); });
$('skill-min').addEventListener('change', (e) => { S.skill.min = +e.target.value || 1; changed(); });
$('paste-req-open').addEventListener('click', () => { $('paste-req-box').hidden = !$('paste-req-box').hidden; });
$('clear-req').addEventListener('click', () => { for (const p of S.people) p.req = {}; renderReq(); changed(); });
$('paste-req-go').addEventListener('click', () => {
  const lines = $('paste-req').value.split(/\r?\n/).map((l) => l.split('\t')).filter((l) => l.some((x) => x.trim()));
  let put = 0, unknown = 0;
  lines.forEach((cells, li) => {
    const name = cells[0].trim();
    let p = S.people.find((x) => x.name.trim() === name);
    if (!p && S.people[li] && !name) p = S.people[li];
    if (!p) { unknown++; return; }
    for (let d = 1; d < cells.length && d <= days(); d++) {
      let v = cells[d].trim().toUpperCase();
      if (!v) continue;
      let hard = false;
      if (v === '연차' || v === '연' || v === '꼭O' || v === 'O!' || v === '휴가') { v = OFF; hard = true; }
      if (v === '휴' || v === '휴무' || v === 'OFF') v = OFF;
      if (v.endsWith('!')) { hard = true; v = v.slice(0, -1); }
      if (!codes().includes(v)) continue;
      p.req[d] = { code: v, hard };
      put++;
    }
  });
  renderReq(); changed();
  $('file-status').textContent = `요청 ${put}개를 넣었어요.` + (unknown ? ` 이름을 찾지 못한 줄 ${unknown}개는 건너뛰었어요.` : '');
});
$('solve').addEventListener('click', solve);
$('resolve').addEventListener('click', solve);
$('stop').addEventListener('click', stop);
$('unpin').addEventListener('click', () => { for (const p of S.people) p.pin = {}; renderResult(); });
$('get-xlsx').addEventListener('click', getXlsx);
$('get-settings').addEventListener('click', getSettings);
$('get-wcnf').addEventListener('click', getWcnf);
$('save-local').addEventListener('click', saveLocal);
$('load-local').addEventListener('click', loadLocal);
$('next-month').addEventListener('click', nextMonth);
$('example').addEventListener('click', example);
$('open').addEventListener('change', async (e) => {
  const f = e.target.files[0];
  if (f) await loadText(await f.text(), f.name);
  e.target.value = '';
});
renderAll();
window.__dutyroster = { S, modelJSON, settingsText };
}
