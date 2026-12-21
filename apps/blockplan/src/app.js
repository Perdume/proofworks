{
// The WASM engine, gzip-compressed (base64, filled in by build.py). Solving runs in a Web
// Worker started for each search (so "stop" can end it at once and keep the best plan
// reported so far); reading the registration, the counts before solving, checking a plan
// and writing the workbook run on a copy here, they take milliseconds.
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
    const r = bpCall(ex, 'solve', new TextEncoder().encode(m.project), m.opts);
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
  result: null, // { plan, check (the report op_check / op_solve give), status, solved }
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
  S.project = old ? carry(old, normalize(r.project)) : normalize(r.project);
  S.result = null;
  st.textContent = old ? `${label}${josa(label, '을', '를')} 읽었어요. 블록, 과목별 반 인원과 블록, 규칙, 교사는 앞의 설정을 그대로 두었어요.` : `${label}${josa(label, '을', '를')} 읽었어요.`;
  renderAll();
  await refresh();
  return true;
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
  p.rules = (old.rules || []).map((r) => ({ ...r, courses: r.courses.filter((c) => ids.has(c)) })).filter((r) => r.courses.length >= 2);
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
  const notes = [
    `${what}, ${fmt(t.rows)}줄: ${g.layout_words} (머리글 ${g.header_row}번째 줄)`,
    `학생: ${g.id_columns.length ? `${ranges(g.id_columns)} 열로 학번` : ''}${g.name_column ? `${g.id_columns.length ? ', ' : ''}${g.name_column} 열이 이름` : ''}`,
    g.layout === 'marks' ? `과목: ${ranges(g.data_columns)} 열` : `과목 이름: ${ranges(g.data_columns)} 열`,
  ];
  const merged = g.courses.filter((c) => c.variants.length);
  if (merged.length) notes.push('다른 표기를 합친 과목: ' + merged.map((c) => `${c.name} (${c.variants.join(', ')})`).join('; '));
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
  $('teachers').value = S.project.teachers.map((t) => [t.id, t.courses.join(', '), t.max ?? ''].join('\t').replace(/\t$/, '')).join('\n');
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
function readTeachers() {
  const known = new Set(S.project.courses.map((c) => c.id));
  const list = [], bad = [], seen = new Set();
  for (const line of $('teachers').value.split(/\r?\n/)) {
    if (!line.trim()) continue;
    let parts = line.includes('\t') ? line.split('\t') : line.includes('|') ? line.split('|') : line.split(/:(.*)/s);
    parts = parts.map((x) => (x ?? '').trim());
    let [name, courses = '', max = ''] = parts;
    if (!line.includes('\t') && !line.includes('|')) { // 이름: 과목, 과목 (최대 3)
      const m = courses.match(/^(.*?)(?:\(\s*(?:최대\s*)?(\d+)\s*\))?\s*$/);
      courses = m[1]; max = m[2] || '';
    }
    const cs = splitNames(courses);
    const unknown = cs.filter((x) => !known.has(x));
    if (!name || !cs.length) { bad.push(`이름과 과목이 있어야 해요: ${line.trim()}`); continue; }
    if (unknown.length) { bad.push(`${name}: 없는 과목 ${unknown.join(', ')}`); continue; }
    if (seen.has(name)) { bad.push(`같은 이름이 두 번: ${name}`); continue; }
    seen.add(name);
    const t = { id: name, courses: [...new Set(cs)] };
    if (/^\d+$/.test(max) && +max > 0) t.max = +max;
    list.push(t);
  }
  S.project.teachers = list;
  const st = $('teachers-status');
  st.className = bad.length ? 'status err' : 'status';
  st.textContent = bad.length ? bad.join(' · ') + ' (이 줄은 빼고 짜요)' : list.length ? `교사 ${list.length}명` : '';
  changed();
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
  }
  renderSettings();
  changed();
}

