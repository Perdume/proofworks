// 개인정보 가리개 (kmask) web app. The engine is the kmask WebAssembly module
// (Rust crates kpii + kmask), run in a Web Worker so long files do not freeze
// the page. Nothing leaves the browser: no network code exists in this file.
'use strict';
(function () {
  const $ = (id) => document.getElementById(id);
  const enc = new TextEncoder();
  const dec = new TextDecoder();
  const PREVIEW_BYTES = 300000;
  const YEAR = new Date().getFullYear();

  // ---------------------------------------------------------------- engine
  function wasmBytes() {
    const s = atob(KMASK_WASM_B64);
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
          '\nlet call;self.onmessage=async(e)=>{const m=e.data;if(m.wasm){try{const r=await WebAssembly.instantiate(m.wasm,{});call=kmaskGlue(r.instance);self.postMessage({ready:true});}catch(err){self.postMessage({ready:false,error:String(err)});}return;}' +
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
        direct = kmaskGlue(r.instance);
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
    raw: null,                // file bytes as dropped (any encoding)
    bytes: new Uint8Array(0), // UTF-8 text the findings refer to
    name: null,               // file name, null for pasted text
    bom: false,
    converted: false,         // read from CP949
    table: false,
    meta: null,
    items: [],                // {s, e, kind, conf, reason, detail, on}
    kindOn: {},
    style: 'token',
    masked: null,
    tableText: null,
    tableFrom: null,          // 'mask' | 'file'
    restored: null,
  };
  const DEFAULT_OFF = new Set(['bizno']);
  const ORDER = ['name', 'rrn', 'frn', 'phone', 'email', 'address', 'account', 'card', 'passport', 'license', 'plate', 'ip', 'bizno'];

  function debounce(f, ms) {
    let t = 0;
    return (...a) => { clearTimeout(t); t = setTimeout(() => f(...a), ms); };
  }
  function show(id, on) { $(id).hidden = !on; }
  function setStatus(id, text, cls) { const el = $(id); el.textContent = text; el.className = 'status' + (cls ? ' ' + cls : ''); }

  // ---------------------------------------------------------------- input
  async function loadFile(file) {
    // the engine detects the encoding (UTF-8, CP949, UTF-16) and returns UTF-8
    S.raw = new Uint8Array(await file.arrayBuffer());
    S.name = file.name;
    $('src').hidden = true;
    show('filebox', true);
    $('fname').textContent = file.name;
    $('fsize').textContent = '(' + sizeText(file.size) + ')';
    $('fnote').textContent = '';
    const lower = file.name.toLowerCase();
    await analyze(lower.endsWith('.csv') || lower.endsWith('.tsv') ? true : null);
  }

  function sizeText(n) {
    if (n < 1024) return n + ' B';
    if (n < 1048576) return (n / 1024).toFixed(1) + ' KB';
    return (n / 1048576).toFixed(1) + ' MB';
  }

  function clearFile() {
    S.name = null;
    S.raw = null;
    S.bytes = new Uint8Array(0);
    $('src').hidden = false;
    $('src').value = '';
    show('filebox', false);
    $('file').value = '';
    analyze(null);
    $('src').focus();
  }

  const SAMPLE = '[상담 기록 2026-12-08]\n고객 홍길동님(주민번호 900101-1234568)이 환불을 요청하셨습니다.\n연락처 010-2345-6789, 이메일 gildong.hong@example.com\n배송지: 서울특별시 강남구 테헤란로 152, 101동 1001호\n환불 계좌: 국민은행 123456-78-901234 (예금주 홍길동)\n주문번호 2026120812345678, 상품 바코드 8801234567893은 개인정보가 아니에요.\n담당: 김민수 과장 (02-123-4567)\n';

  // ---------------------------------------------------------------- scan
  let scanSeq = 0;
  async function analyze(tableFlag) {
    const my = ++scanSeq;
    const input = S.name ? S.raw : enc.encode($('src').value);
    if (input.length === 0) {
      S.bytes = input;
      show('step-review', false);
      show('step-mask', false);
      S.items = [];
      return;
    }
    const opts = { min: 'low', year: YEAR };
    if (tableFlag !== null && tableFlag !== undefined) opts.table = tableFlag;
    const r = await engine.call('scan', input, opts);
    if (my !== scanSeq) return;
    if (r.meta.error) {
      $('summary').textContent = r.meta.message;
      show('step-review', true);
      return;
    }
    S.bytes = r.data;
    S.bom = r.meta.bom;
    S.converted = r.meta.encoding !== 'utf-8' && r.meta.encoding !== 'ascii';
    if (S.name) {
      const names = { cp949: '옛 한글 형식(CP949)', 'utf-16le': 'UTF-16', 'utf-16be': 'UTF-16', mixed: 'UTF-8과 옛 한글이 섞인 형식' };
      $('fnote').textContent = S.converted
        ? names[r.meta.encoding] + '으로 저장된 파일이라 바꿔 읽었어요. 결과는 엑셀에서 열리는 UTF-8로 저장해요.' + (r.meta.errors ? ' 읽지 못한 글자 ' + r.meta.errors + '개는 \uFFFD로 바뀌었어요.' : '')
        : '';
    }
    S.meta = r.meta;
    S.table = r.meta.table;
    const prev = new Map(S.items.map((x) => [x.s + ':' + x.e + ':' + x.kind, x.on]));
    S.items = r.meta.findings.map(([s, e, kind, conf, reason, detail]) => {
      const key = s + ':' + e + ':' + kind;
      return { s, e, kind, conf, reason, detail, on: prev.has(key) ? prev.get(key) : conf !== 'low' };
    });
    for (const k of ORDER) if (!(k in S.kindOn)) S.kindOn[k] = !DEFAULT_OFF.has(k);
    renderReview();
    await remask();
  }

  function active(x) { return x.on && S.kindOn[x.kind]; }

  function renderReview() {
    show('step-review', true);
    show('step-mask', true);
    const items = S.items;
    const labels = S.meta.labels;
    const counts = {};
    for (const x of items) counts[x.kind] = (counts[x.kind] || 0) + 1;
    const on = items.filter(active).length;
    const low = items.filter((x) => x.conf === 'low').length;
    const sum = $('summary');
    sum.textContent = '';
    if (items.length === 0) {
      sum.textContent = '개인정보를 찾지 못했어요. 이름은 \'성명:\', \'님\', \'과장\' 같은 표시가 있거나 표의 이름 열일 때 찾아요.';
    } else {
      sum.append('개인정보 ');
      const b = document.createElement('b');
      b.textContent = on + '건';
      sum.append(b, '을 가려요.');
      if (low) sum.append(' 확인이 필요한 ' + low + '건은 점선으로 표시했어요.');
      if (S.table) {
        const cols = (S.meta.columns || []).map((k, i) => (k ? S.meta.header[i] : null)).filter(Boolean);
        sum.append(' 표로 읽었어요' + (cols.length ? ' (개인정보 열: ' + cols.join(', ') + ')' : '') + '.');
      }
    }
    const chips = $('chips');
    chips.textContent = '';
    for (const k of ORDER) {
      if (!counts[k]) continue;
      const c = document.createElement('button');
      c.type = 'button';
      c.className = 'chip k-' + k;
      c.setAttribute('aria-pressed', String(S.kindOn[k]));
      c.innerHTML = '';
      c.append(labels[k] + ' ');
      const n = document.createElement('span');
      n.className = 'n';
      n.textContent = counts[k];
      c.append(n);
      c.title = S.kindOn[k] ? '누르면 이 종류를 가리지 않아요' : '누르면 이 종류도 가려요';
      c.onclick = () => { S.kindOn[k] = !S.kindOn[k]; renderReview(); remask(); };
      chips.append(c);
    }
    renderPreview();
  }

  function renderPreview() {
    const pv = $('preview');
    const b = S.bytes;
    const limit = Math.min(b.length, PREVIEW_BYTES);
    const frag = document.createDocumentFragment();
    let pos = 0;
    const labels = S.meta.labels;
    const reasons = S.meta.reasons;
    S.items.forEach((x, i) => {
      if (x.s >= limit) return;
      if (x.s > pos) frag.append(dec.decode(b.subarray(pos, x.s)));
      const m = document.createElement('mark');
      m.className = 'k-' + x.kind + (x.conf === 'low' ? ' low' : '') + (active(x) ? ' on' : ' off');
      m.dataset.i = i;
      m.tabIndex = 0;
      m.title = labels[x.kind] + ' · ' + (reasons[x.reason] || '') + (active(x) ? ' (누르면 빼요)' : ' (누르면 가려요)');
      m.textContent = dec.decode(b.subarray(x.s, x.e));
      frag.append(m);
      pos = x.e;
    });
    if (pos < limit) {
      // do not cut a character in half
      let end = limit;
      while (end < b.length && (b[end] & 0xc0) === 0x80) end++;
      frag.append(dec.decode(b.subarray(pos, end)));
    }
    pv.textContent = '';
    pv.append(frag);
    const cut = $('preview-cut');
    cut.hidden = b.length <= PREVIEW_BYTES;
    cut.textContent = '긴 파일이라 앞부분 ' + sizeText(PREVIEW_BYTES) + '만 보여 줘요. 가리기는 파일 전체에 적용돼요.';
  }

  function toggleItem(i) {
    const x = S.items[i];
    if (!x) return;
    if (!S.kindOn[x.kind]) { S.kindOn[x.kind] = true; x.on = true; } else x.on = !x.on;
    renderReview();
    remask();
  }

  // ---------------------------------------------------------------- mask
  let maskSeq = 0;
  async function remask() {
    const my = ++maskSeq;
    if (!S.bytes.length) return;
    const findings = S.items.filter(active).map((x) => [x.s, x.e, x.kind, x.detail]);
    // one table per tab: values masked earlier keep their pseudonyms, so an
    // answer about an earlier text still restores after a new one is masked
    const opts = { style: S.style, findings };
    if (S.style === 'token' && S.tableText) opts.base = S.tableText;
    const r = await engine.call('mask', S.bytes, opts);
    if (my !== maskSeq) return;
    if (r.meta.error) { setStatus('mask-status', r.meta.message, 'warn'); return; }
    S.masked = r.data;
    $('out').value = dec.decode(r.data);
    $('savetable').hidden = S.style !== 'token';
    $('tablenote').hidden = S.style !== 'token';
    if (S.style === 'token') {
      S.tableText = r.meta.table;
      if (S.tableFrom !== 'file') S.tableFrom = 'mask';
      setStatus('table-status', (S.tableFrom === 'file' ? '불러온 대응표에 이어 쓰고 있어요(' : '이 탭의 대응표(') + r.meta.entries + '개)' + (S.tableFrom === 'file' ? '.' : '를 쓰고 있어요.'), 'ok');
      restoreNow();
    }
    setStatus('mask-status', r.meta.count + '건을 가렸어요.', 'ok');
  }

  // ---------------------------------------------------------------- restore
  let restoreSeq = 0;
  async function restoreNow() {
    const my = ++restoreSeq;
    const text = $('reply').value;
    if (!text || !S.tableText) { show('restored-box', false); return; }
    const r = await engine.call('restore', enc.encode(text), { table: S.tableText });
    if (my !== restoreSeq) return;
    show('restored-box', true);
    if (r.meta.error) {
      $('restore-summary').textContent = '대응표를 읽지 못했어요. kmask에서 저장한 대응표 파일인지 확인해 주세요.';
      $('restored').value = '';
      return;
    }
    S.restored = r.data;
    $('restored').value = dec.decode(r.data);
    let msg = r.meta.replaced + '곳을 원래 값으로 되돌렸어요.';
    if (r.meta.unknown.length) msg += ' 대응표에 없는 표시 ' + r.meta.unknown.length + '개는 그대로 두었어요.';
    if (!r.meta.replaced && !r.meta.unknown.length) msg = '되돌릴 표시([이름_1] 같은)를 찾지 못했어요.';
    $('restore-summary').textContent = msg;
  }

  async function loadTable(file) {
    const text = await file.text();
    const probe = await engine.call('restore', new Uint8Array(0), { table: text });
    if (probe.meta.error) { setStatus('table-status', '대응표 파일이 아니에요: ' + file.name, 'warn'); return; }
    S.tableText = text;
    S.tableFrom = 'file';
    setStatus('table-status', '불러온 대응표(' + probe.meta.entries + '개)를 쓰고 있어요: ' + file.name, 'ok');
    restoreNow();
  }

  // ---------------------------------------------------------------- output
  function baseName() {
    const i = S.name.lastIndexOf('.');
    return i > 0 ? S.name.slice(0, i) : S.name;
  }
  function extName() {
    if (!S.name) return '.txt';
    const i = S.name.lastIndexOf('.');
    return i > 0 ? S.name.slice(i) : '.txt';
  }

  // The Claude artifact viewer blocks <a download>; its downloads capability
  // saves instead. Elsewhere window.claude does not exist and the link works.
  const downloadsP = window.claude && typeof window.claude.use === 'function'
    ? Promise.resolve(window.claude.use('downloads')).catch(() => null)
    : Promise.resolve(null);
  const SAVE_EXT = /\.(txt|csv|md|json)$/i; // within the viewer's allowlist

  async function saveFile(filename, bytes, mime, statusId) {
    // a viewer that never answers resolves null only after a minute: do not wait
    const dl = await Promise.race([downloadsP, new Promise((r) => setTimeout(() => r(null), 1500))]);
    if (dl && typeof dl.save === 'function') {
      const name = SAVE_EXT.test(filename) ? filename : filename.replace(/\.[^.]*$/, '') + '.txt';
      try {
        await dl.save({ filename: name, data: new Blob([bytes], { type: mime }) });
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

  function withBom(bytes) {
    const out = new Uint8Array(bytes.length + 3);
    out.set([0xef, 0xbb, 0xbf]);
    out.set(bytes, 3);
    return out;
  }

  async function copy(text, statusId) {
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
    if (statusId) setStatus(statusId, '복사했어요.', 'ok');
  }

  // ---------------------------------------------------------------- wiring
  const onType = debounce(() => analyze(null), 250);
  $('src').addEventListener('input', onType);
  $('pick').onclick = () => $('file').click();
  $('file').onchange = (e) => e.target.files[0] && loadFile(e.target.files[0]);
  $('clearfile').onclick = clearFile;
  $('sample').onclick = () => {
    if (S.name) clearFile();
    $('src').value = SAMPLE;
    analyze(null);
  };
  const drop = $('drop');
  ['dragenter', 'dragover'].forEach((t) => drop.addEventListener(t, (e) => { e.preventDefault(); drop.classList.add('over'); }));
  ['dragleave', 'drop'].forEach((t) => drop.addEventListener(t, (e) => { e.preventDefault(); drop.classList.remove('over'); }));
  drop.addEventListener('drop', (e) => { const f = e.dataTransfer.files[0]; if (f) loadFile(f); });
  $('preview').addEventListener('click', (e) => { const m = e.target.closest('mark'); if (m) toggleItem(+m.dataset.i); });
  $('preview').addEventListener('keydown', (e) => {
    const m = e.target.closest && e.target.closest('mark');
    if (m && (e.key === 'Enter' || e.key === ' ')) { e.preventDefault(); toggleItem(+m.dataset.i); }
  });
  document.querySelectorAll('input[name=style]').forEach((r) => r.addEventListener('change', () => { S.style = r.value; remask(); }));
  $('copy').onclick = () => copy($('out').value, 'mask-status');
  $('download').onclick = async () => {
    if (!S.masked) return;
    const csvish = S.table || /\.(csv|tsv)$/i.test(extName());
    const bytes = S.bom || S.converted || csvish ? withBom(S.masked) : S.masked;
    const name = S.name ? baseName() + '_가림' + extName() : '가린글.txt';
    if (await saveFile(name, bytes, csvish ? 'text/csv' : 'text/plain', 'mask-status')) setStatus('mask-status', '파일로 저장했어요.', 'ok');
  };
  $('savetable').onclick = async () => {
    if (!S.tableText) return;
    const name = S.name ? '대응표_' + baseName() + '.kmask.txt' : '대응표.kmask.txt';
    if (await saveFile(name, enc.encode(S.tableText), 'text/plain', 'mask-status')) setStatus('mask-status', '대응표를 저장했어요. 이 파일은 보내지 마세요.', 'warn');
  };
  $('reply').addEventListener('input', debounce(restoreNow, 200));
  $('loadtable').onclick = () => $('tablefile').click();
  $('tablefile').onchange = (e) => e.target.files[0] && loadTable(e.target.files[0]);
  $('copy2').onclick = () => copy($('restored').value);
  $('download2').onclick = () => S.restored && saveFile(S.name ? baseName() + '_되돌림.txt' : '되돌린글.txt', S.restored, 'text/plain', 'table-status');

  engine.ready.catch((err) => {
    $('summary').textContent = '이 브라우저에서 검사 엔진을 시작하지 못했어요: ' + err;
    show('step-review', true);
  });
  // a test hook: the engine call the page uses
  window.kmask = { engine, state: S };
})();
