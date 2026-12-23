// 비밀번호 강도 검사 (pwko) web app. The engine is the pwko-demo WebAssembly
// module (Rust crates pwko and pwko-demo); a check takes a few milliseconds,
// so it runs on every keystroke on the page's own thread. Nothing leaves the
// browser and nothing is stored: there is no network or storage code here.
'use strict';
(function () {
  const $ = (id) => document.getElementById(id);
  const SCORE_NAMES = ['아주 약함', '약함', '보통', '강함', '아주 강함'];
  const SEVERITY = { high: '높음', medium: '보통', low: '낮음' };
  const PATTERN = {
    bruteforce: '무작위 글자',
    dictionary: '낱말',
    spatial: '자판 무늬',
    repeat: '되풀이',
    sequence: '차례',
    regex: '연도',
    date: '날짜',
    birthday: '생일·기념일',
    phone: '전화번호',
    rrn: '주민등록번호',
    korean_name: '한국 이름',
    walk: '자판 따라 치기',
    hangul_sequence: '한글 차례',
  };
  const LIST = {
    english_wikipedia: '영어 낱말',
    female_names: '영어 이름',
    male_names: '영어 이름',
    surnames: '영어 성',
    password_words: '비밀번호로 흔한 말',
    korean_words: '한국어 낱말',
    korean_romanized: '로마자 한국어',
  };
  const HANGUL = /[\uac00-\ud7a3\u3131-\u3163]/;
  const TYPED = { hangul_on_qwerty: '영문 자판으로 친 한글', qwerty_in_hangul: '한글 자판으로 친 영문' };

  // ---------------------------------------------------------------- engine
  function wasmBytes() {
    const s = atob(PWKO_WASM_B64);
    const b = new Uint8Array(s.length);
    for (let i = 0; i < s.length; i++) b[i] = s.charCodeAt(i);
    return b;
  }
  let call = null;

  // ---------------------------------------------------------------- state
  let shown = false;
  const input = $('pw');

  function mask(text) {
    return shown ? text : '●'.repeat(Array.from(text).length);
  }
  // What a message says of the password: the piece it quotes ('안녕'), which can
  // hold quotes itself, and the characters swapped in it (a→@). Neither shows
  // while the password is hidden.
  function maskMessage(text) {
    if (shown) return text;
    return text.replace(/'.*'/s, "'●●●'").replace(/(, | \()[^ ]→.* 바꿔 씀\)$/, (_, before) => (before === ', ' ? ')' : ''));
  }
  function el(tag, cls, text) {
    const e = document.createElement(tag);
    if (cls) e.className = cls;
    if (text !== undefined) e.textContent = text;
    return e;
  }

  function label(item) {
    let s = PATTERN[item.pattern] || item.pattern;
    if (item.pattern === 'dictionary' && LIST[item.list]) s = LIST[item.list];
    if (item.typed && TYPED[item.typed]) s = TYPED[item.typed];
    if (item.word && shown && item.word !== item.token) s += ' ' + item.word;
    return s;
  }

  function render() {
    const pw = input.value;
    const box = $('result');
    if (!call || pw === '') {
      box.hidden = true;
      return;
    }
    const opts = { min_score: Number($('min').value), profile: $('zx').checked ? 'zxcvbn' : 'korean' };
    const m = call('check', pw, opts).meta;
    if (m.error) {
      box.hidden = false;
      $('verdict').textContent = '검사하지 못했어요: ' + m.error;
      return;
    }
    const r = m.report;
    box.hidden = false;
    const meter = $('score');
    meter.dataset.score = String(r.score);
    meter.classList.toggle('pass', m.ok);
    $('verdict').textContent = `점수 ${r.score}/4 · ${SCORE_NAMES[r.score]} · ${m.ok ? '통과' : '기준 미달'}`;
    let g = `맞히려면 약 10^${r.guesses_log10.toFixed(1)}번 시도해야 해요`;
    g += r.analyzed < r.chars ? ` (${r.chars}글자 중 앞 ${r.analyzed}글자만 검사)` : ` (${r.chars}글자)`;
    $('guesses').textContent = g;

    const w = $('warning');
    w.hidden = !r.warning;
    w.textContent = maskMessage(r.warning);
    // the advice is the same for every password: nothing in it to hide
    const sg = $('suggestions');
    sg.replaceChildren(...r.suggestions.map((s) => el('li', '', s)));

    const parts = $('parts');
    parts.replaceChildren(
      ...r.sequence.map((it) => {
        const chip = el('span', 'part p-' + it.pattern + (it.typed ? ' typed' : ''));
        chip.title = `${label(it)} · 약 10^${it.guesses_log10.toFixed(1)}번`;
        chip.append(el('span', 'tok', mask(it.token)), el('span', 'lab', `${label(it)} · 10^${it.guesses_log10.toFixed(1)}`));
        return chip;
      }),
    );
    const fs = m.findings.filter((f) => f.rule !== 'pwko/weak');
    $('findings').replaceChildren(
      ...fs.map((f) => {
        const li = el('li', 'finding sev-' + f.severity);
        li.append(el('span', 'badge', SEVERITY[f.severity]), el('span', 'msg', maskMessage(f.message)), el('code', 'rule', f.rule));
        return li;
      }),
    );
    if (!fs.length) $('findings').append(el('li', 'finding none', '흔한 모양을 찾지 못했어요.'));
    const head = Array.from(pw).slice(0, r.analyzed).join('');
    const typed = [];
    if (shown && m.decoded !== head && HANGUL.test(m.decoded)) typed.push('한글 자판으로 치면: ' + m.decoded);
    if (shown && m.encoded !== head) typed.push('영문 자판으로 치면: ' + m.encoded);
    $('typed').hidden = typed.length === 0;
    $('typed').textContent = typed.join(' · ');
    for (const k of ['online_throttled', 'online', 'offline_slow', 'offline_fast']) {
      $('t-' + k).textContent = r.crack_times[k].text;
    }
    $('mask-note').hidden = shown;
  }

  let queued = false;
  function schedule() {
    if (queued) return;
    queued = true;
    requestAnimationFrame(() => {
      queued = false;
      render();
    });
  }

  function setShown(v) {
    shown = v;
    input.type = v ? 'text' : 'password';
    $('show').textContent = v ? '가리기' : '보이기';
    $('show').setAttribute('aria-pressed', String(v));
    render();
  }

  function convert() {
    const t = $('conv').value;
    if (!call || !t) {
      $('conv-out').textContent = '';
      return;
    }
    const hangul = HANGUL.test(t);
    const out = call(hangul ? 'encode' : 'decode', t, {}).meta.text;
    $('conv-out').textContent = (hangul ? '영문 자판: ' : '한글 자판: ') + out;
  }

  function about() {
    const rules = call('rules', '', {}).meta.rules;
    $('rules').replaceChildren(
      ...rules.map((r) => {
        const tr = el('tr');
        const sev = SEVERITY[r.severity] || (r.severity === 'by score' ? '점수에 따라' : r.severity);
        tr.append(el('td', '', r.rule), el('td', '', sev), el('td', '', r.about));
        return tr;
      }),
    );
    const a = call('about', '', {}).meta;
    const lists = a.lists.map((l) => `${LIST[l.name] || l.name} ${l.words.toLocaleString('ko-KR')}개`).join(', ');
    $('about').textContent = `이 페이지의 엔진: pwko ${a.version}, 앞 ${a.limit}글자 검사, 낱말 목록 ${lists}.`;
  }

  // ---------------------------------------------------------------- wiring
  input.addEventListener('input', schedule);
  $('min').addEventListener('change', schedule);
  $('zx').addEventListener('change', schedule);
  $('show').addEventListener('click', () => setShown(!shown));
  $('conv').addEventListener('input', convert);
  for (const b of document.querySelectorAll('button.ex')) {
    b.addEventListener('click', () => {
      input.value = b.textContent;
      setShown(true);
      input.focus();
    });
  }

  WebAssembly.instantiate(wasmBytes(), {})
    .then(({ instance }) => {
      call = pwkoGlue(instance);
      about();
      render();
      convert();
    })
    .catch((err) => {
      $('result').hidden = false;
      $('verdict').textContent = '검사 엔진을 불러오지 못했어요: ' + err;
    });
})();
