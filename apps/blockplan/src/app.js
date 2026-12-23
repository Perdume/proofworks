{
// The WASM engine, gzip-compressed (base64, filled in by build.py). Solving (the block plan
// and the exam timetable) runs in a Web Worker started for each search (so "stop" can end
// it at once and keep the best answer reported so far); reading the registration, the
// counts before solving, checking and writing the workbooks run on a copy here, they take
// milliseconds.
const WASM_GZ_B64 = '__WASM_GZ_B64__';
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
const fmt = (n) => Number(n).toLocaleString('ko-KR');
const josa = (word, a, b) => { // 받침이 있으면 a, 없으면 b (을/를, 이/가, 은/는)
  const ch = String(word).trim().slice(-1).charCodeAt(0);
  if (ch >= 0xac00 && ch <= 0xd7a3) return (ch - 0xac00) % 28 ? a : b;
  return /[013678LMNR]$/i.test(String(word).trim()) ? a : b;
};

/*INFLATE*/
// gzip (RFC 1952) around raw deflate (RFC 1951): the page's own inflater for browsers
// without DecompressionStream. Huffman decoding as in zlib's puff.c.
function gunzip(d) {
  if (d[0] !== 0x1f || d[1] !== 0x8b || d[2] !== 8) throw new Error('엔진 압축 형식이 달라요');
  const flg = d[3];
  let p = 10;
  if (flg & 4) p += 2 + (d[p] | (d[p + 1] << 8));
  if (flg & 8) while (d[p++]);
  if (flg & 16) while (d[p++]);
  if (flg & 2) p += 2;
  const n = d.length;
  const out = new Uint8Array((d[n - 4] | (d[n - 3] << 8) | (d[n - 2] << 16) | (d[n - 1] << 24)) >>> 0);
  let o = 0, bb = 0, bc = 0;
  const broken = () => new Error('엔진 압축이 깨졌어요');
  const bits = (k) => {
    while (bc < k) { if (p >= n) throw broken(); bb |= d[p++] << bc; bc += 8; }
    const v = bb & ((1 << k) - 1);
    bb >>>= k; bc -= k;
    return v;
  };
  const huff = (lens, from, count) => {
    const cnt = new Uint16Array(16), offs = new Uint16Array(16), sym = new Uint16Array(count);
    for (let i = 0; i < count; i++) cnt[lens[from + i]]++;
    cnt[0] = 0;
    for (let i = 1; i < 16; i++) offs[i] = offs[i - 1] + cnt[i - 1];
    for (let i = 0; i < count; i++) if (lens[from + i]) sym[offs[lens[from + i]]++] = i;
    return { cnt, sym };
  };
  const decode = (h) => {
    let code = 0, first = 0, index = 0;
    for (let len = 1; len < 16; len++) {
      code |= bits(1);
      const c = h.cnt[len];
      if (code - first < c) return h.sym[index + code - first];
      index += c; first += c; first <<= 1; code <<= 1;
    }
    throw broken();
  };
  const LBASE = [3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115, 131, 163, 195, 227, 258];
  const LEXT = [0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0];
  const DBASE = [1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537, 2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577];
  const DEXT = [0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12, 13, 13];
  const ORDER = [16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15];
  const fixed = new Uint8Array(318);
  fixed.fill(8, 0, 144); fixed.fill(9, 144, 256); fixed.fill(7, 256, 280); fixed.fill(8, 280, 288); fixed.fill(5, 288, 318);
  const FL = huff(fixed, 0, 288), FD = huff(fixed, 288, 30);
  let last;
  do {
    last = bits(1);
    const type = bits(2);
    if (type === 0) {
      bb = 0; bc = 0;
      const len = d[p] | (d[p + 1] << 8);
      p += 4;
      if (p + len > n || o + len > out.length) throw broken();
      out.set(d.subarray(p, p + len), o);
      o += len; p += len;
    } else if (type === 1 || type === 2) {
      let lt = FL, dt = FD;
      if (type === 2) {
        const nlen = bits(5) + 257, ndist = bits(5) + 1, ncode = bits(4) + 4;
        const cl = new Uint8Array(19);
        for (let i = 0; i < ncode; i++) cl[ORDER[i]] = bits(3);
        const ch = huff(cl, 0, 19);
        const lens = new Uint8Array(nlen + ndist);
        for (let i = 0; i < nlen + ndist;) {
          const s = decode(ch);
          if (s < 16) { lens[i++] = s; continue; }
          let rep, v = 0;
          if (s === 16) { if (!i) throw broken(); v = lens[i - 1]; rep = 3 + bits(2); }
          else if (s === 17) rep = 3 + bits(3);
          else rep = 11 + bits(7);
          if (i + rep > nlen + ndist) throw broken();
          while (rep--) lens[i++] = v;
        }
        lt = huff(lens, 0, nlen); dt = huff(lens, nlen, ndist);
      }
      for (;;) {
        let s = decode(lt);
        if (s < 256) { out[o++] = s; continue; }
        if (s === 256) break;
        s -= 257;
        if (s >= 29) throw broken();
        const len = LBASE[s] + bits(LEXT[s]);
        const ds = decode(dt);
        if (ds >= 30) throw broken();
        const dist = DBASE[ds] + bits(DEXT[ds]);
        if (dist > o || o + len > out.length) throw broken();
        for (let k = 0; k < len; k++, o++) out[o] = out[o - dist];
      }
    } else throw broken();
  } while (!last);
  if (o !== out.length) throw broken();
  return out;
}
/*END INFLATE*/

// ---- engine
async function wasmBytes() {
  const gz = Uint8Array.from(atob(WASM_GZ_B64), (c) => c.charCodeAt(0));
  if (typeof DecompressionStream === 'function') {
    try {
      const s = new Blob([gz]).stream().pipeThrough(new DecompressionStream('gzip'));
      return new Uint8Array(await new Response(s).arrayBuffer());
    } catch { /* the inflater below */ }
  }
  return gunzip(gz);
}
let modP = null;
const getModule = () => (modP ??= wasmBytes().then((b) => WebAssembly.compile(b)));
let local = null;
async function engine() {
  if (!local) {
    const inst = await WebAssembly.instantiate(await getModule(), { env: { now_ms: () => performance.now(), progress: () => {} } });
    local = inst.exports;
  }
  return local;
}
async function call(op, input, opts) {
  const bytes = typeof input === 'string' ? new TextEncoder().encode(input) : input;
  try { return bpCall(await engine(), op, bytes, opts); }
  catch (e) { local = null; throw e; }
}
const WORKER = bpCall.toString() + `
let ex = null;
onmessage = async (e) => {
  const m = e.data;
  try {
    const inst = await WebAssembly.instantiate(m.module, { env: {
      now_ms: () => performance.now(),
      progress: (p, l) => postMessage({ progress: JSON.parse(new TextDecoder().decode(new Uint8Array(ex.memory.buffer, p >>> 0, l).slice())) }),
    } });
    ex = inst.exports;
    const r = bpCall(ex, m.op || 'solve', new TextEncoder().encode(m.project), m.opts);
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
const baseName = () => {
  const t = (S.project?.title || '').trim() || '선택과목 블록 편성';
  return t.replace(/[/\\:*?"<>|]/g, '_');
};

// ---- state: the project is the engine's own JSON, edited in place, so what the page does
// not show (block kinds, a course's per_block) is kept as it was.
const S = {
  project: null, // { title, blocks, courses, teachers, students, rules, allow_drop }
  reg: null, // what op_import read: { table, registration }
  over: null, // op_bound: counts and reasons before solving
  overErr: '',
  result: null, // { plan, check (the report op_check / op_solve give), status, solved, keep, other }
  earlier: null, // { plan }: the plan before the registration was read again (수강 정정)
};
const colName = (i) => { let s = ''; i += 1; while (i > 0) { const r = (i - 1) % 26; s = String.fromCharCode(65 + r) + s; i = Math.floor((i - 1) / 26); } return s; };
const blockIds = () => S.project.blocks.map((b) => (typeof b === 'string' ? b : b.id));
const course = (id) => S.project.courses.find((c) => c.id === id);
const kindOf = (x) => (typeof x === 'object' && x && x.kind) || '';
function normalize(p) { // blocks and courses as objects, so the page can edit their fields
  p.blocks = p.blocks.map((b) => (typeof b === 'string' ? { id: b } : b));
  p.courses = p.courses.map((c) => (typeof c === 'string' ? { id: c } : c));
  p.teachers ??= [];
  p.rules ??= [];
  if (p.allow_drop === undefined) p.allow_drop = true;
  return p;
}
function chosenCounts() {
  const n = new Map(S.project.courses.map((c) => [c.id, 0]));
  for (const s of S.project.students) for (const c of s.courses) n.set(c, (n.get(c) || 0) + 1);
  return n;
}
const autoSections = (c, chosen) => (chosen === 0 ? 0 : c.max ? Math.ceil(chosen / c.max) : 1);

// ---- 1. registration
async function importBytes(bytes, label, draft) {
  const st = $('reg-status');
  st.className = 'status';
  st.textContent = `${label} 읽는 중…`;
  const old = S.project;
  const opts = draft || (old ? { blocks: old.blocks.length, min: +$('all-min').value || 1, max: $('all-max').value === '' ? 30 : +$('all-max').value, title: old.title || '' } : {});
  let r;
  try { r = (await call('import', bytes, opts)).meta; } catch (e) { r = { error: String(e.message || e) }; }
  if (r.error) { st.className = 'status err'; st.textContent = `${label}${josa(label, '을', '를')} 읽지 못했어요: ${r.error}`; return false; }
  S.reg = r;
  groupUndo = null;
  $('groups-status').textContent = '';
  S.project = old ? carry(old, normalize(r.project)) : normalize(r.project);
  if (old && S.result?.plan) S.earlier = { plan: S.result.plan };
  if (S.earlier && !sharesStudents(S.earlier.plan)) S.earlier = null;
  S.result = null;
  st.textContent = old ? `${label}${josa(label, '을', '를')} 읽었어요. 블록, 과목별 반 인원과 블록, 규칙, 교사는 앞의 설정을 그대로 두었어요.` : `${label}${josa(label, '을', '를')} 읽었어요.`;
  renderAll();
  await refresh();
  return true;
}
function sharesStudents(plan) { // does the earlier plan seat a student of this project?
  const ids = new Set(S.project.students.map((s) => s.id));
  return plan.sections.some((x) => x.students.some((id) => ids.has(id)));
}
function renderKeep() {
  $('keep-box').hidden = !S.earlier;
  if (!S.earlier) return;
  const ids = new Set(S.project.students.map((s) => s.id));
  const seated = new Set(S.earlier.plan.sections.flatMap((x) => x.students).filter((id) => ids.has(id)));
  $('keep-hint').textContent = `수강신청 파일을 다시 넣기 전의 편성(지금 명단의 학생 ${fmt(seated.size)}명)에서 학생이 있던 블록과 반을 지키는 편성과 조정이 가장 적은 편성을 함께 찾아 견주고, 누가 옮기는지 알려 줘요.`;
}
function carry(old, p) { // a new registration (after 수강신청 정정): keep what was set
  const ids = new Set(p.courses.map((c) => c.id));
  p.title = old.title || p.title;
  p.blocks = old.blocks;
  const bset = new Set(blockIds());
  const prev = new Map(old.courses.map((c) => [c.id, c]));
  p.courses = p.courses.map((c) => {
    const o = prev.get(c.id);
    if (!o) return c;
    const k = { ...o };
    if (k.blocks) { k.blocks = k.blocks.filter((b) => bset.has(b)); if (!k.blocks.length) delete k.blocks; }
    return k;
  });
  p.rules = (old.rules || []).map((r) => ({ ...r, courses: r.courses.filter((c) => ids.has(c)) })).filter((r) => r.courses.length >= (r.type === 'apart' ? 2 : 1));
  p.teachers = (old.teachers || []).map((t) => ({ ...t, courses: t.courses.filter((c) => ids.has(c)) })).filter((t) => t.courses.length);
  p.allow_drop = old.allow_drop;
  return p;
}
const ranges = (cols) => { // ["E","F","G","J"] -> "E~G, J"
  const n = (c) => [...c].reduce((a, ch) => a * 26 + ch.charCodeAt(0) - 64, 0);
  const out = [];
  for (let i = 0; i < cols.length;) {
    let j = i;
    while (j + 1 < cols.length && n(cols[j + 1]) === n(cols[j]) + 1) j++;
    out.push(j - i >= 2 ? `${cols[i]}~${cols[j]}` : cols.slice(i, j + 1).join(', '));
    i = j + 1;
  }
  return out.join(', ');
};
const FORMATS = { xlsx: '엑셀(.xlsx)', xls: '옛 엑셀(.xls)', csv: 'CSV', tsv: '탭으로 나눈 글', text: '글' };
function renderReg() {
  const box = $('reg-summary');
  if (!S.reg) { box.hidden = true; return; }
  box.hidden = false;
  const t = S.reg.table, g = S.reg.registration;
  $('reg-facts').replaceChildren(
    ...[[`학생 <b>${fmt(g.students)}</b>명`], [`선택 <b>${fmt(g.choices)}</b>개`], [`과목 <b>${fmt(g.courses.length)}</b>개`], [`한 학생이 많아야 <b>${g.most_choices}</b>개`]]
      .map(([h]) => { const li = el('li'); li.innerHTML = h; return li; }));
  const what = [FORMATS[t.format] || t.format, t.sheet ? `'${t.sheet}' 시트` : '', t.encoding && !['', 'utf-8'].includes(t.encoding.toLowerCase()) ? `${t.encoding} 글자` : ''].filter(Boolean).join(', ');
  const first = g.group_row ? Math.min(g.header_row, g.group_row) : g.header_row, last = Math.max(g.header_row, g.course_row ?? g.header_row);
  const notes = [
    `${what}, ${fmt(t.rows)}줄: ${g.layout_words} (머리글 ${first === last ? first : `${first}~${last}`}번째 줄)`,
    `학생: ${g.id_columns.length ? `${ranges(g.id_columns)} 열로 학번` : ''}${g.name_column ? `${g.id_columns.length ? ', ' : ''}${g.name_column} 열이 이름` : ''}`,
    g.layout === 'marks' ? `과목: ${ranges(g.data_columns)} 열` : `과목 이름: ${ranges(g.data_columns)} 열`,
  ];
  const merged = g.courses.filter((c) => c.variants.length);
  if (merged.length) notes.push('다른 표기를 합친 과목: ' + merged.map((c) => `${c.name} (${c.variants.join(', ')})`).join('; '));
  if (g.groups?.length) notes.push(`선택군 ${g.groups.length}개: ` + g.groups.map((x) => `${x.name} ${x.courses.join('·')}`).join(' / '));
  $('reg-notes').replaceChildren(...notes.map((x) => el('li', { text: x })), ...[...t.warnings, ...g.warnings].map((w) => el('li', { class: 'bad', text: '⚠ ' + w })));
  $('reg-preview').replaceChildren(...t.preview.map((row, i) => el('tr', {}, ...row.map((c) => el(i ? 'td' : 'th', { text: c })))));
}

// ---- 2. blocks and courses
function keepFocus(fn) { // re-render, then put the focus back on the same control
  const label = document.activeElement?.getAttribute?.('aria-label');
  fn();
  if (label) [...document.querySelectorAll('[aria-label]')].find((x) => x.getAttribute('aria-label') === label)?.focus();
}
function renderSettings() {
  const has = !!S.project;
  $('set-card').hidden = !has; $('solve-card').hidden = !has;
  if (!has) return;
  const p = S.project, ids = blockIds();
  $('title').value = p.title || '';
  $('nblocks').value = ids.length;
  const groups = S.reg?.registration?.groups || [];
  $('groups-box').hidden = !groups.length;
  $('groups-names').textContent = groups.map((g) => g.name).join(', ');
  const mins = new Set(p.courses.map((c) => c.min ?? 1)), maxs = new Set(p.courses.map((c) => c.max ?? ''));
  $('all-min').value = mins.size === 1 ? [...mins][0] : '';
  $('all-max').value = maxs.size === 1 ? [...maxs][0] : '';
  $('all-min').placeholder = mins.size > 1 ? '제각각' : '';
  $('all-max').placeholder = maxs.size > 1 ? '제각각' : '제한 없음';
  // blocks: rooms (and kinds when the file has them)
  const kinds = p.blocks.some((b) => b.kind);
  const bt = $('blocks-t');
  bt.replaceChildren(
    el('thead', {}, el('tr', {}, el('th', { text: '블록' }), ...ids.map((b) => el('th', { text: b })))),
    el('tbody', {},
      el('tr', {}, el('th', { text: '교실 수' }), ...p.blocks.map((b) => el('td', {}, el('input', { type: 'number', min: 0, max: 99, value: b.rooms ?? '', placeholder: '–', 'aria-label': `${b.id} 블록 교실 수`, onchange: (e) => {
        const v = e.target.value.trim();
        if (v === '' || +v <= 0) delete b.rooms; else b.rooms = Math.floor(+v);
        changed();
      } })))),
      kinds ? el('tr', {}, el('th', { text: '종류' }), ...p.blocks.map((b) => el('td', { text: b.kind || '–' }))) : null));
  // courses
  const chosen = chosenCounts();
  const ct = $('courses-t');
  const head = el('tr', {}, ...['과목', '신청', '반 인원', '반 수', '둘 수 있는 블록'].map((h) => el('th', { text: h })));
  const rows = p.courses.map((c) => {
    const n = chosen.get(c.id) || 0;
    const restricted = Array.isArray(c.blocks);
    const num = (key, label, empty) => el('input', { type: 'number', min: key === 'min' ? 1 : 0, max: 999, value: c[key] ?? '', placeholder: empty, 'aria-label': `${c.id} ${label}`, onchange: (e) => {
      const v = e.target.value.trim();
      if (key === 'min') { if (v === '' || +v < 1) delete c.min; else c.min = Math.floor(+v); }
      else if (v === '' || +v <= 0) delete c.max; else c.max = Math.floor(+v);
      changed(); keepFocus(renderSettings);
    } });
    const sec = c.sections == null ? '' : typeof c.sections === 'number' ? String(c.sections) : c.sections.min === c.sections.max ? String(c.sections.max ?? '') : `${c.sections.min ?? 0}~${c.sections.max ?? ''}`;
    const secIn = el('input', { type: 'text', inputmode: 'numeric', value: sec, placeholder: `자동 ${autoSections(c, n)}`, style: 'width:5.5em', 'aria-label': `${c.id} 반 수`, title: '비우면 자동. 2 = 꼭 2개, 1~3 = 1개에서 3개', onchange: (e) => {
      const v = e.target.value.trim();
      const m = v.match(/^(\d+)\s*(?:[~-]\s*(\d+))?$/);
      if (!v) delete c.sections;
      else if (!m) { e.target.value = sec; return; }
      else if (m[2] === undefined) c.sections = +m[1];
      else c.sections = { min: Math.min(+m[1], +m[2]), max: Math.max(+m[1], +m[2]) };
      changed();
    } });
    const boxes = p.blocks.map((b) => {
      const ok = kindOf(c) === kindOf(b);
      const on = ok && (!restricted || c.blocks.includes(b.id));
      return el('label', { class: 'bk' }, el('input', { type: 'checkbox', checked: on, disabled: !ok, 'aria-label': `${c.id}${josa(c.id, '을', '를')} ${b.id} 블록에 둘 수 있음`, onchange: (e) => {
        const all = p.blocks.filter((x) => kindOf(x) === kindOf(c)).map((x) => x.id);
        let list = restricted ? [...c.blocks] : [...all];
        list = e.target.checked ? [...new Set([...list, b.id])] : list.filter((x) => x !== b.id);
        if (!list.length) { e.target.checked = true; return; }
        if (list.length === all.length) delete c.blocks; else c.blocks = ids.filter((x) => list.includes(x));
        changed(); keepFocus(() => { renderSettings(); renderResult(); });
      } }), b.id);
    });
    const low = n > 0 && n < (c.min ?? 1);
    return el('tr', { class: restricted && c.blocks.length === 1 ? 'pinned' : '' },
      el('td', { text: c.id }),
      el('td', { class: 'n' + (low || n === 0 ? ' warn' : ''), text: fmt(n), title: low ? `최소 인원 ${c.min}명보다 적어 반을 열 수 없어요` : n === 0 ? '고른 학생이 없어요' : '' }),
      el('td', {}, num('min', '반 최소 인원', '1'), ' ~ ', num('max', '반 최대 인원', '제한 없음')),
      el('td', {}, secIn),
      el('td', {}, ...boxes));
  });
  ct.replaceChildren(el('thead', {}, head), el('tbody', {}, ...rows));
  $('strict').checked = p.allow_drop === false;
}
function renderRuleBoxes() {
  if (!S.project) return;
  $('apart').value = S.project.rules.filter((r) => r.type === 'apart').map((r) => r.courses.join(', ')).join('\n');
  $('labs').value = S.project.rules.filter((r) => r.type === 'rooms').map((r) => `${r.name} ${r.rooms}: ${r.courses.join(', ')}`).join('\n');
  $('teachers').value = S.project.teachers.map((t) => [t.id, t.courses.join(', '), t.max ?? '', (t.blocks || []).join(', ')].join('\t').replace(/\t+$/, '')).join('\n');
  $('more').open ||= S.project.rules.length > 0 || S.project.teachers.length > 0;
}
const splitNames = (s) => s.split(/[,，\t]/).map((x) => x.trim()).filter(Boolean);
function readApart() {
  const known = new Set(S.project.courses.map((c) => c.id));
  const rules = [], bad = [];
  for (const line of $('apart').value.split(/\r?\n/)) {
    const names = splitNames(line);
    if (!names.length) continue;
    const unknown = names.filter((x) => !known.has(x));
    if (unknown.length) { bad.push(`없는 과목: ${unknown.join(', ')}`); continue; }
    if (new Set(names).size < 2) { bad.push(`과목이 둘 이상 있어야 해요: ${line.trim()}`); continue; }
    rules.push({ type: 'apart', courses: [...new Set(names)] });
  }
  S.project.rules = [...S.project.rules.filter((r) => r.type !== 'apart'), ...rules];
  const st = $('apart-status');
  st.className = bad.length ? 'status err' : 'status';
  st.textContent = bad.length ? bad.join(' · ') + ' (이 줄은 빼고 짜요)' : rules.length ? `규칙 ${rules.length}개` : '';
  changed();
}
function readLabs() { // 과학실 2: 물리학, 화학 / 과학실(2개): … / 과학실 [탭] 2 [탭] 물리학, 화학
  const known = new Set(S.project.courses.map((c) => c.id));
  const rules = [], bad = [], seen = new Set();
  for (const line of $('labs').value.split(/\r?\n/)) {
    if (!line.trim()) continue;
    let name, count, courses;
    const tabs = line.split('\t').map((x) => x.trim());
    if (tabs.length >= 3 && /^\d+(개|실)?$/.test(tabs[1])) [name, count, courses] = [tabs[0], tabs[1], tabs.slice(2).join(',')];
    else {
      const at = line.search(/[:：]/);
      if (at < 0) { bad.push(`"이름 수: 과목" 꼴로 적어 주세요: ${line.trim()}`); continue; }
      const head = line.slice(0, at).trim(), m = head.match(/^(.*?)\s*\(?\s*(\d+)\s*(?:개|실)?\s*\)?$/);
      [name, count, courses] = m && m[1] ? [m[1], m[2], line.slice(at + 1)] : [head, '1', line.slice(at + 1)];
    }
    const cs = [...new Set(splitNames(courses))], n = parseInt(count, 10);
    const unknown = cs.filter((x) => !known.has(x));
    if (!name || !cs.length) { bad.push(`이름과 과목이 있어야 해요: ${line.trim()}`); continue; }
    if (!(n >= 1 && n <= 1000)) { bad.push(`${name}: 수는 1 이상이어야 해요`); continue; }
    if (unknown.length) { bad.push(`${name}: 없는 과목 ${unknown.join(', ')}`); continue; }
    if (seen.has(name)) { bad.push(`같은 이름이 두 번: ${name}`); continue; }
    seen.add(name);
    rules.push({ type: 'rooms', name, rooms: n, courses: cs });
  }
  S.project.rules = [...S.project.rules.filter((r) => r.type !== 'rooms'), ...rules];
  const st = $('labs-status');
  st.className = bad.length ? 'status err' : 'status';
  st.textContent = bad.length ? bad.join(' · ') + ' (이 줄은 빼고 짜요)' : rules.length ? `특별실 ${rules.map((r) => `${r.name} ${r.rooms}개(과목 ${r.courses.length}개)`).join(', ')}` : '';
  changed();
}
function readTeachers() { // 이름 [탭] 과목들 [탭] 최대 반 수 [탭] 올 수 있는 블록, or 이름: 과목, 과목 (최대 3) (A, C 블록)
  const known = new Set(S.project.courses.map((c) => c.id));
  const ids = blockIds(), knownBlocks = new Set(ids);
  const list = [], bad = [], seen = new Set();
  for (const line of $('teachers').value.split(/\r?\n/)) {
    if (!line.trim()) continue;
    let parts = line.includes('\t') ? line.split('\t') : line.includes('|') ? line.split('|') : line.split(/:(.*)/s);
    parts = parts.map((x) => (x ?? '').trim());
    let [name, courses = '', max = '', blocks = ''] = parts;
    if (!line.includes('\t') && !line.includes('|')) { // the brackets at the end: (최대 3), (A, C 블록), (3, A·C 블록만)
      max = ''; blocks = '';
      for (;;) {
        const g = courses.match(/\(([^()]*)\)\s*$/);
        if (!g) break;
        const inner = g[1].trim();
        let m;
        if ((m = inner.match(/^(?:최대\s*)?(\d+)\s*(?:반|개)?$/))) max = m[1];
        else if ((m = inner.match(/^(?:최대\s*)?(\d+)\s*(?:반|개)?\s*[,，]\s*(.+?)\s*블록\s*만?$/))) { max = m[1]; blocks = m[2]; }
        else if ((m = inner.match(/^(.+?)\s*블록\s*만?$/))) blocks = m[1];
        else break;
        courses = courses.slice(0, g.index).trim();
      }
    }
    const cs = splitNames(courses);
    const unknown = cs.filter((x) => !known.has(x));
    const bs = blocks.split(/[,，·/\s]+/).filter(Boolean);
    const strange = bs.filter((x) => !knownBlocks.has(x));
    if (!name || !cs.length) { bad.push(`이름과 과목이 있어야 해요: ${line.trim()}`); continue; }
    if (unknown.length) { bad.push(`${name}: 없는 과목 ${unknown.join(', ')}`); continue; }
    if (strange.length) { bad.push(`${name}: 없는 블록 ${strange.join(', ')}`); continue; }
    if (seen.has(name)) { bad.push(`같은 이름이 두 번: ${name}`); continue; }
    seen.add(name);
    const t = { id: name, courses: [...new Set(cs)] };
    if (/^\d+$/.test(max) && +max > 0) t.max = +max;
    const comes = ids.filter((b) => bs.includes(b));
    if (comes.length && comes.length < ids.length) t.blocks = comes;
    list.push(t);
  }
  S.project.teachers = list;
  teacherStatus(bad);
  changed();
}
function teacherStatus(bad = [], note = '') {
  const st = $('teachers-status'), list = S.project.teachers;
  const some = list.filter((t) => t.blocks).length;
  st.className = bad.length ? 'status err' : 'status';
  st.textContent = bad.length ? bad.join(' · ') + ' (이 줄은 빼고 짜요)'
    : list.length ? `교사 ${list.length}명${some ? ` (오는 블록을 정한 교사 ${some}명)` : ''}${note}` : '';
}
// After the blocks changed: each teacher keeps those of their blocks still there (every block,
// when none is); says whose were let go.
function fitTeacherBlocks() {
  const ids = new Set(blockIds()), lost = [];
  for (const t of S.project.teachers) {
    if (!t.blocks) continue;
    const keep = t.blocks.filter((b) => ids.has(b));
    if (keep.length === t.blocks.length) continue;
    if (keep.length && keep.length < ids.size) t.blocks = keep; else { delete t.blocks; if (!keep.length) lost.push(t.id); }
  }
  renderRuleBoxes();
  teacherStatus([], lost.length ? `. 블록이 바뀌어 ${lost.join(', ')}의 오는 블록을 지웠어요(모든 블록). 다시 적어 주세요` : '');
}
let groupUndo = null; // the blocks before 선택군대로 블록 정하기
function setBlocks(blocks, courses, teachers = null) { // blocks, each course's blocks and kind by name, and each teacher's blocks
  const p = S.project;
  p.blocks = blocks;
  for (const c of p.courses) {
    const n = courses.get(c.id);
    if (!n) continue;
    if (n.blocks) c.blocks = n.blocks; else delete c.blocks;
    if (n.kind) c.kind = n.kind; else delete c.kind;
  }
  if (teachers) {
    for (const t of p.teachers) if (teachers.has(t.id)) { const b = teachers.get(t.id); if (b) t.blocks = b; else delete t.blocks; }
    renderRuleBoxes(); teacherStatus();
  } else fitTeacherBlocks();
  S.result = null;
  renderSettings(); renderResult(); changed();
}
async function blocksByGroups() { // 선택군 = 블록: each group's courses only in its blocks
  const st = $('groups-status');
  let r;
  try { r = (await call('group_blocks', JSON.stringify(S.project), { groups: S.reg.registration.groups })).meta; } catch (e) { r = { error: String(e.message || e) }; }
  if (r.error) { st.className = 'status err'; st.textContent = r.error; return; }
  const p = S.project, before = p.blocks.length;
  groupUndo = { blocks: p.blocks, courses: new Map(p.courses.map((c) => [c.id, { blocks: c.blocks, kind: c.kind }])), teachers: new Map(p.teachers.map((t) => [t.id, t.blocks])) };
  const q = normalize(r.project);
  setBlocks(q.blocks, new Map(q.courses.map((c) => [c.id, c])));
  st.className = 'status';
  const n = p.blocks.length;
  st.replaceChildren(`블록을 선택군대로 정했어요(${before === n ? `${n}개` : `${before}개에서 ${n}개로`}). ` +
    r.groups.map((g) => `${g.blocks.join('·')}: ${g.name || '선택군 밖 과목'}`).join(' / ') + '. 과목별 블록 칸에도 들어갔어요. ',
  el('button', { type: 'button', class: 'link', id: 'groups-undo', text: '되돌리기', onclick: () => {
    if (!groupUndo) return;
    setBlocks(groupUndo.blocks, groupUndo.courses, groupUndo.teachers);
    groupUndo = null;
    st.textContent = '선택군대로 정하기 전의 블록으로 되돌렸어요.';
  } }));
}
function setBlockCount(n) {
  const p = S.project;
  n = Math.max(1, Math.min(32, Math.floor(n) || 1));
  if (n === p.blocks.length) return;
  if (n > p.blocks.length) {
    const used = new Set(blockIds());
    const rooms = new Set(p.blocks.map((b) => b.rooms ?? null));
    const r = rooms.size === 1 ? [...rooms][0] : null;
    for (let i = 0; p.blocks.length < n; i++) {
      const id = colName(i);
      if (used.has(id)) continue;
      used.add(id);
      p.blocks.push(r == null ? { id } : { id, rooms: r });
    }
  } else {
    p.blocks = p.blocks.slice(0, n);
    const keep = new Set(blockIds());
    for (const c of p.courses) {
      if (!c.blocks) continue;
      c.blocks = c.blocks.filter((b) => keep.has(b));
      if (!c.blocks.length) delete c.blocks;
    }
    fitTeacherBlocks();
  }
  renderSettings();
  changed();
}

// ---- before solving: counts and the reasons some choices must be left out
let refreshTimer = null;
function changed() {
  clearTimeout(refreshTimer); refreshTimer = setTimeout(refresh, 250);
  if (W && !wiWorker) W = null; // its changes were of the settings before this edit
}
async function refresh() {
  clearTimeout(refreshTimer);
  if (!S.project) return;
  const text = JSON.stringify(S.project);
  try {
    const r = (await call('bound', text)).meta;
    if (r.error) { S.over = null; S.overErr = r.error; } else { S.over = r; S.overErr = ''; }
  } catch (e) { S.over = null; S.overErr = String(e.message || e); }
  renderBound();
  if (S.result) await recheck();
  examChanged();
}
function renderBound() {
  const box = $('bound-box');
  if (!S.project) { box.replaceChildren(); return; }
  if (S.overErr) {
    box.replaceChildren(el('div', { class: 'bound must' }, el('p', {}, el('b', { text: '설정을 고쳐야 짤 수 있어요: ' }), S.overErr)));
    $('set-status').textContent = S.overErr; $('set-status').className = 'status err';
    return;
  }
  $('set-status').textContent = ''; $('set-status').className = 'status';
  const o = S.over;
  if (!o) return;
  const head = `학생 ${fmt(o.students)}명, 선택 ${fmt(o.choices)}개, 블록 ${o.blocks}개. `;
  const msgs = o.bound.messages;
  if (o.bound.drops > 0) {
    const list = msgs.slice(0, 12).map((m) => el('li', { text: m }));
    if (msgs.length > 12) list.push(el('li', { text: `…그리고 ${msgs.length - 12}가지 더` }));
    box.replaceChildren(el('div', { class: 'bound must' },
      el('p', {}, head, el('b', { text: `어떻게 짜도 적어도 ${fmt(o.bound.drops)}개 선택은 조정해야 해요.` }), ' 이유:'),
      el('ul', {}, ...list)));
  } else {
    box.replaceChildren(el('div', { class: 'bound' }, el('p', { text: head + '짜기 전에 찾은 걸림돌은 없어요.' })));
  }
}

// ---- 3. solving
let worker = null, best = null, timer = null;
function setBusy(on) {
  $('solve').disabled = on; $('resolve').disabled = on; $('wi-go').disabled = on;
  $('stop').hidden = !on; $('progress').hidden = !on;
}
async function solve() {
  const st = $('solve-status');
  st.className = 'status'; st.textContent = '';
  if (!S.project) return;
  await refresh();
  if (S.overErr) { st.textContent = '설정을 먼저 고쳐 주세요: ' + S.overErr; st.className = 'status err'; return; }
  closeMenu();
  const seconds = +$('seconds').value;
  const text = JSON.stringify(S.project);
  // From the plan on screen, when there is one: the new plan leaves out no more choices
  // than it (the engine drops a start plan that no longer fits the settings). After 수강
  // 정정, from the plan before it, keeping the most of it.
  const keeping = S.earlier && $('keep').checked;
  const opts = keeping ? { seconds, keep: S.earlier.plan } : S.result?.plan ? { seconds, start: S.result.plan } : { seconds };
  best = null;
  setBusy(true);
  const t0 = performance.now();
  const tick = () => {
    const s = (performance.now() - t0) / 1000;
    $('bar').style.width = Math.min(100, (s / seconds) * 100) + '%';
    $('progress-text').textContent = best ? `더 나은 편성을 찾는 중… 지금 조정 ${fmt(best.cost)}개 (${Math.floor(s)}초 / ${seconds}초)` : `편성을 찾는 중… (${Math.floor(s)}초 / ${seconds}초)`;
  };
  tick();
  timer = setInterval(tick, 250);
  const finish = async (meta) => {
    clearInterval(timer); timer = null; worker = null;
    setBusy(false);
    if (meta.error) { st.textContent = meta.error; st.className = 'status err'; return; }
    if (!meta.result) { st.textContent = meta.words || '편성을 찾지 못했어요.'; st.className = 'status err'; return; }
    // courses the engine let keep the sections they had: written in, so later checks agree
    for (const r of meta.raised || []) { const c = course(r.course); if (c) c.sections = { max: r.sections }; }
    if (meta.raised?.length) renderSettings();
    S.result = { plan: planOnly(meta.result.plan), check: meta.result, status: meta.status, solved: meta, keep: meta.keep || null, other: meta.other || null, raised: meta.raised || [] };
    renderResult();
    examChanged();
    $('result').scrollIntoView({ behavior: 'smooth', block: 'start' });
  };
  let w = null;
  try { w = new Worker(URL.createObjectURL(new Blob([WORKER], { type: 'text/javascript' }))); } catch { w = null; }
  if (!w) { // no worker: solve here (the page waits)
    await new Promise((r) => setTimeout(r, 50));
    try { await finish((await call('solve', text, opts)).meta); } catch (e) { await finish({ error: String(e.message || e) }); }
    return;
  }
  worker = w;
  w.onmessage = (e) => {
    const m = e.data;
    if (m.progress) { best = m.progress; showLive(best.plan); return; }
    if (m.done) { w.terminate(); finish(m.done); return; }
    if (m.failed) { w.terminate(); finish({ error: '계산 중 문제가 생겼어요: ' + m.failed }); }
  };
  w.onerror = (e) => { w.terminate(); finish({ error: '계산을 시작하지 못했어요: ' + (e.message || e) }); };
  w.postMessage({ module: await getModule(), project: text, opts });
}
async function stop() {
  if (!worker) return;
  worker.terminate(); worker = null;
  clearInterval(timer); timer = null;
  setBusy(false);
  if (!best) { $('solve-status').textContent = '멈췄어요. 아직 찾은 편성이 없어요.'; return; }
  S.result = { plan: planOnly(best.plan), status: 'stopped' };
  await recheck();
}
let liveAt = 0;
async function showLive(plan) {
  const now = performance.now();
  if (now - liveAt < 1000) return;
  liveAt = now;
  S.result = { plan: planOnly(plan), status: 'searching' };
  await recheck();
}
const planOnly = (p) => ({ sections: p.sections.map((s) => { const o = { course: s.course, block: s.block }; if (s.teacher) o.teacher = s.teacher; o.students = s.students; return o; }), dropped: p.dropped });

// ---- 4. the plan
async function recheck() {
  const R = S.result;
  if (!R) return;
  let meta;
  const op = S.earlier ? ['compare', { plan: R.plan, earlier: S.earlier.plan }] : ['check', R.plan];
  try { meta = (await call(op[0], JSON.stringify(S.project), op[1])).meta; } catch (e) { meta = { error: String(e.message || e) }; }
  if (S.result !== R) return;
  if (meta.error) {
    S.result = null;
    renderResult();
    $('solve-status').textContent = `설정이 바뀌어 앞의 편성이 맞지 않아요. 다시 짜 주세요. (${meta.error})`;
    $('solve-status').className = 'status';
    examChanged();
    return;
  }
  R.check = meta;
  R.keep = meta.keep || null;
  if (R.status !== 'searching' && R.status !== 'stopped' && R.solved && JSON.stringify(R.solved.result?.report) !== JSON.stringify(meta.report)) R.status = 'changed';
  renderResult();
  if (R.status !== 'searching') examChanged(); // the exam week of this plan
}
function headline(R) {
  const c = R.check, n = c.dropped.length, total = S.project.students.reduce((a, s) => a + s.courses.length, 0);
  if (R.status === 'searching') return `찾는 중… 지금까지 가장 좋은 편성 (조정 ${fmt(n)}개)`;
  if (c.report.hard) return `꼭 지킬 조건을 ${fmt(c.report.hard)}곳 어겼어요`;
  if (!n) return '모든 학생의 선택을 넣었어요';
  return `선택 ${fmt(total)}개 중 ${fmt(n)}개는 조정이 필요해요`;
}
function statusWords(R) {
  if (R.status === 'searching') return '더 나은 편성을 찾고 있어요.';
  if (R.status === 'stopped') return '멈춘 때까지 찾은 가장 좋은 편성이에요.';
  if (R.status === 'loaded') return '편성 파일에서 연 편성이에요. 지금 설정으로 다시 점검했어요.';
  if (R.status === 'changed') return '짠 뒤에 설정이 바뀌어 지금 설정으로 다시 점검했어요. 다시 짜면 더 나아질 수 있어요.';
  if (R.status === 'whatif') return `바꿔 보기에서 고른 편성이에요: ${R.note}. 다시 짜면 더 나아질 수 있어요.`;
  if (R.status === 'other') return R.check.dropped.length < R.back.check.dropped.length ? '앞 편성의 학생을 더 옮기고 조정을 줄인 편성이에요.' : '조정을 조금 더 두고 앞 편성의 학생을 덜 옮긴 편성이에요.';
  return R.solved?.words || '';
}
let at = null; // student id -> course -> section index
function renderResult() {
  const R = S.result;
  if (!R || !R.check) { $('result').hidden = true; renderWhatIf(); return; }
  const c = R.check, p = S.project, plan = c.plan, ids = blockIds();
  $('result').hidden = false;
  $('headline').textContent = headline(R);
  $('status-words').textContent = statusWords(R);
  at = new Map();
  plan.sections.forEach((s, i) => { for (const st of s.students) { if (!at.has(st)) at.set(st, new Map()); at.get(st).set(s.course, i); } });
  const sv = R.status === 'searching' || R.status === 'stopped' || R.status === 'changed' ? null : R.solved;
  const facts = [
    [`학생 <b>${fmt(p.students.length)}</b>명`, true],
    [`반 <b>${fmt(plan.sections.length)}</b>개`, true],
    [`조정 필요 <b>${fmt(c.dropped.length)}</b>개`, c.dropped.length === 0],
  ];
  if (sv && sv.status === 'optimal' && c.dropped.length) facts.push(['더 줄일 수 없음을 <b>확인</b>했어요', true]);
  else if (sv && sv.lower_bound > 0) facts.push([`어떻게 짜도 적어도 <b>${fmt(sv.lower_bound)}</b>개`, false]);
  if (sv && sv.started != null) facts.push([`앞의 편성(조정 <b>${fmt(sv.started)}</b>개)에서 출발`, true]);
  if (sv) facts.push([`<b>${(sv.elapsed_ms / 1000).toFixed(1)}</b>초 걸림`, true]);
  $('facts').replaceChildren(...facts.map(([h, good]) => { const li = el('li', { class: good ? 'good' : '' }); li.innerHTML = h; return li; }));
  renderKept(R);
  $('get-xlsx').textContent = S.earlier ? '엑셀로 받기 (7개 시트)' : '엑셀로 받기 (6개 시트)';
  $('xlsx-kept').hidden = !S.earlier;

  // block table: a column per block, a chip per section
  const lit = litSections();
  const per = ids.map((b) => plan.sections.map((s, i) => [s, i]).filter(([s]) => s.block === b));
  const rows = Math.max(1, ...per.map((x) => x.length));
  const head = el('tr', {}, ...ids.map((b, bi) => {
    const blk = p.blocks[bi];
    const n = per[bi].length, seats = per[bi].reduce((a, [s]) => a + s.students.length, 0);
    return el('th', { scope: 'col' }, `${b} 블록`, el('small', { text: `반 ${n}개${blk.rooms ? `/교실 ${blk.rooms}` : ''} · ${fmt(seats)}명` }));
  }));
  const bad = new Set(c.report.violations.filter((v) => v.hard).map((v) => v.message));
  const body = Array.from({ length: rows }, (_, r) => el('tr', {}, ...per.map((list) => {
    const x = list[r];
    if (!x) return el('td');
    const [s, i] = x;
    const co = course(s.course) || {};
    const pinned = Array.isArray(co.blocks);
    const label = c.labels[i];
    const broken = [...bad].some((m) => m.includes(label) || m.includes(s.course));
    return el('td', {}, el('button', { type: 'button', class: ['sec', pinned ? 'pinned' : '', broken ? 'bad' : '', lit.has(i) ? 'lit' : ''].filter(Boolean).join(' '), 'data-i': i, 'aria-label': `${label}, ${s.block} 블록, ${s.students.length}명${pinned ? ', 고정' : ''}`, onclick: (e) => openMenu(e.currentTarget, i) },
      el('span', { class: 'cn', text: label }), el('span', { class: 'sz', text: `${s.students.length}명` })));
  })));
  $('plan-t').replaceChildren(el('thead', {}, head), el('tbody', {}, ...body));

  // choices to talk over
  const dl = c.dropped;
  $('dropped-title').textContent = dl.length ? `조정이 필요한 선택 ${fmt(dl.length)}개` : '조정이 필요한 선택이 없어요';
  const show = dl.slice(0, 500);
  const trs = show.map((d) => el('tr', {}, el('td', { text: d.student }), el('td', { text: d.name }), el('td', { text: d.course }), el('td', { text: d.reason }), el('td', { class: 'adv', text: d.advice })));
  if (dl.length > 500) trs.push(el('tr', {}, el('td', { colspan: 5, text: `…그리고 ${fmt(dl.length - 500)}개 더 (엑셀의 '조정 필요' 시트에 모두 있어요)` })));
  $('dropped-t').replaceChildren(...(dl.length ? [el('thead', {}, el('tr', {}, ...['학번', '이름', '과목', '왜', '이렇게 하면'].map((h) => el('th', { text: h })))), el('tbody', {}, ...trs)] : []));

  // counts per course
  $('courses-out').replaceChildren(
    el('thead', {}, el('tr', {}, ...['과목', '신청', '배정', '조정', '반', '블록'].map((h) => el('th', { text: h })))),
    el('tbody', {}, ...c.courses.map((x) => el('tr', {}, el('td', { text: x.id }), el('td', { class: 'n', text: fmt(x.chosen) }), el('td', { class: 'n', text: fmt(x.placed) }), el('td', { class: 'n', text: fmt(x.dropped) }), el('td', { class: 'n', text: x.sections }),
      el('td', { text: [...new Set(plan.sections.filter((s) => s.course === x.id).map((s) => s.block))].join(', ') })))));
  $('problems').replaceChildren(...c.report.violations.slice(0, 300).map((v) => el('li', { class: v.hard ? 'bad' : '', text: (v.hard ? '꼭 지킬 조건: ' : '') + v.message })));
  $('tech-text').textContent = R.solved && sv ? `변수 ${fmt(sv.size.vars)}개, 꼭 지킬 절 ${fmt(sv.size.hard)}개, 가능하면 절 ${fmt(sv.size.soft)}개 · ${(sv.elapsed_ms / 1000).toFixed(1)}초 동안 ${fmt(sv.improvements)}번 나아짐, 부분 다시 짜기 ${fmt(sv.steps)}번 · 조정 ${sv.cost ?? '-'}개 (증명된 아래 한계 ${fmt(sv.lower_bound)}개)${sv.started != null ? ` · 앞의 편성(조정 ${fmt(sv.started)}개)에서 출발` : ''}` : '점검만 했어요 (풀이 정보 없음)';
  renderFind();
  renderWhatIf();
}

// what moved since the plan before 수강 정정, and the other plan of the two the search gives
function renderKept(R) {
  const k = R.keep;
  $('kept-box').hidden = !k;
  if (!k) return;
  const moved = k.changes.filter((x) => x.fate !== 'placed'), added = k.changes.filter((x) => x.fate === 'placed');
  $('kept-title').textContent = moved.length ? `앞 편성에서 옮긴 선택 ${fmt(moved.length)}개 (학생 ${fmt(k.students)}명)` : '앞 편성에서 옮긴 학생이 없어요';
  const words = [`앞 편성의 선택 ${fmt(k.earlier)}개 중 ${fmt(k.same)}개는 그대로예요${moved.length ? `. 같은 블록 다른 반 ${fmt(k.section)}개, 블록이 바뀐 것 ${fmt(k.block)}개, 빠진 것 ${fmt(k.left)}개예요.` : '.'}`];
  if (k.placed) words.push(`새로 넣은 선택은 ${fmt(k.placed)}개예요.`);
  for (const r of k.renamed) words.push(`${r.from}${josa(r.from, '은', '는')} 이제 ${r.to}${josa(r.to, '이에요', '예요')}(${r.block} 블록, 학생 그대로).`);
  const raised = R.raised || [];
  if (raised.length) words.push(`${raised.map((r) => r.course).join(', ')}${josa(raised[raised.length - 1].course, '은', '는')} 반 수를 정하지 않아 앞 편성의 반 수까지 두었어요(과목 표의 반 수 칸에 적어 두었어요).`);
  $('kept-words').textContent = words.join(' ');
  // the other of the two plans: it leaves out fewer and moves more, or the other way round
  const other = R.status === 'other' ? { cost: R.back.check.dropped.length, keep: R.back.keep } : R.status === 'changed' ? null : R.other;
  $('kept-other').hidden = !other?.keep;
  if (other?.keep) {
    const n = R.check.dropped.length;
    $('kept-other-words').textContent = other.cost < n
      ? `조정을 ${fmt(other.cost)}개로 줄이려면 앞 편성의 선택 ${fmt(other.keep.moved)}개를 옮겨야 해요(이 편성은 ${fmt(k.moved)}개).`
      : `조정을 ${fmt(other.cost)}개로 두면(이 편성보다 ${fmt(other.cost - n)}개 더) 옮길 선택이 ${fmt(k.moved)}개에서 ${fmt(other.keep.moved)}개로 줄어요.`;
    $('kept-switch').textContent = R.status === 'other' ? '처음 보여 준 편성으로 돌아가기' : '그 편성 보기';
  }
  const place = (a, b) => (a ? `${a} (${b} 블록)` : '조정');
  const rows = (list) => list.map((x) => el('tr', {}, el('td', { text: x.student }), el('td', { text: x.name }), el('td', { text: x.course }), el('td', { text: x.words }), el('td', { text: place(x.from, x.from_block) }), el('td', { text: place(x.to, x.to_block) })));
  const head = () => el('thead', {}, el('tr', {}, ...['학번', '이름', '과목', '바뀐 것', '앞', '지금'].map((h) => el('th', { text: h }))));
  $('kept-t').replaceChildren(...(moved.length ? [head(), el('tbody', {}, ...rows(moved.slice(0, 500)))] : []));
  $('kept-new').hidden = !added.length;
  $('kept-new-title').textContent = `새로 넣은 선택 ${fmt(added.length)}개 보기`;
  $('kept-new-t').replaceChildren(...(added.length ? [head(), el('tbody', {}, ...rows(added.slice(0, 500)))] : []));
}
async function switchKept() {
  const R = S.result;
  if (!R) return;
  if (R.status === 'other') { S.result = R.back; renderResult(); examChanged(); return; }
  if (!R.other) return;
  S.result = { plan: planOnly(R.other.plan), status: 'other', back: R };
  await recheck();
}

// student search
function matches() {
  const q = $('find').value.trim().toLowerCase();
  if (!q || !S.result?.check) return [];
  const names = S.result.check.names;
  const out = [];
  S.project.students.forEach((s, i) => {
    if (out.length < 30 && (s.id.toLowerCase().includes(q) || (names[i] || '').toLowerCase().includes(q))) out.push(i);
  });
  return out;
}
function litSections() {
  const m = matches();
  if (m.length !== 1 || !at) return new Set();
  const s = S.project.students[m[0]];
  return new Set([...(at.get(s.id)?.values() || [])]);
}
function renderFind() {
  const box = $('find-out');
  const m = matches();
  const R = S.result;
  if (!R?.check || !$('find').value.trim()) { box.replaceChildren(); return; }
  if (!m.length) { box.replaceChildren(el('p', { class: 'hint-p', text: '찾는 학생이 없어요.' })); return; }
  const drops = new Map(R.check.dropped.map((d) => [`${d.student}\u0000${d.course}`, d]));
  box.replaceChildren(...m.map((i) => {
    const s = S.project.students[i];
    const mine = at.get(s.id) || new Map();
    return el('div', { class: 'stu' }, el('b', { text: `${s.id} ${R.check.names[i] || ''}`.trim() }), ...s.courses.map((cn) => {
      const k = mine.get(cn);
      if (k !== undefined) { const sec = R.check.plan.sections[k]; return el('span', { text: `${R.check.labels[k]} → ${sec.block} 블록` }); }
      const d = drops.get(`${s.id}\u0000${cn}`);
      return el('span', { class: 'miss', text: `${cn} → 조정 필요${d ? ` (${d.reason})` : ''}`, title: d ? d.advice : '' });
    }));
  }));
}

// section menu: roll and fixing the course to its blocks
const menu = $('menu');
function closeMenu() { menu.hidden = true; menu.replaceChildren(); }
function openMenu(btn, i) {
  const R = S.result, s = R.check.plan.sections[i], label = R.check.labels[i];
  const co = course(s.course);
  const names = new Map(S.project.students.map((x, k) => [x.id, R.check.names[k] || '']));
  const here = [...new Set(R.check.plan.sections.filter((x) => x.course === s.course).map((x) => x.block))];
  const pinned = Array.isArray(co.blocks);
  const kids = [
    el('h4', { text: `${label} · ${s.block} 블록` }),
    el('p', { text: `${s.students.length}명 (반 인원 ${co.min ?? 1}~${co.max ?? '제한 없음'}${co.max ? '명' : ''})${s.teacher ? ` · ${s.teacher}` : ''}` }),
    el('ol', {}, ...s.students.map((id) => el('li', { text: `${id} ${names.get(id) || ''}`.trim() }))),
    el('div', { class: 'row-btns' },
      el('button', { type: 'button', class: 'secondary', text: pinned ? `${s.course} 고정 풀기` : `${s.course}${josa(s.course, '을', '를')} ${here.join(', ')} 블록에 고정`, onclick: () => {
        if (pinned) delete co.blocks; else co.blocks = blockIds().filter((b) => here.includes(b));
        closeMenu(); renderSettings(); renderResult(); changed();
      } }),
      el('button', { type: 'button', class: 'link', text: '닫기', onclick: closeMenu })),
  ];
  menu.setAttribute('aria-label', '반 명단');
  menu.replaceChildren(...kids);
  menu.hidden = false;
  const r = btn.getBoundingClientRect(), host = menu.offsetParent || document.body;
  const hr = host.getBoundingClientRect();
  menu.style.left = Math.max(4, Math.min(r.left - hr.left, hr.width - Math.min(420, hr.width * 0.92) - 4)) + 'px';
  menu.style.top = (r.bottom - hr.top + 4) + 'px';
  menu.querySelector('button')?.focus();
}
document.addEventListener('click', (e) => { if (!menu.hidden && !menu.contains(e.target) && !e.target.closest('#plan-t, #ex-grid, #ex-unplaced')) closeMenu(); });
document.addEventListener('keydown', (e) => { if (e.key === 'Escape' && !menu.hidden) closeMenu(); });

// ---- what one change would buy (바꿔 보기): one more section, one more student per section,
// one more classroom, a teacher's one more section or one more teacher, each tried alone
// from the plan on screen (op_whatif in a worker), next to searching as long with the
// settings as they are. Taking one makes its edit in the settings (a teacher it names who
// is not in the list joins it) and puts its plan on screen.
let W = null; // { plan (the plan it ran on), text (the settings), before, same, of, done, rows (heard so far), meta (the answer) }
let wiWorker = null, wiTimer = null;
const NO_BETTER = '이 바꿈으로 조정을 더 줄이는 편성은 찾지 못했어요';
function wiBusy(on) {
  $('wi-go').disabled = on; $('solve').disabled = on; $('resolve').disabled = on;
  $('wi-stop').hidden = !on; $('wi-progress').hidden = !on;
}
function wiEnded() { clearInterval(wiTimer); wiTimer = null; wiWorker = null; wiBusy(false); }
async function whatIf() {
  const R = S.result;
  if (!R?.check || R.status === 'searching' || !R.check.dropped.length || wiWorker) return;
  closeMenu();
  const seconds = +$('seconds').value;
  const text = JSON.stringify(S.project);
  const opts = { plan: R.plan, seconds };
  const run = { plan: R.plan, text, before: R.check.dropped.length, same: R.check.dropped.length, of: 0, done: 0, rows: [], meta: null };
  W = run;
  $('wi-status').textContent = ''; $('wi-status').className = 'status';
  wiBusy(true);
  renderWhatIf();
  const t0 = performance.now();
  const tick = () => {
    const s = (performance.now() - t0) / 1000;
    $('wi-bar').style.width = Math.min(100, (s / seconds) * 100) + '%';
    $('wi-progress-text').textContent = `하나씩 바꿔 보는 중… ${run.done}/${run.of || '?'} (${Math.floor(s)}초 / ${seconds}초)`;
  };
  tick();
  wiTimer = setInterval(tick, 250);
  const finish = (meta) => {
    wiEnded();
    if (W !== run) return;
    if (meta.error) { W = null; renderWhatIf(); $('wi-status').textContent = meta.error; $('wi-status').className = 'status err'; return; }
    if (S.result?.plan !== run.plan || JSON.stringify(S.project) !== run.text) {
      W = null; renderWhatIf();
      $('wi-status').textContent = '바꿔 보는 사이에 편성이나 설정이 바뀌었어요. 다시 해 주세요.';
      return;
    }
    run.meta = meta;
    $('wi-status').textContent = meta.words;
    renderWhatIf();
  };
  const heard = (m) => { run.of = m.of; run.done = m.done; run.same = m.same; if (m.trial) run.rows.push(m.trial); renderWhatIf(); };
  let w = null;
  try { w = new Worker(URL.createObjectURL(new Blob([WORKER], { type: 'text/javascript' }))); } catch { w = null; }
  if (!w) { // no worker: here (the page waits)
    await new Promise((r) => setTimeout(r, 50));
    try { finish((await call('whatif', text, opts)).meta); } catch (e) { finish({ error: String(e.message || e) }); }
    return;
  }
  wiWorker = w;
  w.onmessage = (e) => {
    const m = e.data;
    if (m.progress) { heard(m.progress); return; }
    if (m.done) { w.terminate(); finish(m.done); return; }
    if (m.failed) { w.terminate(); finish({ error: '계산 중 문제가 생겼어요: ' + m.failed }); }
  };
  w.onerror = (e) => { w.terminate(); finish({ error: '계산을 시작하지 못했어요: ' + (e.message || e) }); };
  w.postMessage({ module: await getModule(), op: 'whatif', project: text, opts });
}
function stopWhatIf() {
  if (!wiWorker) return;
  wiWorker.terminate();
  wiEnded();
  $('wi-status').textContent = `멈췄어요. 해 본 ${W ? W.rows.length : 0}가지만 보여요. 바꿈을 고르려면 끝까지 해 봐야 해요.`;
  renderWhatIf();
}
function renderWhatIf() {
  const R = S.result;
  if (W && !wiWorker && R?.plan !== W.plan) W = null;
  const can = !!(R?.check && R.status !== 'searching' && R.check.dropped.length);
  $('wi-box').hidden = !can && !wiWorker;
  const t = $('wi-t');
  if (!W) { t.replaceChildren(); return; }
  const meta = W.meta, same = meta ? meta.same.cost : W.same;
  const take = (label, fn) => el('button', { type: 'button', class: 'secondary', text: label, onclick: fn });
  const rows = [el('tr', {},
    el('td', { text: '설정은 그대로 두고 더 찾기' }),
    el('td', { class: 'n', text: same < W.before ? `${fmt(W.before)} → ${fmt(same)}` : `${fmt(W.before)} 그대로` }),
    el('td', { text: same < W.before ? '설정을 바꾸지 않고 찾은 편성' : '' }),
    el('td', {}, meta?.same.plan ? take('이 편성 쓰기', () => takeWhatIf(null)) : ''))];
  for (const r of meta ? meta.trials : W.rows) {
    const gain = meta ? r.gain : r.used && r.cost != null ? Math.max(0, same - r.cost) : 0;
    rows.push(el('tr', { class: gain > 0 ? 'helps' : '' },
      el('td', { text: r.words }),
      el('td', { class: 'n', text: gain > 0 ? `${fmt(same)} → ${fmt(r.cost)} (${fmt(gain)}개 적게)` : '줄지 않아요' }),
      el('td', { text: gain > 0 ? r.effect : NO_BETTER }),
      el('td', {}, meta && r.plan ? take('이대로 바꾸기', () => takeWhatIf(r)) : '')));
  }
  t.replaceChildren(el('thead', {}, el('tr', {}, ...['바꿔 보기', '조정', '어떻게 되나', ''].map((h) => el('th', { text: h })))), el('tbody', {}, ...rows));
}
function takeWhatIf(r) {
  const plan = r ? r.plan : W?.meta?.same.plan;
  if (!plan) return;
  if (r) {
    for (const part of r.edit) {
      if (part.rule !== undefined) { // one more of the special rooms of that name
        const lab = S.project.rules.find((x) => x.type === 'rooms' && x.name === part.rule);
        if (lab) Object.assign(lab, part.set);
        continue;
      }
      if (part.teacher !== undefined) {
        const t = S.project.teachers.find((x) => x.id === part.teacher);
        if (t) Object.assign(t, part.set); else S.project.teachers.push({ id: part.teacher, ...part.set });
        continue;
      }
      const obj = part.course !== undefined ? course(part.course) : S.project.blocks.find((b) => b.id === part.block);
      if (obj) Object.assign(obj, part.set);
    }
  }
  S.result = { plan: planOnly(plan), status: 'whatif', note: r ? r.words : '설정은 그대로 두고 더 찾은 편성' };
  W = null;
  $('wi-status').textContent = r ? `바꿨어요: ${r.words}. 설정 칸에도 들어갔어요.` : '설정은 그대로 두고 더 찾은 편성을 쓰기로 했어요.';
  renderSettings();
  if (r?.edit.some((part) => part.teacher !== undefined)) {
    for (const t of S.project.teachers) if (t.blocks && t.blocks.length >= blockIds().length) delete t.blocks;
    renderRuleBoxes();
    teacherStatus();
  }
  if (r?.edit.some((part) => part.rule !== undefined)) {
    renderRuleBoxes();
    $('labs-status').className = 'status';
    $('labs-status').textContent = `특별실 ${S.project.rules.filter((x) => x.type === 'rooms').map((x) => `${x.name} ${x.rooms}개(과목 ${x.courses.length}개)`).join(', ')}`;
  }
  refresh();
}

// ---- files
function xlsxPlan() {
  const R = S.result, sv = R.solved;
  const notes = [];
  if (R.status === 'stopped') notes.push('찾는 도중 멈춘 때의 가장 좋은 편성');
  else if (R.status === 'changed') notes.push('짠 뒤 설정이 바뀌어 지금 설정으로 점검한 편성');
  else if (R.status === 'whatif') notes.push(`바꿔 보기에서 고른 편성: ${R.note}`);
  else if (R.status === 'other') notes.push(statusWords(R));
  else if (sv) {
    notes.push(sv.words);
    if (sv.lower_bound > 0) notes.push(`어떻게 짜도 적어도 ${sv.lower_bound}개 선택은 조정이 필요함 (증명됨)`);
  }
  return { ...R.plan, title: S.project.title || '', notes, ...(S.earlier ? { earlier: S.earlier.plan } : {}) };
}
async function getXlsx() {
  const gs = $('get-status');
  try {
    const r = await call('xlsx', JSON.stringify(S.project), xlsxPlan());
    if (r.meta.error) throw new Error(r.meta.error);
    await save(r.meta.filename, r.data, 'application/vnd.openxmlformats-officedocument.spreadsheetml.sheet');
    gs.textContent = `${r.meta.filename}${josa(r.meta.filename, '을', '를')} 받았어요.`; gs.className = 'status';
  } catch (e) { gs.textContent = String(e.message || e); gs.className = 'status err'; }
}
function projectText() {
  const j = { app: 'anollim-blockplan', version: 1, ...S.project };
  if (S.result) j.plan = S.result.plan;
  if (S.earlier) j.earlier = S.earlier.plan;
  if (examTouched() || seatTouched()) j.exam = { ...X.set, ...(X.result ? { timetable: X.result.timetable } : {}), ...(seatTouched() ? { seat: { ...Y.set } } : {}) };
  return JSON.stringify(j, null, 1);
}
async function getProject(where) {
  await save(`${baseName()} 편성 파일.json`, new TextEncoder().encode(projectText()), 'application/json');
  $(where).textContent = '편성 파일을 받았어요. 다음에 "편성 파일 열기"로 이어서 쓰세요.';
  $(where).className = 'status';
}
async function getWcnf() {
  const r = await call('wcnf', JSON.stringify(S.project), {});
  if (r.meta.error) { $('get-status').textContent = r.meta.error; return; }
  await save(`${baseName()}.wcnf`, r.data, 'text/plain');
}
async function openProject(text, label) {
  const fs = $('file-status');
  let j;
  try { j = JSON.parse(text); } catch (e) { fs.textContent = `${label}${josa(label, '은', '는')} 편성 파일이 아니에요 (JSON이 아님).`; fs.className = 'status err'; return; }
  if (!j || !Array.isArray(j.blocks) || !Array.isArray(j.courses) || !Array.isArray(j.students)) { fs.textContent = `${label}${josa(label, '은', '는')} 편성 파일이 아니에요.`; fs.className = 'status err'; return; }
  const { app, version, plan, exam, earlier, ...project } = j;
  const r = (await call('bound', JSON.stringify(project))).meta;
  if (r.error) { fs.textContent = `${label}${josa(label, '을', '를')} 열 수 없어요: ${r.error}`; fs.className = 'status err'; return; }
  S.project = normalize(project);
  S.reg = null;
  S.result = plan && Array.isArray(plan.sections) ? { plan, status: 'loaded' } : null;
  S.earlier = earlier && Array.isArray(earlier.sections) ? { plan: earlier } : null;
  X.set = readExamSet(exam);
  Y.set = readSeatSet(exam?.seat);
  Y.result = null;
  const tt = readTimetable(exam?.timetable);
  X.model = null; X.over = null; X.err = '';
  X.result = tt ? { timetable: tt, status: 'loaded' } : null;
  $('reg-status').textContent = `편성 파일에서 학생 ${fmt(S.project.students.length)}명의 수강신청을 열었어요. 새 수강신청 파일을 넣으면 설정은 두고 학생만 바꿔요.`;
  $('reg-status').className = 'status';
  renderAll();
  await refresh();
  fs.textContent = `${label}${josa(label, '을', '를')} 열었어요.`; fs.className = 'status';
}

// ---- 5. exam timetable (고사 시간표): the exam week of the plan on screen (each student sits
// the courses of the sections they are in), else of the choices. The engine drafts it from
// the settings here; the page names the days from the first exam day, applies the fixed
// periods, and solves in a worker as for the plan. Moving an exam by hand checks again.
const EXAM_SET = () => ({ title: '', start: '', days: 0, periods: 3, max: 0, easy: 2, common: [], skip: [], fixed: {}, grades: [], shared: [] });
const X = {
  set: EXAM_SET(), // fixed: exam -> { day: index or -1, period: 1.. or 0 for any }
  model: null, // the engine's exam week, days named and fixed periods applied
  over: null, // op_exam_bound: takers and the reasons before solving
  err: '',
  from: '', // 'plan' or 'choices'
  renamed: [], // exams named after their grade when the grades' weeks merged: { week (1 is this one), from, to }
  notes: [], // what else the merge decided
  result: null, // { timetable: [{ exam, day, period }], check (op_exam_check), status, solved }
};
const WEEK = '일월화수목금토';
function examDayNames(n) { // weekdays from the first exam day: "7/6(월)"
  const m = /^(\d{4})-(\d{2})-(\d{2})$/.exec(X.set.start || '');
  if (!m || !n) return null;
  const d = new Date(+m[1], +m[2] - 1, +m[3]);
  if (Number.isNaN(d.getTime())) return null;
  const out = [];
  for (let guard = 0; out.length < n && guard < 400; guard++, d.setDate(d.getDate() + 1)) {
    const w = d.getDay();
    if (w !== 0 && w !== 6) out.push(`${d.getMonth() + 1}/${d.getDate()}(${WEEK[w]})`);
  }
  return out.length === n ? out : null;
}
const examPlan = () => { const R = S.result; return R && R.check && R.status !== 'searching' ? R.plan : null; };
const slotKey = (x) => `${x.day}\u0000${x.period}`;
const slotName = (x) => `${x.day} ${x.period}교시`;
function examSlots(m) {
  const out = [];
  for (const d of m.days) for (let p = 1; p <= d.periods; p++) out.push({ day: d.name, period: p });
  return out;
}
function followRename(id, ids, renamed) { // this grade's exam under its name in the week drafted now
  if (ids.has(id)) return id;
  const r = renamed.find((x) => x.week === 1 && x.from === id);
  if (r && ids.has(r.to)) return r.to;
  const suffix = `(${ownGrade() ? `${ownGrade()}학년` : '1번째'})`; // named after this grade, from a merge before
  return id.endsWith(suffix) && ids.has(id.slice(0, -suffix.length)) ? id.slice(0, -suffix.length) : id;
}
let examTimer = null;
function examChanged() { clearTimeout(examTimer); examTimer = setTimeout(examDraft, 250); }
async function examDraft() {
  clearTimeout(examTimer);
  if (!S.project) { X.model = null; X.over = null; X.err = ''; renderExam(); return; }
  const st = X.set, plan = examPlan();
  const opts = { plan, days: st.days || 0, periods: st.periods || 3, easy_per_day: st.easy, skip: st.skip, common: st.common };
  if (st.max) opts.max_per_day = st.max;
  if (st.title) opts.title = st.title;
  if (st.grades.length) { // the whole school: each added grade's week, shaped to these settings and merged after this one
    opts.grades = st.grades.map((g) => ({ week: g.week, common: g.common, skip: g.skip }));
    opts.shared = st.shared;
  }
  let r;
  try { r = (await call('exam_draft', JSON.stringify(S.project), opts)).meta; } catch (e) { r = { error: String(e.message || e) }; }
  if (r.error) { X.model = null; X.over = null; X.err = r.error; renderExam(); return; }
  const m = r.exam;
  const names = examDayNames(m.days.length);
  if (names) m.days.forEach((d, i) => { d.name = names[i]; });
  // a grade added or taken away renames this grade's exams (문학 ↔ 문학(2학년)): its fixed
  // periods and the timetable on screen follow
  const ids = new Set(m.exams.map((e) => e.id)), renamed = r.renamed || [];
  for (const k of Object.keys(st.fixed)) {
    const to = followRename(k, ids, renamed);
    if (to !== k && !st.fixed[to]) { st.fixed[to] = st.fixed[k]; delete st.fixed[k]; }
  }
  if (X.result) X.result.timetable = X.result.timetable.map((x) => ({ ...x, exam: followRename(x.exam, ids, renamed) }));
  for (const e of m.exams) {
    const f = st.fixed[e.id];
    if (!f) continue;
    if (f.day >= 0 && f.day < m.days.length) e.day = m.days[f.day].name;
    if (f.period > 0 && f.period <= (m.days[Math.max(0, f.day)] || m.days[0]).periods) e.period = f.period;
  }
  const old = X.model;
  if (old && X.result) { // the timetable on screen follows the days to their new names
    const to = new Map(old.days.map((d, i) => [d.name, m.days[i]?.name]));
    X.result.timetable = X.result.timetable.map((x) => ({ ...x, day: to.get(x.day) ?? x.day }));
  }
  let o;
  try { o = (await call('exam_bound', JSON.stringify(m))).meta; } catch (e) { o = { error: String(e.message || e) }; }
  if (o.error) { X.model = null; X.over = null; X.err = o.error; renderExam(); return; }
  X.model = m; X.over = o; X.err = ''; X.from = plan ? 'plan' : 'choices';
  X.renamed = r.renamed || []; X.notes = r.notes || [];
  if (X.result) await examRecheck(); else renderExam();
}
async function examRecheck() {
  const R = X.result, m = X.model;
  if (!R) return;
  if (!m) { renderExam(); return; }
  const per = new Map(m.days.map((d) => [d.name, d.periods]));
  const ids = new Set(m.exams.map((e) => e.id));
  const seen = new Set();
  const tt = R.timetable.filter((x) => ids.has(x.exam) && per.has(x.day) && x.period >= 1 && x.period <= per.get(x.day) && !seen.has(x.exam) && seen.add(x.exam));
  let meta;
  try { meta = (await call('exam_check', JSON.stringify(m), { exams: tt })).meta; } catch (e) { meta = { error: String(e.message || e) }; }
  if (X.result !== R) return;
  if (meta.error) {
    X.result = null;
    $('ex-status').textContent = `설정이 바뀌어 앞의 시간표가 맞지 않아요. 다시 짜 주세요. (${meta.error})`;
    $('ex-status').className = 'status';
    renderExam();
    return;
  }
  R.timetable = meta.timetable;
  R.check = meta;
  if (R.solved && !['searching', 'stopped', 'moved', 'loaded'].includes(R.status) && JSON.stringify(R.solved.result?.report) !== JSON.stringify(meta.report)) R.status = 'changed';
  renderExam();
}

let exWorker = null, exBest = null, exTick = null;
function exBusy(on) {
  $('ex-solve').disabled = on; $('ex-resolve').disabled = on;
  $('ex-stop').hidden = !on; $('ex-progress').hidden = !on;
}
async function examSolve() {
  const st = $('ex-status');
  st.className = 'status'; st.textContent = '';
  if (!S.project || exWorker) return;
  await examDraft();
  if (!X.model) { st.textContent = '고사 설정을 먼저 고쳐 주세요: ' + X.err; st.className = 'status err'; return; }
  closeMenu();
  const seconds = +$('ex-seconds').value;
  const text = JSON.stringify(X.model), easy = X.model.easy_per_day;
  // From the timetable on screen, when there is one (the engine sets aside one that breaks
  // a rule): the new one is no worse.
  const opts = X.result?.timetable?.length ? { seconds, start: X.result.timetable } : { seconds };
  exBest = null;
  exBusy(true);
  const t0 = performance.now();
  const tick = () => {
    const s = (performance.now() - t0) / 1000;
    $('ex-bar').style.width = Math.min(100, (s / seconds) * 100) + '%';
    $('ex-progress-text').textContent = exBest ? `더 나은 시간표를 찾는 중… 지금 하루 ${easy}과목을 넘겨 보는 시험 ${fmt(exBest.cost)}개 (${Math.floor(s)}초 / ${seconds}초)` : `시간표를 찾는 중… (${Math.floor(s)}초 / ${seconds}초)`;
  };
  tick();
  exTick = setInterval(tick, 250);
  const finish = async (meta) => {
    clearInterval(exTick); exTick = null; exWorker = null;
    exBusy(false);
    if (meta.error) { st.textContent = meta.error; st.className = 'status err'; return; }
    if (!meta.result) { st.textContent = meta.words || '시간표를 찾지 못했어요.'; st.className = 'status err'; return; }
    X.result = { timetable: meta.result.timetable, check: meta.result, status: meta.status, solved: meta };
    if (!X.model || JSON.stringify(X.model) !== text) await examRecheck(); else renderExam();
    $('ex-result').scrollIntoView({ behavior: 'smooth', block: 'start' });
  };
  let w = null;
  try { w = new Worker(URL.createObjectURL(new Blob([WORKER], { type: 'text/javascript' }))); } catch { w = null; }
  if (!w) {
    await new Promise((r) => setTimeout(r, 50));
    try { await finish((await call('exam_solve', text, opts)).meta); } catch (e) { await finish({ error: String(e.message || e) }); }
    return;
  }
  exWorker = w;
  w.onmessage = (e) => {
    const m = e.data;
    if (m.progress) { exBest = m.progress; examLive(exBest.timetable); return; }
    if (m.done) { w.terminate(); finish(m.done); return; }
    if (m.failed) { w.terminate(); finish({ error: '계산 중 문제가 생겼어요: ' + m.failed }); }
  };
  w.onerror = (e) => { w.terminate(); finish({ error: '계산을 시작하지 못했어요: ' + (e.message || e) }); };
  w.postMessage({ module: await getModule(), op: 'exam_solve', project: text, opts });
}
async function examStop() {
  if (!exWorker) return;
  exWorker.terminate(); exWorker = null;
  clearInterval(exTick); exTick = null;
  exBusy(false);
  if (!exBest) { $('ex-status').textContent = '멈췄어요. 아직 찾은 시간표가 없어요.'; return; }
  X.result = { timetable: exBest.timetable, status: 'stopped' };
  await examRecheck();
}
let exLiveAt = 0;
async function examLive(tt) {
  const now = performance.now();
  if (now - exLiveAt < 1000) return;
  exLiveAt = now;
  X.result = { timetable: tt, status: 'searching' };
  await examRecheck();
}

function renderExam() {
  $('exam-card').hidden = !S.project;
  if (!S.project) { renderSeat(); return; }
  keepFocus(renderExamSettings);
  renderExamBound();
  renderExamResult();
  renderSeat();
}
const setVal = (id, v) => { if (document.activeElement !== $(id)) $(id).value = v; };
const GRADE_KINDS = { plan: '편성 파일의 반 배정대로', choices: '수강신청대로', roster: '학생 명단: 모두 같은 시험', week: '고사 주간 파일' };
function gradeOfIds(ids) { // the grade of five-digit 학번s (20305: 2) when they all share it, as the engine reads it
  let g = null;
  for (const id of ids) {
    const m = /^([1-9])\d{4}$/.exec(typeof id === 'string' ? id : '');
    if (!m) continue;
    if (g === null) g = m[1]; else if (g !== m[1]) return null;
  }
  return g;
}
const ownGrade = () => gradeOfIds(S.project.students.map((x) => x.id));
const gradeName = (g, i) => (g ? `${g}학년` : i ? `더한 학년 ${i}` : '이 학년');
function renderExamSettings() {
  const st = X.set, m = X.model, plan = examPlan();
  const left = plan ? plan.dropped.length : 0;
  $('ex-source').textContent = (plan
    ? `블록 편성의 반 배정대로 시험을 봐요${left ? ` (조정이 필요한 선택 ${fmt(left)}개는 빼고)` : ''}. 편성을 다시 짜면 따라 바뀌어요.`
    : '아직 블록 편성이 없어 수강신청대로 시험을 봐요. 블록 편성을 짜면 반 배정대로 바뀌어요.')
    + (st.grades.length ? ` 다른 학년 ${st.grades.length}개를 더해 학교 전체(학생 ${fmt(X.over?.students ?? 0)}명)의 시간표를 짜요.` : '');
  setVal('ex-title', st.title);
  $('ex-title').placeholder = m?.title || '예: 2027학년도 1학기 기말고사';
  setVal('ex-start', st.start);
  setVal('ex-days', st.days || '');
  $('ex-days').placeholder = m ? `자동 ${m.days.length}` : '자동';
  setVal('ex-periods', st.periods);
  setVal('ex-max', st.max || '');
  $('ex-max').placeholder = String(st.periods);
  setVal('ex-easy', st.easy);
  setVal('ex-common', st.common.join(', '));
  renderGrades();
  // every course someone chose, then the exams everyone sits; with other grades, each
  // grade's exams under its name (an exam named after its grade when two grades have it)
  const takers = new Map((X.over?.exams || []).map((x) => [x.id, x.takers]));
  const chosen = chosenCounts();
  const own = S.project.courses.filter((c) => (chosen.get(c.id) || 0) > 0).map((c) => c.id);
  const weeks = [{ label: `${gradeName(ownGrade(), 0)} (이 편성)`, names: own, common: st.common, skip: st.skip, set: (v) => { st.skip = v; } }]
    .concat(st.grades.map((g, i) => ({ label: `${gradeName(g.grade, i + 1)} (${g.name || GRADE_KINDS[g.kind]})`, names: g.week.exams.map((x) => x.id), common: g.common, skip: g.skip, set: (v) => { g.skip = v; } })));
  const rename = new Map(X.renamed.map((r) => [`${r.week - 1}\u0000${r.from}`, r.to]));
  const days = m ? m.days.map((d) => d.name) : [];
  const body = [];
  weeks.forEach((w, k) => {
    const rows = [...w.names];
    for (const n of w.common) if (!rows.includes(n)) rows.push(n);
    if (weeks.length > 1) body.push(el('tr', { class: 'grade-row' }, el('th', { colspan: 5, text: w.label })));
    for (const name of rows) {
      const id = rename.get(`${k}\u0000${name}`) ?? name;
      const common = w.common.includes(name);
      const off = w.skip.includes(name) && !common;
      const f = st.fixed[id] || { day: -1, period: 0 };
      const daySel = el('select', { 'aria-label': `${id} 시험 날`, disabled: off, onchange: (e) => setFixed(id, { day: +e.target.value }) },
        el('option', { value: -1, text: '자동' }), ...days.map((d, i) => el('option', { value: i, text: d, selected: f.day === i })));
      const perSel = el('select', { 'aria-label': `${id} 시험 교시`, disabled: off, onchange: (e) => setFixed(id, { period: +e.target.value }) },
        el('option', { value: 0, text: '자동' }), ...Array.from({ length: st.periods }, (_, i) => el('option', { value: i + 1, text: `${i + 1}교시`, selected: f.period === i + 1 })));
      const n = takers.get(id);
      body.push(el('tr', { class: !off && (f.day >= 0 || f.period > 0) ? 'pinned' : '' },
        el('td', { text: id }),
        el('td', { class: 'n', text: off ? '–' : fmt(n ?? 0) }),
        el('td', {}, common ? el('span', { class: 'hint-i', text: '모두 봄' }) : el('label', { class: 'bk' }, el('input', { type: 'checkbox', checked: !off, 'aria-label': `${id} 지필고사 있음`, onchange: (e) => {
          w.set(e.target.checked ? w.skip.filter((x) => x !== name) : [...w.skip, name]);
          examChanged(); keepFocus(renderExamSettings);
        } }), '있음')),
        el('td', {}, daySel), el('td', {}, perSel)));
    }
  });
  $('ex-courses').replaceChildren(el('thead', {}, el('tr', {}, ...['과목', '응시', '지필고사', '날', '교시'].map((h) => el('th', { text: h })))), el('tbody', {}, ...body));
}
function renderGrades() { // the grades added to this exam week, each with the exams all its students sit
  const st = X.set, on = st.grades.length > 0;
  $('ex-grades').hidden = !on;
  $('ex-shared-l').hidden = !on;
  setVal('ex-shared', st.shared.join(', '));
  if (!on) { $('ex-grades').replaceChildren(); return; }
  const rows = st.grades.map((g, i) => {
    const exams = new Set([...g.week.exams.map((x) => x.id).filter((id) => !g.skip.includes(id)), ...g.common]);
    return el('tr', {},
      el('td', { text: gradeName(g.grade, i + 1) }),
      el('td', { text: `${g.name}${g.name ? ': ' : ''}${GRADE_KINDS[g.kind]}` }),
      el('td', { class: 'n', text: `${fmt(g.week.students.length)}명` }),
      el('td', { class: 'n', text: `${fmt(exams.size)}과목` }),
      el('td', {}, el('input', { type: 'text', class: 'wide', value: g.common.join(', '), placeholder: g.kind === 'roster' ? '예: 공통국어1, 공통수학1, 공통영어1, 한국사1, 통합사회1, 통합과학1' : '예: 문학, 영어Ⅰ', 'aria-label': `${gradeName(g.grade, i + 1)} 모두 보는 시험`, onchange: (e) => {
        g.common = [...new Set(splitNames(e.target.value))]; examChanged(); keepFocus(renderExamSettings);
      } })),
      el('td', {}, el('button', { type: 'button', class: 'secondary', text: '빼기', 'aria-label': `${gradeName(g.grade, i + 1)} 빼기`, onclick: () => {
        st.grades.splice(i, 1);
        const name = gradeName(g.grade, i + 1);
        $('ex-grade-status').textContent = `${name}${josa(name, '을', '를')} 뺐어요.`; $('ex-grade-status').className = 'status';
        examChanged(); renderExam();
      } })));
  });
  $('ex-grades').replaceChildren(el('thead', {}, el('tr', {}, ...['학년', '파일', '학생', '시험', '모두 보는 시험 (쉼표로)', ''].map((h) => el('th', { text: h })))), el('tbody', {}, ...rows));
}
// Another grade's students and exams, from its project file (with a plan, the sections'
// students), its registration, or its list of students (every one sitting the exams typed
// for it): its week is drafted once here, then shaped to these settings each time.
async function addGrade(f, roster) {
  const st = $('ex-grade-status');
  st.className = 'status';
  if (!f || !S.project) return;
  if (f.size > 50 * 1024 * 1024) { st.textContent = `${f.name}: 파일이 너무 커요 (50MB까지)`; st.className = 'status err'; return; }
  st.textContent = `${f.name} 읽는 중…`;
  const bytes = new Uint8Array(await f.arrayBuffer());
  let week = null, kind = '', common = [], skip = [];
  const notes = [];
  try {
    const answer = async (op, input, opts) => { const r = (await call(op, input, opts)).meta; if (r.error) throw new Error(r.error); return r; };
    if (roster) {
      const r = await answer('exam_roster', bytes, {});
      week = r.exam; kind = 'roster';
      notes.push(...r.table.warnings, ...r.roster.warnings);
    } else if (/\.json$/i.test(f.name)) {
      let j;
      try { j = JSON.parse(new TextDecoder().decode(bytes)); } catch { throw new Error('JSON이 아니에요'); }
      if (j && Array.isArray(j.blocks) && Array.isArray(j.courses) && Array.isArray(j.students)) {
        const { app, version, plan, exam, earlier: _earlier, ...project } = j;
        const p = plan && Array.isArray(plan.sections) ? plan : null;
        week = (await answer('exam_draft', JSON.stringify(project), p ? { plan: p } : {})).exam;
        kind = p ? 'plan' : 'choices';
        const es = readExamSet(exam); // the exams that grade set for itself
        common = es.common; skip = es.skip;
      } else if (j && Array.isArray(j.days) && Array.isArray(j.exams) && Array.isArray(j.students)) {
        await answer('exam_bound', JSON.stringify(j));
        week = j; kind = 'week';
      } else throw new Error('편성 파일도 고사 주간 파일도 아니에요');
    } else {
      const r = await answer('import', bytes, {});
      week = (await answer('exam_draft', JSON.stringify(r.project), {})).exam;
      kind = 'choices';
      notes.push(...r.table.warnings, ...r.registration.warnings);
    }
  } catch (e) {
    st.textContent = `${f.name}${josa(f.name, '을', '를')} 더하지 못했어요: ${e.message || e}`;
    st.className = 'status err';
    return;
  }
  const grade = gradeOfIds(week.students.map((x) => x.id));
  const twice = grade && (grade === ownGrade() || X.set.grades.some((g) => g.grade === grade));
  X.set.grades.push({ name: f.name, kind, grade, week, common, skip });
  const what = grade ? `${grade}학년 ` : '';
  st.textContent = `${f.name}에서 ${what}학생 ${fmt(week.students.length)}명을 더했어요(${GRADE_KINDS[kind]}).`
    + (kind === 'roster' ? ' 이 학년이 보는 시험을 아래 "모두 보는 시험" 칸에 적어 주세요.' : '')
    + (twice ? ` ${grade}학년은 이미 있어요: 학번이 같은 학생은 한 사람으로, 이름이 같은 시험은 한 시험으로 봐요.` : '')
    + (notes.length ? ` 참고: ${notes.join(' ')}` : '');
  examChanged();
  renderExam();
}
function setFixed(id, change) {
  const f = { day: -1, period: 0, ...(X.set.fixed[id] || {}), ...change };
  if (f.day < 0 && f.period <= 0) delete X.set.fixed[id]; else X.set.fixed[id] = f;
  examChanged();
}
function renderExamBound() {
  const box = $('ex-bound');
  if (X.err) { box.replaceChildren(el('div', { class: 'bound must' }, el('p', {}, el('b', { text: '고사 설정을 고쳐야 짤 수 있어요: ' }), X.err))); return; }
  const o = X.over, m = X.model;
  if (!o || !m) { box.replaceChildren(); return; }
  let head = `학생 ${fmt(o.students)}명, 시험 ${fmt(o.exams.length)}과목, 시험 시간 ${fmt(o.slots)}개(${m.days.length}일, 하루 ${m.days[0]?.periods ?? 0}교시), 한 학생이 많아야 ${o.most_exams}과목. `;
  if (X.renamed.length) { // the grades' exams of one name, each grade's own paper
    const names = [...new Set(X.renamed.map((r) => r.from))];
    head += `이름이 같은 시험 ${names.length}개(${names.slice(0, 4).join(', ')}${names.length > 4 ? ' 등' : ''})는 학년마다 따로 봐요. 같은 시험지라면 "여러 학년이 같은 시험지로 보는 과목"에 적으세요. `;
  }
  for (const n of X.notes) head += `${n}. `;
  const msgs = o.bound.messages;
  const list = msgs.slice(0, 12).map((x) => el('li', { text: x }));
  if (msgs.length > 12) list.push(el('li', { text: `…그리고 ${msgs.length - 12}가지 더` }));
  if (o.bound.none) box.replaceChildren(el('div', { class: 'bound must' }, el('p', {}, head, el('b', { text: '이 조건으로는 시간표가 없어요.' }), ' 이유:'), el('ul', {}, ...list)));
  else if (o.bound.cost > 0) box.replaceChildren(el('div', { class: 'bound' }, el('p', {}, head, el('b', { text: `어떻게 짜도 하루 ${m.easy_per_day}과목을 넘겨 보는 시험이 적어도 ${fmt(o.bound.cost)}개 있어요.` }), ' 이유:'), el('ul', {}, ...list)));
  else box.replaceChildren(el('div', { class: 'bound' }, el('p', { text: head + '짜기 전에 찾은 걸림돌은 없어요.' })));
}
function examHeadline(R) {
  const rep = R.check.report, easy = X.model.easy_per_day;
  if (R.status === 'searching') return `찾는 중… 지금까지 가장 좋은 시간표 (하루 ${easy}과목을 넘겨 보는 경우 ${fmt(rep.heavy_days)}번)`;
  if (rep.hard) return `꼭 지킬 조건을 ${fmt(rep.hard)}곳 어겼어요`;
  if (!rep.heavy_days) return `모든 학생이 하루 ${easy}과목 이하로 시험을 봐요`;
  return `하루 ${easy}과목을 넘겨 보는 경우가 ${fmt(rep.heavy_days)}번 있어요`;
}
function examWords(R) {
  if (R.status === 'searching') return '더 나은 시간표를 찾고 있어요.';
  if (R.status === 'stopped') return '멈춘 때까지 찾은 가장 좋은 시간표예요.';
  if (R.status === 'loaded') return '편성 파일에서 연 시간표예요. 지금 설정으로 다시 점검했어요.';
  if (R.status === 'moved') return '손으로 옮긴 시간표예요. 옮길 때마다 다시 점검해요.';
  if (R.status === 'changed') return '짠 뒤에 설정이나 편성이 바뀌어 지금 설정으로 다시 점검했어요. 다시 짜면 나아질 수 있어요.';
  return R.solved?.words || '';
}
function examClashes(m, tt) { // exams some student sits at the same time as another
  const at = new Map(tt.map((x) => [x.exam, slotKey(x)]));
  const bad = new Set();
  for (const s of m.students) {
    const seen = new Map();
    for (const e of s.exams) {
      const k = at.get(e);
      if (k == null) continue;
      if (seen.has(k)) { bad.add(e); bad.add(seen.get(k)); } else seen.set(k, e);
    }
  }
  return bad;
}
function examChip(exam, takers, bad, lit) {
  const f = X.set.fixed[exam];
  return el('button', { type: 'button', class: ['sec', f ? 'pinned' : '', bad.has(exam) ? 'bad' : '', lit.has(exam) ? 'lit' : ''].filter(Boolean).join(' '), 'data-exam': exam, 'aria-label': `${exam}, ${takers}명${f ? ', 고정' : ''}${bad.has(exam) ? ', 겹침' : ''}`, onclick: (e) => openExamMenu(e.currentTarget, exam) },
    el('span', { class: 'cn', text: exam }), el('span', { class: 'sz', text: `${fmt(takers)}명` }));
}
function renderExamResult() {
  const R = X.result, m = X.model;
  if (!R || !R.check || !m) { $('ex-result').hidden = true; return; }
  const c = R.check, rep = c.report, easy = m.easy_per_day;
  $('ex-result').hidden = false;
  $('ex-headline').textContent = examHeadline(R);
  $('ex-words').textContent = examWords(R);
  const sv = ['searching', 'stopped', 'changed', 'moved', 'loaded'].includes(R.status) ? null : R.solved;
  const used = c.grid.filter((g) => g.exams.length).length;
  const facts = [
    [`시험 <b>${fmt(m.exams.length)}</b>과목`, true],
    [`학생 <b>${fmt(m.students.length)}</b>명`, true],
    [`시험 시간 <b>${fmt(used)}</b>/${fmt(c.grid.length)}개 씀`, true],
    [`하루 ${easy}과목을 넘겨 보는 경우 <b>${fmt(rep.heavy_days)}</b>번`, rep.heavy_days === 0],
  ];
  if (rep.cost !== rep.heavy_days) facts.push([`넘겨 보는 시험 <b>${fmt(rep.cost)}</b>개`, false]);
  if (sv && sv.status === 'optimal' && rep.cost) facts.push(['더 줄일 수 없음을 <b>확인</b>했어요', true]);
  else if (sv && sv.lower_bound > 0) facts.push([`어떻게 짜도 넘겨 보는 시험이 적어도 <b>${fmt(sv.lower_bound)}</b>개`, false]);
  if (sv && sv.started != null) facts.push([`앞의 시간표(넘겨 보는 시험 <b>${fmt(sv.started)}</b>개)에서 출발`, true]);
  if (sv) facts.push([`<b>${(sv.elapsed_ms / 1000).toFixed(1)}</b>초 걸림`, true]);
  $('ex-facts').replaceChildren(...facts.map(([h, good]) => { const li = el('li', { class: good ? 'good' : '' }); li.innerHTML = h; return li; }));

  // the grid: a row per period, a column per day, a chip per exam
  const cell = new Map(c.grid.map((g) => [slotKey(g), g]));
  const bad = examClashes(m, R.timetable), lit = exLit();
  const perDay = new Map(c.per_day.map((x) => [x.day, x]));
  const maxP = Math.max(1, ...m.days.map((d) => d.periods));
  const head = el('tr', {}, el('th', { text: '' }), ...m.days.map((d) => {
    const n = c.grid.filter((g) => g.day === d.name).reduce((a, g) => a + g.exams.length, 0);
    const pd = perDay.get(d.name);
    return el('th', { scope: 'col' }, d.name, el('small', { text: `시험 ${n}과목${pd?.heavy ? ` · ${easy}과목 넘김 ${fmt(pd.heavy)}명` : ''}${pd?.over ? ` · 최대 넘김 ${fmt(pd.over)}명` : ''}` }));
  }));
  const rows = Array.from({ length: maxP }, (_, i) => el('tr', {}, el('th', { scope: 'row', text: `${i + 1}교시` }), ...m.days.map((d) => {
    if (i + 1 > d.periods) return el('td', { class: 'off' });
    const g = cell.get(slotKey({ day: d.name, period: i + 1 }));
    return el('td', {}, ...(g ? g.exams : []).map((x) => examChip(x.exam, x.takers, bad, lit)));
  })));
  $('ex-grid').replaceChildren(el('thead', {}, head), el('tbody', {}, ...rows));
  const placed = new Set(R.timetable.map((x) => x.exam));
  const takers = new Map((X.over?.exams || []).map((x) => [x.id, x.takers]));
  const loose = m.exams.filter((e) => !placed.has(e.id));
  $('ex-unplaced').replaceChildren(...(loose.length ? [el('span', { class: 'status err', text: '시간이 없는 시험:' }), ...loose.map((e) => examChip(e.id, takers.get(e.id) ?? 0, new Set([e.id]), lit))] : []));
  $('ex-problems').replaceChildren(...rep.messages.slice(0, 300).map((x) => el('li', { class: 'bad', text: '꼭 지킬 조건: ' + x })));

  const hv = c.heavy;
  $('ex-heavy-title').textContent = rep.heavy_days ? `하루 ${easy}과목을 넘겨 보는 경우 ${fmt(rep.heavy_days)}번` : `하루 ${easy}과목을 넘겨 보는 학생이 없어요`;
  const show = hv.slice(0, 300);
  const trs = show.map((h) => el('tr', {}, el('td', { text: h.student }), el('td', { text: h.name }), el('td', { text: h.day }), el('td', { class: 'n', text: h.exams.length }), el('td', { text: h.exams.join(', ') })));
  if (rep.heavy_days > show.length) trs.push(el('tr', {}, el('td', { colspan: 5, text: `…그리고 ${fmt(rep.heavy_days - show.length)}번 더 (엑셀의 '하루 많은 날' 시트에 모두 있어요)` })));
  $('ex-heavy').replaceChildren(...(hv.length ? [el('thead', {}, el('tr', {}, ...['학번', '이름', '날', '과목 수', '과목'].map((h) => el('th', { text: h })))), el('tbody', {}, ...trs)] : []));
  $('ex-tech').textContent = sv ? `변수 ${fmt(sv.size.vars)}개, 꼭 지킬 절 ${fmt(sv.size.hard)}개, 가능하면 절 ${fmt(sv.size.soft)}개 · ${(sv.elapsed_ms / 1000).toFixed(1)}초 동안 ${fmt(sv.improvements)}번 나아짐 · 넘겨 보는 시험 ${sv.cost ?? '-'}개 (증명된 아래 한계 ${fmt(sv.lower_bound)}개)${sv.started != null ? ` · 앞의 시간표(${fmt(sv.started)}개)에서 출발` : ''}` : '점검만 했어요 (풀이 정보 없음)';
  renderExamFind();
}

// student search
function exMatches() {
  const q = $('ex-find').value.trim().toLowerCase();
  if (!q || !X.model) return [];
  const out = [];
  X.model.students.forEach((s, i) => {
    if (out.length < 30 && (s.id.toLowerCase().includes(q) || (s.name || '').toLowerCase().includes(q))) out.push(i);
  });
  return out;
}
function exLit() {
  const m = exMatches();
  return m.length === 1 ? new Set(X.model.students[m[0]].exams) : new Set();
}
function renderExamFind() {
  const box = $('ex-find-out');
  const R = X.result;
  if (!R?.check || !$('ex-find').value.trim()) { box.replaceChildren(); return; }
  const found = exMatches();
  if (!found.length) { box.replaceChildren(el('p', { class: 'hint-p', text: '찾는 학생이 없어요.' })); return; }
  const at = new Map(R.timetable.map((x) => [x.exam, x]));
  const order = new Map(examSlots(X.model).map((s, i) => [slotKey(s), i]));
  const rank = (e) => (at.has(e) ? order.get(slotKey(at.get(e))) ?? 1e9 : 1e9);
  box.replaceChildren(...found.map((i) => {
    const s = X.model.students[i];
    return el('div', { class: 'stu' }, el('b', { text: `${s.id} ${s.name || ''}`.trim() }), ...[...s.exams].sort((a, b) => rank(a) - rank(b)).map((e) => {
      const x = at.get(e);
      return x ? el('span', { text: `${slotName(x)} ${e}` }) : el('span', { class: 'miss', text: `${e} → 시간 없음` });
    }));
  }));
}

// exam menu: takers, moving it by hand, fixing it
function openExamMenu(btn, exam) {
  const m = X.model, R = X.result;
  if (!m || !R) return;
  const here = R.timetable.find((x) => x.exam === exam);
  const takers = m.students.filter((s) => s.exams.includes(exam));
  const inSlot = new Map();
  for (const x of R.timetable) {
    if (x.exam === exam) continue;
    const k = slotKey(x);
    if (!inSlot.has(k)) inSlot.set(k, new Set());
    inSlot.get(k).add(x.exam);
  }
  const clashAt = (k) => { const ex = inSlot.get(k); return ex ? takers.filter((s) => s.exams.some((e) => ex.has(e))).length : 0; };
  const fixed = X.set.fixed[exam];
  const sel = el('select', { 'aria-label': `${exam} 옮길 시간` }, ...examSlots(m).map((s) => {
    const k = slotKey(s), n = clashAt(k), others = [...(inSlot.get(k) || [])];
    return el('option', { value: k, selected: !!here && slotKey(here) === k, text: `${slotName(s)} ${others.length ? `(${others.slice(0, 3).join(', ')}${others.length > 3 ? ' 등' : ''})` : '(빈 시간)'}${n ? ` · 겹치는 학생 ${n}명` : ''}` });
  }));
  menu.setAttribute('aria-label', '시험');
  menu.replaceChildren(
    el('h4', { text: `${exam} · ${here ? slotName(here) : '시간 없음'}` }),
    el('p', { text: `${fmt(takers.length)}명 응시${fixed ? ' · 고정한 시험' : ''}` }),
    el('label', {}, '옮길 시간', sel),
    el('div', { class: 'row-btns' },
      el('button', { type: 'button', class: 'secondary', text: '옮기기', onclick: () => moveExam(exam, sel.value) }),
      el('button', { type: 'button', class: 'secondary', text: fixed ? '고정 풀기' : '이 시간에 고정', disabled: !fixed && !here, onclick: () => {
        if (fixed) delete X.set.fixed[exam];
        else X.set.fixed[exam] = { day: m.days.findIndex((d) => d.name === here.day), period: here.period };
        closeMenu(); renderExam(); examChanged();
      } }),
      el('button', { type: 'button', class: 'link', text: '닫기', onclick: closeMenu })));
  menu.hidden = false;
  const r = btn.getBoundingClientRect(), host = menu.offsetParent || document.body;
  const hr = host.getBoundingClientRect();
  menu.style.left = Math.max(4, Math.min(r.left - hr.left, hr.width - Math.min(420, hr.width * 0.92) - 4)) + 'px';
  menu.style.top = (r.bottom - hr.top + 4) + 'px';
  sel.focus();
}
async function moveExam(exam, k) {
  const R = X.result, m = X.model;
  const [day, p] = k.split('\u0000');
  closeMenu();
  R.timetable = [...R.timetable.filter((x) => x.exam !== exam), { exam, day, period: +p }];
  R.status = 'moved';
  if (X.set.fixed[exam]) { // a fixed exam keeps its fixing where it was moved
    X.set.fixed[exam] = { day: m.days.findIndex((d) => d.name === day), period: +p };
    await examDraft();
  } else await examRecheck();
}

function examNotes() {
  const R = X.result, sv = R.solved, notes = [X.from === 'plan' ? '블록 편성의 반 배정대로' : '수강신청대로 (블록 편성 전)'];
  if (R.status === 'stopped') notes.push('찾는 도중 멈춘 때의 가장 좋은 시간표');
  else if (R.status === 'moved') notes.push('손으로 옮긴 시간표');
  else if (R.status === 'changed') notes.push('짠 뒤 설정이 바뀌어 지금 설정으로 점검한 시간표');
  else if (R.status === 'loaded') notes.push('편성 파일에서 연 시간표');
  else if (sv) {
    notes.push(sv.words);
    if (sv.lower_bound > 0) notes.push(`어떻게 짜도 하루 ${X.model.easy_per_day}과목을 넘겨 보는 시험이 적어도 ${sv.lower_bound}개 (증명됨)`);
  }
  return notes;
}
async function getExamXlsx() {
  const gs = $('ex-get-status');
  try {
    const r = await call('exam_xlsx', JSON.stringify(X.model), { exams: X.result.timetable, title: X.model.title, notes: examNotes() });
    if (r.meta.error) throw new Error(r.meta.error);
    await save(r.meta.filename, r.data, XLSX);
    gs.textContent = `${r.meta.filename}${josa(r.meta.filename, '을', '를')} 받았어요.`; gs.className = 'status';
  } catch (e) { gs.textContent = String(e.message || e); gs.className = 'status err'; }
}
async function getProctorXlsx(seated) { // the workbook the proctor app reads (with the seating: its rooms period by period)
  const gs = $(seated ? 'sr-get-status' : 'ex-get-status');
  try {
    if (seated && seatStale()) throw new Error('설정이나 고사 시간표가 바뀌었어요. 고사실을 다시 배정한 뒤 받아 주세요.');
    const opts = { exams: X.result.timetable, title: X.model.title, first_day: X.set.start || '' };
    if (seated) opts.seating = Y.result.meta.result.seating;
    const r = await call('exam_proctor', JSON.stringify(X.model), opts);
    if (r.meta.error) throw new Error(r.meta.error);
    await save(r.meta.filename, r.data, XLSX);
    const more = r.meta.dates ? '' : ' 첫 시험 날을 정하면 날짜도 들어가요.';
    const notes = r.meta.notes.length ? ` 참고: ${r.meta.notes.join(' / ')}` : '';
    const what = seated ? `고사실 ${r.meta.rooms.length}곳(교시마다 ${r.meta.uses}번 쓰임)` : `고사실 ${r.meta.rooms.length}곳`;
    gs.textContent = `${r.meta.filename}${josa(r.meta.filename, '을', '를')} 받았어요. '시험 감독 배정' 화면에 놓고 교사 명단만 더하면 시험 ${r.meta.periods}교시, ${what}의 감독을 배정해요.${more}${notes}`;
    gs.className = 'status';
  } catch (e) { gs.textContent = String(e.message || e); gs.className = 'status err'; }
}
const examTouched = () => !!X.result || JSON.stringify(X.set) !== JSON.stringify(EXAM_SET());
function readExamSet(e) { // the exam settings of a project file, each field checked
  const d = EXAM_SET();
  if (!e || typeof e !== 'object') return d;
  const int = (v, lo, hi, dflt) => (Number.isInteger(v) && v >= lo && v <= hi ? v : dflt);
  const strs = (v) => (Array.isArray(v) ? [...new Set(v.filter((x) => typeof x === 'string' && x.trim()).map((x) => x.trim()))] : []);
  const fixed = {};
  if (e.fixed && typeof e.fixed === 'object') {
    for (const [k, v] of Object.entries(e.fixed)) {
      if (!v || typeof v !== 'object') continue;
      const f = { day: int(v.day, -1, 30, -1), period: int(v.period, 0, 12, 0) };
      if (f.day >= 0 || f.period > 0) fixed[k] = f;
    }
  }
  return {
    title: typeof e.title === 'string' ? e.title.trim() : '',
    start: typeof e.start === 'string' && /^\d{4}-\d{2}-\d{2}$/.test(e.start) ? e.start : '',
    days: int(e.days, 0, 31, 0), periods: int(e.periods, 1, 12, 3), max: int(e.max, 0, 12, 0), easy: int(e.easy, 0, 12, 2),
    common: strs(e.common), skip: strs(e.skip), fixed,
    grades: Array.isArray(e.grades) ? e.grades.filter((g) => g && typeof g === 'object' && g.week && typeof g.week === 'object' && Array.isArray(g.week.students) && Array.isArray(g.week.exams)).map((g) => ({
      name: typeof g.name === 'string' ? g.name : '', kind: GRADE_KINDS[g.kind] ? g.kind : 'week',
      grade: typeof g.grade === 'string' && /^[1-9]$/.test(g.grade) ? g.grade : gradeOfIds(g.week.students.map((x) => x && x.id)),
      week: g.week, common: strs(g.common), skip: strs(g.skip),
    })) : [],
    shared: strs(e.shared),
  };
}
const readTimetable = (v) => (Array.isArray(v) ? v.filter((x) => x && typeof x.exam === 'string' && typeof x.day === 'string' && Number.isInteger(x.period)).map((x) => ({ exam: x.exam, day: x.day, period: x.period })) : null);

// ---- 6. exam rooms (고사실 배정): every student's room and seat in each exam of the timetable
// on screen, out of their own classroom, with as few proctors as the engine finds (in a
// worker, as the timetable; stopping ends it without a seating). The settings go in the
// project file with the exam's; a seating belongs to the week, timetable and settings it was
// made for and is stale once any changes.
const SEAT_SET = () => ({ mode: 'fixed', own_room: false, study: true, exam_staff: 2, study_staff: 1, rooms: '', columns: 6 });
const Y = {
  set: SEAT_SET(),
  result: null, // { meta: op_exam_rooms, key: seatKey() when it was made }
};
const XLSX = 'application/vnd.openxmlformats-officedocument.spreadsheetml.sheet';
// the seating's inputs (the columns of the seat charts are only how they are drawn)
const seatKey = () => (X.model && X.result ? JSON.stringify([X.model, X.result.timetable, { ...Y.set, columns: undefined }]) : '');
const seatStale = () => !!Y.result && Y.result.key !== seatKey();
const seatTouched = () => JSON.stringify(Y.set) !== JSON.stringify(SEAT_SET());
function seatOpts(extra) {
  const s = Y.set;
  const o = { timetable: { exams: X.result.timetable }, mode: s.mode, own_room: s.own_room, study: s.study, exam_staff: s.exam_staff, study_staff: s.study_staff, ...extra };
  if (s.rooms.trim()) o.rooms = s.rooms;
  return o;
}
function classrooms() { // the students' classrooms from five-digit 학번s, as the engine takes them
  const by = new Map();
  for (const st of X.model?.students || []) {
    const m = /^(\d)(\d\d)\d\d$/.exec(st.id);
    if (!m || +m[2] === 0) continue;
    const k = `${m[1]}-${+m[2]}`;
    by.set(k, (by.get(k) || 0) + 1);
  }
  return [...by].sort((a, b) => a[0].localeCompare(b[0], 'ko', { numeric: true })).map(([k, n]) => `${k} ${n}`);
}
function readSeatSet(v) { // the seating settings of a project file, each field checked
  const d = SEAT_SET();
  if (!v || typeof v !== 'object') return d;
  const int = (x, dflt) => (Number.isInteger(x) && x >= 0 && x <= 9 ? x : dflt);
  const flag = (x, dflt) => (typeof x === 'boolean' ? x : dflt);
  return {
    mode: v.mode === 'move' ? 'move' : 'fixed', own_room: flag(v.own_room, d.own_room), study: flag(v.study, d.study),
    exam_staff: int(v.exam_staff, d.exam_staff), study_staff: int(v.study_staff, d.study_staff), rooms: typeof v.rooms === 'string' ? v.rooms : '',
    columns: Number.isInteger(v.columns) && v.columns >= 1 && v.columns <= 12 ? v.columns : d.columns,
  };
}

function renderSeat() {
  const R = X.result, on = !!(S.project && X.model && R?.check && R.status !== 'searching');
  $('seat-card').hidden = !on;
  if (!on) return;
  const s = Y.set;
  setVal('sr-mode', s.mode);
  setVal('sr-exam-staff', s.exam_staff);
  setVal('sr-study-staff', s.study_staff);
  $('sr-study').checked = s.study;
  $('sr-own').checked = s.own_room;
  setVal('sr-rooms', s.rooms);
  setVal('sr-columns', s.columns);
  const rooms = classrooms();
  $('sr-rooms').placeholder = rooms.length ? rooms.slice(0, 5).join('\n') + (rooms.length > 5 ? `\n… (반 교실 ${rooms.length}곳)` : '') : '예: 2-1 30\n시청각실 60';
  const hard = R.check.report.hard;
  $('sr-solve').disabled = !!srWorker || hard > 0;
  const st = $('sr-set-status');
  if (hard) { st.textContent = '고사 시간표에 꼭 지킬 조건을 어긴 곳이 있어요. 시간표를 먼저 고쳐 주세요.'; st.className = 'status err'; }
  else if (!rooms.length && !s.rooms.trim()) { st.textContent = '학번(20305처럼 다섯 자리)에서 반을 알 수 없어 반 교실을 쓸 수 없어요. 고사실을 적어 주세요.'; st.className = 'status err'; }
  else { st.textContent = ''; st.className = 'status'; }
  renderSeatResult();
}
function renderSeatResult() {
  const Q = Y.result;
  if (!Q?.meta.result) { $('sr-result').hidden = true; return; }
  const meta = Q.meta, res = meta.result, rep = res.report, stale = seatStale(), lb = meta.lower_bound;
  $('sr-result').hidden = false;
  $('sr-headline').textContent = stale ? '설정이나 고사 시간표가 바뀌었어요. 고사실을 다시 배정해 주세요.'
    : !rep.ok ? `고사실 배치가 조건 ${fmt(rep.problems.length)}가지를 어겨요`
      : `감독 ${fmt(rep.cost)}회로 모두 앉혀요`;
  $('sr-words').textContent = stale ? '아래는 바뀌기 전의 배치예요.' : meta.words;
  const fixed = meta.mode === 'fixed';
  const seats = res.rooms.reduce((a, r) => a + r.seats, 0);
  const classes = new Set(X.model.students.map((x) => (/^(\d\d\d)\d\d$/.exec(x.id) || [])[1]).filter(Boolean)).size;
  const sat = res.periods.reduce((a, p) => a + p.exam_rooms, 0);
  const facts = [
    [`<b>${fixed ? '고사실 고정' : '교시마다 이동'}</b>`, true],
    [`고사실 <b>${fmt(res.rooms.length)}</b>곳, 좌석 ${fmt(seats)}개`, true],
    [`감독 <b>${fmt(rep.cost)}</b>회`, rep.cost === lb],
    [`어떻게 배치해도 감독 <b>${fmt(lb)}</b>회 이상`, true],
  ];
  if (meta.start != null && meta.start > rep.cost) facts.push([`처음 배치 ${fmt(meta.start)}회에서 <b>${fmt(meta.start - rep.cost)}</b>회 줄임`, true]);
  if (fixed && classes) facts.push([`한 반이 평균 <b>${(rep.spread / classes).toFixed(1)}</b>개 고사실로`, true]);
  if (!fixed && sat) facts.push([`한 과목이 평균 <b>${(rep.spread / X.result.timetable.length).toFixed(1)}</b>개 고사실에서`, true]);
  facts.push([`<b>${(meta.elapsed_ms / 1000).toFixed(1)}</b>초 걸림`, true]);
  $('sr-facts').replaceChildren(...facts.map(([h, good]) => { const li = el('li', { class: good ? 'good' : '' }); li.innerHTML = h; return li; }));
  $('sr-problems').replaceChildren(...rep.problems.slice(0, 100).map((x) => el('li', { class: 'bad', text: '지키지 못한 조건: ' + x })));
  const used = res.periods.filter((p) => p.rooms > 0 || p.bound > 0);
  const tr = (cells, cls) => el('tr', { class: cls || '' }, ...cells.map(([t, c]) => el('td', { class: c || '', text: t })));
  $('sr-periods').replaceChildren(
    el('thead', {}, el('tr', {}, ...['날', '교시', '시험 보는 학생', '자리에 있는 학생', '시험 고사실', '쓰는 고사실', '감독', '하한'].map((h, i) => el('th', { class: i > 1 ? 'n' : '', text: h })))),
    el('tbody', {}, ...used.map((p) => tr([[p.day], [`${p.period}교시`], [fmt(p.sitting), 'n'], [fmt(p.present), 'n'], [fmt(p.exam_rooms), 'n'], [fmt(p.rooms), 'n'], [fmt(p.staff), 'n'], [fmt(p.bound), 'n']], p.staff > p.bound ? 'over' : ''))));
  $('sr-rooms-t').replaceChildren(
    el('thead', {}, el('tr', {}, ...['고사실', '좌석', '앉는 학생 (한 주)', '감독'].map((h, i) => el('th', { class: i ? 'n' : '', text: h })))),
    el('tbody', {}, ...res.rooms.map((r) => tr([[r.name], [fmt(r.seats), 'n'], [fmt(r.students), 'n'], [fmt(r.staff), 'n']]))));
  $('sr-xlsx').disabled = stale; $('sr-json').disabled = stale; $('sr-proctor').disabled = stale; $('sr-seatmap').disabled = stale; $('sr-slips').disabled = stale;
}

let srWorker = null, srBest = null, srTick = null;
function srBusy(on) {
  $('sr-solve').disabled = on; $('sr-stop').hidden = !on; $('sr-progress').hidden = !on;
}
async function seatSolve() {
  const st = $('sr-status');
  st.className = 'status'; st.textContent = '';
  if (srWorker || !X.model || !X.result?.check) return;
  const seconds = +$('sr-seconds').value;
  const text = JSON.stringify(X.model), key = seatKey(), opts = seatOpts({ seconds });
  srBest = null;
  srBusy(true);
  const t0 = performance.now();
  const tick = () => {
    const s = (performance.now() - t0) / 1000;
    $('sr-bar').style.width = Math.min(100, (s / seconds) * 100) + '%';
    $('sr-progress-text').textContent = srBest ? `더 나은 배치를 찾는 중… 지금 감독 ${fmt(srBest.cost)}회 (${Math.floor(s)}초 / ${seconds}초)` : `배치를 찾는 중… (${Math.floor(s)}초 / ${seconds}초)`;
  };
  tick();
  srTick = setInterval(tick, 250);
  const finish = (meta) => {
    clearInterval(srTick); srTick = null; srWorker = null;
    srBusy(false);
    if (meta.error) { st.textContent = meta.error; st.className = 'status err'; renderSeat(); return; }
    if (!meta.result) {
      const why = meta.bound?.short?.length ? ` 이유: ${meta.bound.short.join(' / ')}` : '';
      st.textContent = (meta.words || '배치를 찾지 못했어요.') + why; st.className = 'status err';
      Y.result = null; renderSeat(); return;
    }
    Y.result = { meta, key };
    renderSeat();
    $('sr-result').scrollIntoView({ behavior: 'smooth', block: 'start' });
  };
  let w = null;
  try { w = new Worker(URL.createObjectURL(new Blob([WORKER], { type: 'text/javascript' }))); } catch { w = null; }
  if (!w) {
    await new Promise((r) => setTimeout(r, 50));
    try { finish((await call('exam_rooms', text, opts)).meta); } catch (e) { finish({ error: String(e.message || e) }); }
    return;
  }
  srWorker = w;
  w.onmessage = (e) => {
    const m = e.data;
    if (m.progress) { srBest = m.progress; return; }
    if (m.done) { w.terminate(); finish(m.done); return; }
    if (m.failed) { w.terminate(); finish({ error: '계산 중 문제가 생겼어요: ' + m.failed }); }
  };
  w.onerror = (e) => { w.terminate(); finish({ error: '계산을 시작하지 못했어요: ' + (e.message || e) }); };
  w.postMessage({ module: await getModule(), op: 'exam_rooms', project: text, opts });
}
function seatStop() {
  if (!srWorker) return;
  srWorker.terminate(); srWorker = null;
  clearInterval(srTick); srTick = null;
  srBusy(false);
  $('sr-status').textContent = srBest ? `멈췄어요. 찾던 배치(감독 ${fmt(srBest.cost)}회)는 끝까지 찾아야 받을 수 있어요. 찾는 시간을 줄여 다시 해 보세요.` : '멈췄어요.';
  renderSeat();
}
async function getSeatXlsx() {
  const gs = $('sr-get-status');
  try {
    if (seatStale()) throw new Error('설정이나 고사 시간표가 바뀌었어요. 고사실을 다시 배정한 뒤 받아 주세요.');
    const r = await call('exam_xlsx', JSON.stringify(X.model), { exams: X.result.timetable, title: X.model.title, notes: examNotes(), seating: Y.result.meta.result.seating });
    if (r.meta.error) throw new Error(r.meta.error);
    await save(r.meta.filename, r.data, XLSX);
    gs.textContent = `${r.meta.filename}${josa(r.meta.filename, '을', '를')} 받았어요.`; gs.className = 'status';
  } catch (e) { gs.textContent = String(e.message || e); gs.className = 'status err'; }
}
async function getSeatMap() { // the seat charts to print and post on each room's door
  const gs = $('sr-get-status');
  try {
    if (seatStale()) throw new Error('설정이나 고사 시간표가 바뀌었어요. 고사실을 다시 배정한 뒤 받아 주세요.');
    const opts = { exams: X.result.timetable, title: X.model.title, columns: Y.set.columns, seating: Y.result.meta.result.seating };
    const r = await call('exam_seatmap', JSON.stringify(X.model), opts);
    if (r.meta.error) throw new Error(r.meta.error);
    await save(r.meta.filename, r.data, 'text/html');
    const what = r.meta.mode === 'move' ? `교시·고사실마다 한 장, 모두 ${fmt(r.meta.charts)}장` : `고사실 ${fmt(r.meta.rooms)}곳에 한 장씩`;
    gs.textContent = `${r.meta.filename}${josa(r.meta.filename, '을', '를')} 받았어요(${what}). 브라우저로 열어 인쇄하면 A4 가로로 나와요.`;
    gs.className = 'status';
  } catch (e) { gs.textContent = String(e.message || e); gs.className = 'status err'; }
}
async function getSlips(seated) { // every student's exam week on a slip, to print and hand out in homeroom
  const gs = $(seated ? 'sr-get-status' : 'ex-get-status');
  try {
    if (seated && seatStale()) throw new Error('설정이나 고사 시간표가 바뀌었어요. 고사실을 다시 배정한 뒤 받아 주세요.');
    const opts = { exams: X.result.timetable, title: X.model.title };
    if (seated) opts.seating = Y.result.meta.result.seating;
    const r = await call('exam_slips', JSON.stringify(X.model), opts);
    if (r.meta.error) throw new Error(r.meta.error);
    await save(r.meta.filename, r.data, 'text/html');
    const left = r.meta.left ? ` 이번 주에 시험이 없는 학생 ${fmt(r.meta.left)}명은 뺐어요.` : '';
    gs.textContent = `${r.meta.filename}${josa(r.meta.filename, '을', '를')} 받았어요(학생 ${fmt(r.meta.students)}명, ${fmt(r.meta.classes)}개 반, ${fmt(r.meta.pages)}장). 브라우저로 열어 인쇄하면 A4 세로 한 장에 ${r.meta.per_page}명씩, 반마다 새 장에서 시작해요.${left}`;
    gs.className = 'status';
  } catch (e) { gs.textContent = String(e.message || e); gs.className = 'status err'; }
}
async function getSeatJson() {
  const gs = $('sr-get-status');
  if (seatStale()) { gs.textContent = '설정이나 고사 시간표가 바뀌었어요. 고사실을 다시 배정한 뒤 받아 주세요.'; gs.className = 'status err'; return; }
  const name = `${(X.model.title || '고사 시간표').replace(/[/\\:*?"<>|]/g, '_')} 고사실 배정.json`;
  await save(name, new TextEncoder().encode(JSON.stringify(Y.result.meta.result.seating, null, 1)), 'application/json');
  gs.textContent = `${name}${josa(name, '을', '를')} 받았어요.`; gs.className = 'status';
}

// ---- the example school: made-up students, made the way a school's sheet looks
function exampleCsv() {
  let seed = 20270301;
  const rnd = () => { seed = (seed * 1103515245 + 12345) >>> 0; return ((seed >>> 8) & 0xffff) / 65536; };
  const FAM = ['김', '이', '박', '최', '정', '강', '조', '윤', '장', '임', '한', '오', '서', '신', '권', '황', '안', '송', '류', '홍'];
  const SYL = ['민', '서', '지', '하', '도', '윤', '준', '우', '예', '은', '현', '수', '연', '유', '진', '호', '시', '아', '채', '원', '주', '건', '재', '다', '린', '율', '빈', '솔'];
  const COURSES = ['물리학', '화학', '생명과학', '지구과학', '경제', '정치와 법', '사회·문화', '세계사', '한국지리', '윤리와 사상', '기하', '확률과 통계', '미적분Ⅱ', '정보', '일본어', '중국어'];
  const science = [[0, 3], [1, 6], [2, 7], [3, 4], [10, 3], [11, 4], [12, 5], [13, 3], [14, 1], [15, 1], [6, 1], [4, 1]];
  const social = [[4, 4], [5, 3], [6, 7], [7, 4], [8, 4], [9, 4], [11, 5], [2, 2], [13, 2], [14, 3], [15, 3], [3, 1]];
  const pick = (w, taken) => {
    const free = w.filter(([c]) => !taken.has(c));
    let r = rnd() * free.reduce((a, [, x]) => a + x, 0);
    for (const [c, x] of free) if ((r -= x) < 0) return c;
    return free[free.length - 1][0];
  };
  const rows = [['학년', '반', '번호', '이름', ...COURSES]];
  for (let cls = 1; cls <= 8; cls++) {
    for (let no = 1; no <= 24; no++) {
      const name = FAM[Math.floor(rnd() * FAM.length)] + SYL[Math.floor(rnd() * SYL.length)] + SYL[Math.floor(rnd() * SYL.length)];
      const w = rnd() < 0.5 ? science : social;
      const taken = new Set();
      while (taken.size < 4) taken.add(pick(w, taken));
      rows.push(['2', String(cls), String(no), name, ...COURSES.map((_, c) => (taken.has(c) ? 'O' : ''))]);
    }
  }
  return rows.map((r) => r.join(',')).join('\r\n') + '\r\n';
}
async function example() {
  S.project = null; S.result = null; S.earlier = null;
  X.set = EXAM_SET(); X.model = null; X.result = null;
  const ok = await importBytes(new TextEncoder().encode(exampleCsv()), '예시 학교 수강신청', { rooms: 8, title: '예시 고등학교 2학년 선택과목 (지어낸 학생)' });
  if (!ok) return;
  $('file-status').textContent = '예시 학교(2학년 8개 반 192명이 16과목 중 4과목을 고름, 블록 4개, 블록마다 교실 8개)를 넣었어요. 이름은 지어낸 것이에요.';
  $('file-status').className = 'status';
}

// ---- wiring
function renderAll() { renderReg(); renderSettings(); renderRuleBoxes(); renderBound(); renderKeep(); renderResult(); renderExam(); examChanged(); }
async function importFile(f) {
  if (!f) return;
  if (f.size > 50 * 1024 * 1024) { $('reg-status').textContent = `${f.name}: 파일이 너무 커요 (50MB까지)`; $('reg-status').className = 'status err'; return; }
  await importBytes(new Uint8Array(await f.arrayBuffer()), f.name);
}
$('reg-file').addEventListener('change', async (e) => { await importFile(e.target.files[0]); e.target.value = ''; });
// a file dropped anywhere on the page: a project file (.json) opens, anything else is read as
// a registration (and the browser does not leave the page for it)
const drop = $('drop');
document.addEventListener('dragover', (e) => { e.preventDefault(); drop.classList.add('over'); });
document.addEventListener('dragleave', (e) => { if (!e.relatedTarget) drop.classList.remove('over'); });
document.addEventListener('drop', async (e) => {
  e.preventDefault();
  drop.classList.remove('over');
  const f = e.dataTransfer?.files?.[0];
  if (!f) return;
  if (/\.json$/i.test(f.name)) await openProject(await f.text(), f.name);
  else await importFile(f);
});
$('paste-open').addEventListener('click', () => { $('paste-box').hidden = !$('paste-box').hidden; });
$('paste-go').addEventListener('click', async () => {
  const t = $('paste').value;
  if (!t.trim()) return;
  if (await importBytes(new TextEncoder().encode(t), '붙여넣은 표')) $('paste-box').hidden = true;
});
$('title').addEventListener('change', (e) => { if (S.project) S.project.title = e.target.value.trim(); });
$('nblocks').addEventListener('change', (e) => setBlockCount(+e.target.value));
$('by-groups').addEventListener('click', blocksByGroups);
$('all-apply').addEventListener('click', () => {
  const lo = $('all-min').value.trim(), hi = $('all-max').value.trim();
  for (const c of S.project.courses) {
    if (lo !== '' && +lo >= 1) c.min = Math.floor(+lo);
    if (hi !== '') { if (+hi > 0) c.max = Math.floor(+hi); else delete c.max; }
    if (c.max != null && (c.min ?? 1) > c.max) c.max = c.min;
  }
  renderSettings(); changed();
});
$('apart').addEventListener('change', readApart);
$('labs').addEventListener('change', readLabs);
$('teachers').addEventListener('change', readTeachers);
$('strict').addEventListener('change', (e) => { S.project.allow_drop = !e.target.checked; changed(); });
$('solve').addEventListener('click', solve);
$('resolve').addEventListener('click', solve);
$('kept-switch').addEventListener('click', switchKept);
$('keep-forget').addEventListener('click', async () => { S.earlier = null; renderKeep(); if (S.result) await recheck(); else renderResult(); });
$('stop').addEventListener('click', stop);
$('wi-go').addEventListener('click', whatIf);
$('wi-stop').addEventListener('click', stopWhatIf);
$('unpin').addEventListener('click', () => { for (const c of S.project.courses) delete c.blocks; renderSettings(); renderResult(); changed(); });
$('find').addEventListener('input', () => {
  renderFind();
  const lit = litSections();
  for (const b of document.querySelectorAll('#plan-t .sec')) b.classList.toggle('lit', lit.has(+b.dataset.i));
});
$('get-xlsx').addEventListener('click', getXlsx);
$('get-project').addEventListener('click', () => getProject('get-status'));
$('get-wcnf').addEventListener('click', getWcnf);
$('example').addEventListener('click', example);
$('open').addEventListener('change', async (e) => {
  const f = e.target.files[0];
  if (f) await openProject(await f.text(), f.name);
  e.target.value = '';
});
// exam timetable
const exNum = (id, key, lo, hi, empty) => $(id).addEventListener('change', (e) => {
  const v = e.target.value.trim(), n = Math.floor(+v);
  X.set[key] = v === '' || !Number.isFinite(n) ? empty : Math.max(lo, Math.min(hi, n));
  for (const [k, f] of Object.entries(X.set.fixed)) { // fixed periods past the new week
    if (key === 'periods' && f.period > X.set.periods) f.period = 0;
    if (key === 'days' && X.set.days && f.day >= X.set.days) f.day = -1;
    if (f.day < 0 && f.period <= 0) delete X.set.fixed[k];
  }
  examChanged();
});
exNum('ex-days', 'days', 0, 31, 0);
exNum('ex-periods', 'periods', 1, 12, 3);
exNum('ex-max', 'max', 0, 12, 0);
exNum('ex-easy', 'easy', 0, 12, 2);
$('ex-title').addEventListener('change', (e) => { X.set.title = e.target.value.trim(); examChanged(); });
$('ex-start').addEventListener('change', (e) => { X.set.start = e.target.value; examChanged(); });
$('ex-common').addEventListener('change', (e) => { X.set.common = [...new Set(splitNames(e.target.value))]; examChanged(); });
$('ex-grade-file').addEventListener('change', async (e) => { await addGrade(e.target.files[0], false); e.target.value = ''; });
$('ex-roster-file').addEventListener('change', async (e) => { await addGrade(e.target.files[0], true); e.target.value = ''; });
$('ex-shared').addEventListener('change', (e) => { X.set.shared = [...new Set(splitNames(e.target.value))]; examChanged(); });
$('ex-solve').addEventListener('click', examSolve);
$('ex-resolve').addEventListener('click', examSolve);
$('ex-stop').addEventListener('click', examStop);
$('ex-unpin').addEventListener('click', () => { X.set.fixed = {}; examChanged(); });
$('ex-find').addEventListener('input', () => {
  renderExamFind();
  const lit = exLit();
  for (const b of document.querySelectorAll('#ex-grid .sec')) b.classList.toggle('lit', lit.has(b.dataset.exam));
});
$('ex-xlsx').addEventListener('click', getExamXlsx);
$('ex-proctor').addEventListener('click', () => getProctorXlsx(false));
$('ex-slips').addEventListener('click', () => getSlips(false));
$('ex-project').addEventListener('click', () => getProject('ex-get-status'));
// exam rooms
$('sr-mode').addEventListener('change', (e) => { Y.set.mode = e.target.value === 'move' ? 'move' : 'fixed'; renderSeat(); });
const srNum = (id, key, dflt) => $(id).addEventListener('change', (e) => {
  const v = e.target.value.trim(), n = Math.floor(+v);
  Y.set[key] = v === '' || !Number.isFinite(n) ? dflt : Math.max(0, Math.min(9, n));
  renderSeat();
});
srNum('sr-exam-staff', 'exam_staff', 2);
srNum('sr-study-staff', 'study_staff', 1);
$('sr-study').addEventListener('change', (e) => { Y.set.study = e.target.checked; renderSeat(); });
$('sr-own').addEventListener('change', (e) => { Y.set.own_room = e.target.checked; renderSeat(); });
$('sr-rooms').addEventListener('change', (e) => { Y.set.rooms = e.target.value; renderSeat(); });
$('sr-solve').addEventListener('click', seatSolve);
$('sr-stop').addEventListener('click', seatStop);
$('sr-xlsx').addEventListener('click', getSeatXlsx);
$('sr-proctor').addEventListener('click', () => getProctorXlsx(true));
$('sr-json').addEventListener('click', getSeatJson);
$('sr-seatmap').addEventListener('click', getSeatMap);
$('sr-slips').addEventListener('click', () => getSlips(true));
$('sr-columns').addEventListener('change', (e) => {
  const n = Math.round(+e.target.value);
  Y.set.columns = e.target.value === '' || !Number.isFinite(n) ? 6 : Math.max(1, Math.min(12, n));
  e.target.value = Y.set.columns;
  renderSeat();
});
renderAll();
window.__blockplan = { S, X, Y, projectText, xlsxPlan, exampleCsv, refresh, examDraft, examNotes, whatIf: () => W };
}
