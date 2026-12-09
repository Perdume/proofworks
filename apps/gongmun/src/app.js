// 공문서 점검기 (gongmunapp) web app. The engine is the gongmunapp WebAssembly
// module (Rust crates gongmunapp and gongmun), run in a Web Worker so long
// documents do not freeze the page. Nothing leaves the browser: no network
// code exists in this file.
'use strict';
(function () {
  const $ = (id) => document.getElementById(id);
  const enc = new TextEncoder();
  const dec = new TextDecoder();

  // ---------------------------------------------------------------- engine
  function wasmBytes() {
    const s = atob(GONGMUN_WASM_B64);
    const b = new Uint8Array(s.length);
    for (let i = 0; i < s.length; i++) b[i] = s.charCodeAt(i);
    return b;
  }

  const engine = (() => {
    let worker = null;
    let direct = null;
    let seq = 0;
    const pending = new Map();
    const ready = (async () => {
      const bytes = wasmBytes();
      try {
        const src = document.getElementById('glue').textContent +
          '\nlet call;self.onmessage=async(e)=>{const m=e.data;if(m.wasm){try{const r=await WebAssembly.instantiate(m.wasm,{});call=gongmunGlue(r.instance);self.postMessage({ready:true});}catch(err){self.postMessage({ready:false,error:String(err)});}return;}' +
          'try{const r=call(m.op,m.bytes,m.opts);self.postMessage({id:m.id,meta:r.meta,data:r.data},[r.data.buffer]);}catch(err){self.postMessage({id:m.id,error:String(err)});}};';
        const url = URL.createObjectURL(new Blob([src], { type: 'text/javascript' }));
        const w = new Worker(url);
        await new Promise((resolve, reject) => {
          const t = setTimeout(() => reject(new Error('worker timeout')), 4000);
          w.onmessage = (e) => { clearTimeout(t); e.data.ready ? resolve() : reject(new Error(e.data.error)); };
          w.onerror = (e) => { clearTimeout(t); reject(e); };
          w.postMessage({ wasm: bytes.slice().buffer });
        });
        w.onmessage = (e) => {
          const p = pending.get(e.data.id);
          if (!p) return;
          pending.delete(e.data.id);
          e.data.error ? p.reject(new Error(e.data.error)) : p.resolve({ meta: e.data.meta, data: e.data.data });
        };
        worker = w;
      } catch (err) {
        // the page runs the engine itself where workers are not allowed
        const r = await WebAssembly.instantiate(bytes, {});
        direct = gongmunGlue(r.instance);
      }
    })();
    return {
      ready,
      get mode() { return worker ? 'worker' : direct ? 'page' : 'starting'; },
      async call(op, bytes, opts) {
        await ready;
        if (direct) return direct(op, bytes, opts);
        const id = ++seq;
        return new Promise((resolve, reject) => {
          pending.set(id, { resolve, reject });
          worker.postMessage({ id, op, bytes, opts });
        });
      },
    };
  })();

  // ---------------------------------------------------------------- state
  const S = {
    text: '',          // the text the findings refer to
    findings: [],      // from the engine, with .line added
    groups: [],
    base: null,        // the text before the first fix, for the comparison
    history: [],       // texts before each fix, for 되돌리기
    newDoc: false,     // the next input replaces the whole document
  };
  const LEVEL = { error: '고칠 것', advice: '권고' };

  function debounce(f, ms) {
    let t = 0;
    return (...a) => { clearTimeout(t); t = setTimeout(() => f(...a), ms); };
  }
  function show(id, on) { $(id).hidden = !on; }
  function setStatus(id, text, cls) { const el = $(id); el.textContent = text; el.className = 'status' + (cls ? ' ' + cls : ''); }
  function opts() {
    return { colon_both: $('colon').checked, petition: $('petition').checked, require_end: !$('fragment').checked };
  }
  function el(tag, cls, text) {
    const e = document.createElement(tag);
    if (cls) e.className = cls;
    if (text !== undefined) e.textContent = text;
    return e;
  }

  // The sample is a draft with the usual slips (dates, weekday, times, colons,
  // honorific, spacing, amount, item order, 붙임 and the missing 끝).
  const SAMPLE = [
    '수신  각 학교장',
    '제목  2027학년도 교원 역량 강화 워크샵 개최 안내',
    '',
    '1. 관련: 교육부 교원정책과-1234(2026.11.3.)',
    '2. 2027학년도 교원 역량 강화 워크샵을 다음과 같이 개최하오니 교장선생님께서는 소속 교원이 참석할수 있도록 협조 바랍니다.',
    '  가. 일시 : 2027.1.13(목) 오후 2시 ~ 오후 5시 30분',
    '  나. 장소 : 경기도교육청 7층 회의실',
    '  다. 대상 : 교사,교감 등',
    '  마. 참가비 : 1인당 30,000원',
    '붙임 1. 연수 계획 1부',
    '',
  ].join('\n');

  // ---------------------------------------------------------------- check
  let checkSeq = 0;
  async function analyze() {
    const my = ++checkSeq;
    const text = $('src').value;
    if (!text.trim()) {
      S.text = text;
      S.findings = [];
      show('step-review', false);
      show('step-result', false);
      return;
    }
    const r = await engine.call('check', enc.encode(text), opts());
    if (my !== checkSeq) return;
    if (r.meta.error) {
      $('summary').textContent = r.meta.message;
      show('step-review', true);
      return;
    }
    S.text = text;
    const starts = [0];
    for (let i = 0; i < text.length; i++) if (text.charCodeAt(i) === 10) starts.push(i + 1);
    const lineOf = (p) => {
      let lo = 0, hi = starts.length - 1;
      while (lo < hi) { const m = (lo + hi + 1) >> 1; if (starts[m] <= p) lo = m; else hi = m - 1; }
      return lo + 1;
    };
    S.findings = r.meta.findings.map((f, i) => Object.assign(f, { i, line: lineOf(f.u16_start) }));
    S.groups = r.meta.groups;
    render(r.meta);
    await renderResult();
  }

  function render(meta) {
    show('step-review', true);
    show('step-result', true);
    const sum = $('summary');
    sum.textContent = '';
    const manual = meta.count - meta.fixable;
    if (meta.count === 0) {
      sum.textContent = S.base !== null ? '남은 문제가 없어요. 아래에서 고친 글을 복사하세요.'
        : '고칠 곳을 찾지 못했어요.' + ($('fragment').checked ? '' : ' 편람 표기에 맞게 쓴 공문이에요.');
    } else {
      sum.append('문제 ');
      sum.append(el('b', null, meta.count + '건'));
      sum.append('을 찾았어요. ');
      if (meta.fixable) sum.append('바로 고칠 수 있는 것 ' + meta.fixable + '건' + (manual ? ', ' : '.'));
      if (manual) sum.append('읽어 보고 판단할 것 ' + manual + '건.');
      if (!meta.fixable) sum.append(' 바로 고칠 수 있는 것은 모두 고쳤어요.');
    }
    const fa = $('fixall');
    fa.disabled = meta.fixable === 0;
    fa.textContent = meta.fixable ? '전부 고치기 (' + meta.fixable + '건)' : '전부 고치기';
    $('undo').disabled = S.history.length === 0;
    $('reset').disabled = S.base === null;
    renderPreview();
    renderGroups();
  }

  function vis(s) {
    // spaces you cannot see, shown as signs
    return s.replace(/ /g, '␣').replace(/\t/g, '⇥').replace(/　/g, '□').replace(/\r?\n/g, '↵');
  }
  function tip(f) {
    return f.title + ' · ' + LEVEL[f.level] + '\n' + f.message + (f.fix !== null ? '\n고칠 말: ‘' + vis(f.fix) + '’' : '\n직접 판단해 고쳐 주세요.');
  }

  function renderPreview() {
    const pv = $('preview');
    const t = S.text;
    const frag = document.createDocumentFragment();
    let pos = 0;
    for (const f of S.findings) {
      // overlapping findings share the first one's underline; all are listed
      if (f.u16_start < pos) continue;
      if (f.u16_start > pos) frag.append(t.slice(pos, f.u16_start));
      const m = el('mark', 'lv-' + f.level);
      m.dataset.i = f.i;
      m.tabIndex = 0;
      m.title = tip(f);
      if (f.u16_start === f.u16_end) {
        m.classList.add('gap');
        m.textContent = '‸';
        m.setAttribute('aria-label', f.title + ': 여기에 넣을 것이 있어요');
      } else {
        m.textContent = t.slice(f.u16_start, f.u16_end);
      }
      frag.append(m);
      pos = f.u16_end;
    }
    if (pos < t.length) frag.append(t.slice(pos));
    pv.textContent = '';
    pv.append(frag);
  }

  function context(f) {
    // a few characters around the finding, on its line
    const t = S.text;
    let a = f.u16_start, b = f.u16_end;
    let n = 0;
    while (a > 0 && t[a - 1] !== '\n' && n < 8) { a--; n++; }
    n = 0;
    while (b < t.length && t[b] !== '\n' && t[b] !== '\r' && n < 8) { b++; n++; }
    return [t.slice(a, f.u16_start), t.slice(f.u16_end, b)];
  }

  function renderGroups() {
    const box = $('groups');
    box.textContent = '';
    for (const g of S.groups) {
      const sec = el('section', 'group lv-' + g.level);
      sec.dataset.rule = g.rule;
      const h = el('header');
      h.append(el('span', 'badge lv-' + g.level, LEVEL[g.level]), el('b', null, g.title), el('span', 'n', g.count + '건'));
      if (g.fixable) {
        const b = el('button', 'fixgroup', '이 종류 모두 고치기 (' + g.fixable + '건)');
        b.type = 'button';
        b.dataset.rule = g.rule;
        h.append(b);
      }
      sec.append(h);
      const ul = el('ul');
      for (const f of S.findings) {
        if (f.rule !== g.rule) continue;
        const li = el('li', 'item');
        li.id = 'item-' + f.i;
        li.dataset.i = f.i;
        const body = el('div');
        const what = el('div', 'what');
        what.append(el('span', 'line', f.line + '번째 줄'));
        const [before, after] = context(f);
        if (f.text === '') {
          what.append(before, el('span', 'from', '‸'), after);
          if (f.fix !== null) what.append(' → ', el('span', 'to', '‘' + vis(f.fix) + '’ 넣기'));
        } else {
          what.append(el('span', 'from', '‘' + vis(f.text) + '’'));
          if (f.fix !== null) what.append(' → ', el('span', 'to', f.fix === '' ? '지우기' : '‘' + vis(f.fix) + '’'));
        }
        body.append(what, el('div', 'why', f.message), el('div', 'src', '근거: ' + f.source));
        li.append(body);
        if (f.fix !== null) {
          const b = el('button', 'fixone', '고치기');
          b.type = 'button';
          b.dataset.i = f.i;
          li.append(b);
        } else {
          li.append(el('span', 'manual', '직접 판단'));
        }
        ul.append(li);
      }
      sec.append(ul);
      box.append(sec);
    }
  }

  function focusItem(i) {
    const li = $('item-' + i);
    if (!li) return;
    li.scrollIntoView({ block: 'nearest' });
    li.classList.add('flash');
    setTimeout(() => li.classList.remove('flash'), 1200);
  }
  function focusMark(i) {
    const m = $('preview').querySelector('mark[data-i="' + i + '"]');
    if (!m) return;
    m.scrollIntoView({ block: 'nearest' });
    m.classList.add('flash');
    setTimeout(() => m.classList.remove('flash'), 1200);
  }

  // ---------------------------------------------------------------- fix
  function commit(next, msg) {
    if (next === S.text) { setStatus('fix-status', '바뀐 것이 없어요.', 'warn'); return analyze(); }
    if (S.base === null) S.base = S.text;
    S.history.push(S.text);
    $('src').value = next;
    setStatus('fix-status', msg, 'ok');
    return analyze();
  }

  async function fixOne(i) {
    const f = S.findings[i];
    if (!f || f.fix === null) return;
    const r = await engine.call('apply', enc.encode(S.text), Object.assign(opts(), { pick: [[f.start, f.end, f.rule]] }));
    if (r.meta.error || !r.meta.applied) { setStatus('fix-status', '글이 바뀌어 다시 점검했어요.', 'warn'); return analyze(); }
    return commit(dec.decode(r.data), '‘' + f.title + '’ 1건을 고쳤어요.');
  }

  async function fixRules(rules, label) {
    const r = await engine.call('fix', enc.encode(S.text), Object.assign(opts(), { rules }));
    if (r.meta.error) { setStatus('fix-status', r.meta.message, 'warn'); return; }
    return commit(dec.decode(r.data), label + (r.meta.left ? ' 직접 판단할 것 ' + r.meta.left + '건이 남았어요.' : ''));
  }

  function undo() {
    if (!S.history.length) return;
    $('src').value = S.history.pop();
    if (!S.history.length) S.base = null;
    setStatus('fix-status', '하나 되돌렸어요.', 'ok');
    analyze();
  }
  function resetAll() {
    if (S.base === null) return;
    $('src').value = S.base;
    S.base = null;
    S.history = [];
    setStatus('fix-status', '처음 글로 되돌렸어요.', 'ok');
    analyze();
  }

  // ---------------------------------------------------------------- result
  let diffSeq = 0;
  async function renderResult() {
    const my = ++diffSeq;
    const box = $('diff');
    if (S.base === null || S.base === S.text) {
      $('result-summary').textContent = '아직 고친 곳이 없어요. 위에서 고치기를 누르면 처음 글과 비교해 보여 줘요.';
      box.hidden = true;
      return;
    }
    const r = await engine.call('diff', enc.encode(S.base), { after: S.text });
    if (my !== diffSeq || r.meta.error) return;
    const frag = document.createDocumentFragment();
    for (const [k, t] of r.meta.segments) {
      if (k === '=') frag.append(t);
      else frag.append(el(k === '-' ? 'del' : 'ins', null, t));
    }
    box.textContent = '';
    box.append(frag);
    box.hidden = false;
    $('result-summary').textContent = '처음 글과 비교해 ' + r.meta.changes + '곳이 바뀌었어요.';
  }

  // ---------------------------------------------------------------- output
  // The Claude artifact viewer blocks <a download>; its downloads capability
  // saves instead. Elsewhere window.claude does not exist and the link works.
  const downloadsP = window.claude && typeof window.claude.use === 'function'
    ? Promise.resolve(window.claude.use('downloads')).catch(() => null)
    : Promise.resolve(null);

  async function saveFile(filename, bytes, mime, statusId) {
    // a viewer that never answers resolves null only after a minute: do not wait
    const dl = await Promise.race([downloadsP, new Promise((r) => setTimeout(() => r(null), 1500))]);
    if (dl && typeof dl.save === 'function') {
      try {
        await dl.save({ filename, data: new Blob([bytes], { type: mime }) });
        return true;
      } catch (e) {
        const code = e && e.code;
        setStatus(statusId, code === 'declined' ? '저장을 취소했어요.'
          : code === 'rate_limited' ? '저장 창이 이미 열려 있어요. 잠시 뒤 다시 눌러 주세요.'
          : '이 화면에서는 파일로 저장할 수 없어요. 복사하기를 써 주세요.', 'warn');
        return false;
      }
    }
    const url = URL.createObjectURL(new Blob([bytes], { type: mime }));
    const a = document.createElement('a');
    a.href = url;
    a.download = filename;
    document.body.append(a);
    a.click();
    a.remove();
    setTimeout(() => URL.revokeObjectURL(url), 10000);
    return true;
  }

  async function copy(text, statusId, msg) {
    try {
      await navigator.clipboard.writeText(text);
    } catch (e) {
      const t = document.createElement('textarea');
      t.value = text;
      document.body.append(t);
      t.select();
      document.execCommand('copy');
      t.remove();
    }
    setStatus(statusId, msg || '복사했어요.', 'ok');
  }

  // ---------------------------------------------------------------- tools
  let amtSeq = 0;
  async function amount() {
    const my = ++amtSeq;
    const v = $('amt').value;
    const r = await engine.call('amount', enc.encode(v), {});
    if (my !== amtSeq) return;
    if (r.meta.empty) { show('amt-result', false); show('amt-error', false); return; }
    if (r.meta.error) {
      show('amt-result', false);
      $('amt-error').textContent = r.meta.message + ' 예: 113560, 113,560원, 일십일만삼천오백육십, 1억 2,500만';
      show('amt-error', true);
      return;
    }
    show('amt-error', false);
    show('amt-result', true);
    $('amt-text').textContent = r.meta.text;
    $('amt-digits').textContent = r.meta.digits + '원';
    $('amt-hangul').textContent = '금' + r.meta.hangul + '원';
    setStatus('amt-status', '');
  }

  let dtSeq = 0;
  async function datetime() {
    const my = ++dtSeq;
    const v = $('dt-in').value;
    const r = await engine.call('datetime', enc.encode(v), { weekday: $('dt-weekday').checked });
    if (my !== dtSeq) return;
    $('dt-out').value = r.meta.error ? '' : dec.decode(r.data);
    const ul = $('dt-notes');
    ul.textContent = '';
    if (r.meta.error) return;
    for (const f of r.meta.findings) {
      if (f.fix !== null) {
        ul.append(el('li', null, '‘' + f.text + '’ → ‘' + f.fix + '’ (' + f.title + ')'));
      } else {
        ul.append(el('li', 'warn', '‘' + f.text + '’: ' + f.message));
      }
    }
    if (r.meta.weekdays) ul.append(el('li', null, '요일 ' + r.meta.weekdays + '개를 붙였어요.'));
    setStatus('dt-status', '');
  }

  async function rulesTable() {
    const r = await engine.call('rules', new Uint8Array(0), {});
    const tb = $('rules');
    tb.textContent = '';
    for (const x of r.meta.rules) {
      const tr = el('tr');
      const lv = el('td');
      lv.append(el('span', 'badge lv-' + x.level, LEVEL[x.level]));
      tr.append(el('td', null, x.title), lv, el('td', null, x.source));
      tb.append(tr);
    }
    $('edition').textContent = '근거: ' + r.meta.edition + ', ' + r.meta.guide + '. 쪽수는 이 판 기준이에요.';
  }

  function selectTab(id) {
    for (const t of document.querySelectorAll('[role=tab]')) {
      const on = t.id === id;
      t.setAttribute('aria-selected', String(on));
      t.tabIndex = on ? 0 : -1;
      $(t.getAttribute('aria-controls')).hidden = !on;
    }
  }

  // ---------------------------------------------------------------- wiring
  const onType = debounce(() => analyze(), 200);
  $('src').addEventListener('paste', (e) => {
    const t = e.target;
    S.newDoc = t.value === '' || (t.selectionStart === 0 && t.selectionEnd === t.value.length);
  });
  $('src').addEventListener('input', () => {
    if (S.newDoc || $('src').value === '') { S.base = null; S.history = []; S.newDoc = false; setStatus('fix-status', ''); }
    onType();
  });
  for (const id of ['colon', 'petition', 'fragment']) $(id).addEventListener('change', () => analyze());
  $('sample').onclick = () => {
    $('src').value = SAMPLE;
    S.base = null;
    S.history = [];
    setStatus('fix-status', '');
    analyze();
  };
  $('clear').onclick = () => {
    $('src').value = '';
    S.base = null;
    S.history = [];
    setStatus('fix-status', '');
    analyze();
    $('src').focus();
  };
  $('fixall').onclick = () => fixRules([], '고칠 수 있는 것을 모두 고쳤어요.');
  $('undo').onclick = undo;
  $('reset').onclick = resetAll;
  $('groups').addEventListener('click', (e) => {
    const one = e.target.closest('button.fixone');
    if (one) return fixOne(+one.dataset.i);
    const grp = e.target.closest('button.fixgroup');
    if (grp) {
      const g = S.groups.find((x) => x.rule === grp.dataset.rule);
      return fixRules([grp.dataset.rule], '‘' + (g ? g.title : grp.dataset.rule) + '’을(를) 모두 고쳤어요.');
    }
    const li = e.target.closest('li.item');
    if (li) focusMark(+li.dataset.i);
  });
  $('preview').addEventListener('click', (e) => { const m = e.target.closest('mark'); if (m) focusItem(+m.dataset.i); });
  $('preview').addEventListener('keydown', (e) => {
    const m = e.target.closest && e.target.closest('mark');
    if (m && (e.key === 'Enter' || e.key === ' ')) { e.preventDefault(); focusItem(+m.dataset.i); }
  });
  $('copy').onclick = () => copy($('src').value, 'copy-status', '복사했어요. 한글 프로그램에 붙여 넣으세요.');
  $('download').onclick = async () => {
    const body = enc.encode($('src').value);
    const bytes = new Uint8Array(body.length + 3);
    bytes.set([0xef, 0xbb, 0xbf]);
    bytes.set(body, 3);
    if (await saveFile('고친공문.txt', bytes, 'text/plain', 'copy-status')) setStatus('copy-status', '파일로 저장했어요.', 'ok');
  };
  $('amt').addEventListener('input', debounce(amount, 120));
  $('amt-copy').onclick = () => copy($('amt-text').textContent, 'amt-status');
  $('dt-in').addEventListener('input', debounce(datetime, 150));
  $('dt-weekday').addEventListener('change', datetime);
  $('dt-copy').onclick = () => copy($('dt-out').value, 'dt-status');
  for (const t of document.querySelectorAll('[role=tab]')) {
    t.addEventListener('click', () => selectTab(t.id));
    t.addEventListener('keydown', (e) => {
      if (e.key !== 'ArrowRight' && e.key !== 'ArrowLeft') return;
      const tabs = [...document.querySelectorAll('[role=tab]')];
      const k = (tabs.indexOf(t) + (e.key === 'ArrowRight' ? 1 : tabs.length - 1)) % tabs.length;
      selectTab(tabs[k].id);
      tabs[k].focus();
    });
  }

  engine.ready.then(rulesTable).catch((err) => {
    $('summary').textContent = '이 브라우저에서 점검 엔진을 시작하지 못했어요: ' + err;
    show('step-review', true);
  });
  // a test hook: the engine call the page uses
  window.gongmun = { engine, state: S };
})();