// ---- before solving: counts and the reasons some choices must be left out
let refreshTimer = null;
function changed() { clearTimeout(refreshTimer); refreshTimer = setTimeout(refresh, 250); }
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
  $('solve').disabled = on; $('resolve').disabled = on;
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
  // than it (the engine drops a start plan that no longer fits the settings).
  const opts = S.result?.plan ? { seconds, start: S.result.plan } : { seconds };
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
    S.result = { plan: planOnly(meta.result.plan), check: meta.result, status: meta.status, solved: meta };
    renderResult();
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
  try { meta = (await call('check', JSON.stringify(S.project), R.plan)).meta; } catch (e) { meta = { error: String(e.message || e) }; }
  if (S.result !== R) return;
  if (meta.error) {
    S.result = null;
    renderResult();
    $('solve-status').textContent = `설정이 바뀌어 앞의 편성이 맞지 않아요. 다시 짜 주세요. (${meta.error})`;
    $('solve-status').className = 'status';
    return;
  }
  R.check = meta;
  if (R.status !== 'searching' && R.status !== 'stopped' && R.solved && JSON.stringify(R.solved.result?.report) !== JSON.stringify(meta.report)) R.status = 'changed';
  renderResult();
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
  return R.solved?.words || '';
}
let at = null; // student id -> course -> section index
function renderResult() {
  const R = S.result;
  if (!R || !R.check) { $('result').hidden = true; return; }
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
  menu.replaceChildren(...kids);
  menu.hidden = false;
  const r = btn.getBoundingClientRect(), host = menu.offsetParent || document.body;
  const hr = host.getBoundingClientRect();
  menu.style.left = Math.max(4, Math.min(r.left - hr.left, hr.width - Math.min(420, hr.width * 0.92) - 4)) + 'px';
  menu.style.top = (r.bottom - hr.top + 4) + 'px';
  menu.querySelector('button')?.focus();
}
document.addEventListener('click', (e) => { if (!menu.hidden && !menu.contains(e.target) && !e.target.closest('#plan-t')) closeMenu(); });
document.addEventListener('keydown', (e) => { if (e.key === 'Escape' && !menu.hidden) closeMenu(); });

// ---- files
function xlsxPlan() {
  const R = S.result, sv = R.solved;
  const notes = [];
  if (R.status === 'stopped') notes.push('찾는 도중 멈춘 때의 가장 좋은 편성');
  else if (R.status === 'changed') notes.push('짠 뒤 설정이 바뀌어 지금 설정으로 점검한 편성');
  else if (sv) {
    notes.push(sv.words);
    if (sv.lower_bound > 0) notes.push(`어떻게 짜도 적어도 ${sv.lower_bound}개 선택은 조정이 필요함 (증명됨)`);
  }
  return { ...R.plan, title: S.project.title || '', notes };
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
  return JSON.stringify(j, null, 1);
}
async function getProject() {
  await save(`${baseName()} 편성 파일.json`, new TextEncoder().encode(projectText()), 'application/json');
  $('get-status').textContent = '편성 파일을 받았어요. 다음에 "편성 파일 열기"로 이어서 쓰세요.';
  $('get-status').className = 'status';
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
  const { app, version, plan, ...project } = j;
  const r = (await call('bound', JSON.stringify(project))).meta;
  if (r.error) { fs.textContent = `${label}${josa(label, '을', '를')} 열 수 없어요: ${r.error}`; fs.className = 'status err'; return; }
  S.project = normalize(project);
  S.reg = null;
  S.result = plan && Array.isArray(plan.sections) ? { plan, status: 'loaded' } : null;
  $('reg-status').textContent = `편성 파일에서 학생 ${fmt(S.project.students.length)}명의 수강신청을 열었어요. 새 수강신청 파일을 넣으면 설정은 두고 학생만 바꿔요.`;
  $('reg-status').className = 'status';
  renderAll();
  await refresh();
  fs.textContent = `${label}${josa(label, '을', '를')} 열었어요.`; fs.className = 'status';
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
  S.project = null; S.result = null;
  const ok = await importBytes(new TextEncoder().encode(exampleCsv()), '예시 학교 수강신청', { rooms: 8, title: '예시 고등학교 2학년 선택과목 (지어낸 학생)' });
  if (!ok) return;
  $('file-status').textContent = '예시 학교(2학년 8개 반 192명이 16과목 중 4과목을 고름, 블록 4개, 블록마다 교실 8개)를 넣었어요. 이름은 지어낸 것이에요.';
  $('file-status').className = 'status';
}

// ---- wiring
function renderAll() { renderReg(); renderSettings(); renderRuleBoxes(); renderBound(); renderResult(); }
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
$('teachers').addEventListener('change', readTeachers);
$('strict').addEventListener('change', (e) => { S.project.allow_drop = !e.target.checked; changed(); });
$('solve').addEventListener('click', solve);
$('resolve').addEventListener('click', solve);
$('stop').addEventListener('click', stop);
$('unpin').addEventListener('click', () => { for (const c of S.project.courses) delete c.blocks; renderSettings(); renderResult(); changed(); });
$('find').addEventListener('input', () => {
  renderFind();
  const lit = litSections();
  for (const b of document.querySelectorAll('#plan-t .sec')) b.classList.toggle('lit', lit.has(+b.dataset.i));
});
$('get-xlsx').addEventListener('click', getXlsx);
$('get-project').addEventListener('click', getProject);
$('get-wcnf').addEventListener('click', getWcnf);
$('example').addEventListener('click', example);
$('open').addEventListener('change', async (e) => {
  const f = e.target.files[0];
  if (f) await openProject(await f.text(), f.name);
  e.target.value = '';
});
renderAll();
window.__blockplan = { S, projectText, xlsxPlan, exampleCsv, refresh };
}
