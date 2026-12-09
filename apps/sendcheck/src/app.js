"use strict";
// 보내기 전 점검 (sendcheck): the page. The engine is WebAssembly built from
// crates/sendcheck and runs in a Web Worker made from a blob, so the page
// stays responsive and nothing leaves the browser.

// ---- engine (Web Worker) ------------------------------------------------------------------

function workerMain() {
  let ex = null;
  const enc = new TextEncoder();
  const dec = new TextDecoder();
  function put(bytes) {
    const p = ex.mem_alloc(bytes.length);
    new Uint8Array(ex.memory.buffer, p, bytes.length).set(bytes);
    return p;
  }
  function call(op, bytes, opts) {
    const ob = enc.encode(opts || "");
    const ip = put(bytes);
    const opp = put(ob);
    let r;
    try {
      r = ex["op_" + op](ip, bytes.length, opp, ob.length);
    } finally {
      ex.mem_free(ip, bytes.length);
      ex.mem_free(opp, ob.length);
    }
    const ptr = Number(r >> 32n);
    const len = Number(r & 0xffffffffn);
    const buf = new Uint8Array(ex.memory.buffer, ptr, len).slice();
    ex.mem_free(ptr, len);
    const jl = new DataView(buf.buffer).getUint32(0, true);
    const meta = JSON.parse(dec.decode(buf.subarray(4, 4 + jl)));
    return { meta, data: buf.subarray(4 + jl) };
  }
  self.onmessage = async (e) => {
    const m = e.data;
    if (m.wasm) {
      try {
        const { instance } = await WebAssembly.instantiate(m.wasm, {});
        ex = instance.exports;
        self.postMessage({ ready: true });
      } catch (err) {
        self.postMessage({ ready: false, error: String(err) });
      }
      return;
    }
    try {
      const t0 = performance.now();
      const { meta, data } = call(m.op, new Uint8Array(m.bytes), m.opts);
      const ms = performance.now() - t0;
      self.postMessage({ id: m.id, meta, data, ms }, [data.buffer]);
    } catch (err) {
      // A trap leaves the instance unusable: report it, the page starts a new worker.
      self.postMessage({ id: m.id, crashed: String(err) });
    }
  };
}

function wasmBytes() {
  const b64 = document.getElementById("engine").textContent.trim();
  const bin = atob(b64);
  const out = new Uint8Array(bin.length);
  for (let i = 0; i < bin.length; i++) out[i] = bin.charCodeAt(i);
  return out;
}

let worker = null;
let ready = null;
let nextId = 1;
const pending = new Map();

function startWorker() {
  const src = "(" + workerMain.toString() + ")();";
  const url = URL.createObjectURL(new Blob([src], { type: "text/javascript" }));
  worker = new Worker(url);
  URL.revokeObjectURL(url);
  ready = new Promise((resolve, reject) => {
    worker.onmessage = (e) => {
      const m = e.data;
      if ("ready" in m) {
        if (m.ready) resolve();
        else reject(new Error(m.error));
        return;
      }
      const p = pending.get(m.id);
      if (!p) return;
      pending.delete(m.id);
      if (m.crashed) {
        worker.terminate();
        startWorker();
        p.reject(new Error(m.crashed));
      } else {
        p.resolve(m);
      }
    };
    worker.onerror = (e) => reject(new Error(e.message || "worker error"));
  });
  const w = wasmBytes();
  worker.postMessage({ wasm: w.buffer }, [w.buffer]);
}

/** call(op, bytes, opts) -> { meta, data, ms } */
async function call(op, bytes, opts) {
  if (!worker) startWorker();
  await ready;
  const id = nextId++;
  const copy = bytes.slice().buffer;
  return new Promise((resolve, reject) => {
    pending.set(id, { resolve, reject });
    worker.postMessage({ id, op, bytes: copy, opts }, [copy]);
  });
}

// ---- page ---------------------------------------------------------------------------------

const $ = (id) => document.getElementById(id);
const year = new Date().getFullYear();
let current = null; // { name, bytes, check }

function el(tag, attrs, ...kids) {
  const e = document.createElement(tag);
  for (const [k, v] of Object.entries(attrs || {})) {
    if (v == null) continue;
    if (k === "class") e.className = v;
    else if (k === "text") e.textContent = v;
    else e.setAttribute(k, v);
  }
  for (const k of kids) if (k != null) e.append(k);
  return e;
}

const fmt = (n) => Number(n).toLocaleString("ko-KR");

function show(id, on) {
  $(id).classList.toggle("hidden", !on);
}

function setBusy(text) {
  $("busy").textContent = text || "";
  show("busy", !!text);
}

function fail(msg) {
  $("error").textContent = msg;
  show("error", true);
}

async function load(file) {
  const bytes = new Uint8Array(await file.arrayBuffer());
  await run(file.name, bytes);
}

async function run(name, bytes) {
  show("error", false);
  show("report", false);
  setBusy("파일을 살펴보는 중이에요…");
  try {
    const r = await call("check", bytes, "year=" + year);
    setBusy("");
    if (!r.meta.ok) {
      fail(r.meta.message);
      return;
    }
    current = { name, bytes, check: r.meta, ms: r.ms };
    render();
  } catch (e) {
    setBusy("");
    fail("점검 중 문제가 생겼어요. 파일이 손상되었을 수 있어요. (" + e.message + ")");
  }
}

function chips(t) {
  const box = el("div", { class: "chips" });
  if (!t.pii) box.append(el("span", { class: "chip none", text: "개인정보는 찾지 못함" }));
  for (const k of t.by_kind) box.append(el("span", { class: "chip", text: `${k.label} ${fmt(k.count)}` }));
  return box;
}

function examples(t) {
  if (!t.pii_examples.length) return null;
  const ul = el("ul", { class: "examples" });
  for (const x of t.pii_examples) {
    ul.append(el("li", { title: x.why }, el("span", { class: "at", text: x.at }), el("span", { class: "val", text: x.value })));
  }
  return ul;
}

function stateLabel(s) {
  return s === "veryHidden" ? "아주 숨김" : s === "hidden" ? "숨김" : null;
}

function render() {
  const c = current.check;
  const s = c.summary;
  const v = $("verdict");
  v.className = "verdict " + c.verdict;
  v.replaceChildren(
    el("h2", { text: c.headline }),
    el("p", {
      text:
        c.verdict === "danger"
          ? "받는 사람이 숨기기 취소나 피벗 새로 고침 같은 기본 기능만으로 볼 수 있는 곳이에요. 아래에서 사본을 만들어 보내세요."
          : c.verdict === "warn"
            ? "개인정보는 없지만 화면에 안 보이는 내용이 있어요. 보내도 되는 내용인지 확인하세요."
            : "화면에 보이는 내용만 들어 있어요. 보이는 곳의 내용은 직접 확인하세요.",
    }),
    el("p", { class: "file", text: `${current.name} · ${fmt(Math.ceil(c.file.size / 1024))}KB · ${(current.ms / 1000).toFixed(2)}초 만에 점검` }),
  );

  const w = $("warnings");
  w.replaceChildren(...c.warnings.map((t) => el("li", { text: t })));
  show("warnings", c.warnings.length > 0);

  // Visible column
  const vis = $("visible");
  const sheets = el("ul", { class: "sheets" });
  for (const sh of c.file.sheets) {
    const st = stateLabel(sh.state);
    sheets.append(el("li", {}, el("span", { text: sh.name }), st ? el("span", { class: "state", text: st }) : el("span", { class: "where", text: `칸 ${fmt(sh.cells)}개` })));
  }
  const vcard = el("div", { class: "card visible" }, el("h4", { text: "시트" }), sheets);
  const ptext =
    c.visible.pii > 0
      ? `보이는 곳에도 개인정보가 ${fmt(c.visible.pii)}건 있어요. 받는 사람이 봐도 되는 내용인지 확인하세요.`
      : "보이는 곳에서 개인정보를 찾지 못했어요.";
  const pcard = el("div", { class: "card visible" }, el("h4", { text: "보이는 곳의 개인정보" }), el("p", { class: "sum", text: ptext }), c.visible.pii ? chips(c.visible) : null, examples(c.visible));
  vis.replaceChildren(vcard, pcard);
  $("visible-count").textContent = `글 ${fmt(c.visible.texts)}개`;

  // Hidden column
  const hid = $("hidden");
  $("hidden-count").textContent = s.hidden_places ? `${fmt(s.hidden_places)}곳` : "없음";
  if (!c.hidden.length) {
    hid.replaceChildren(el("div", { class: "card" }, el("p", { class: "sum", text: "숨은 곳이 없어요." })));
  } else {
    hid.replaceChildren(
      ...c.hidden.map((h) =>
        el(
          "div",
          { class: "card " + (h.pii ? "pii" : "nopii") },
          el("h4", {}, h.label, h.sheet ? el("span", { class: "where", text: h.sheet }) : null),
          el("p", { class: "sum", text: h.summary }),
          chips(h),
          examples(h),
          el("details", {}, el("summary", { text: "자세히" }), el("p", { text: h.explain }), el("p", { text: "사본에서: " + h.action_label })),
        ),
      ),
    );
  }

  // Copy options
  const opts = $("opts");
  opts.replaceChildren();
  const hasHiddenPii = s.hidden_pii > 0;
  for (const a of c.actions) {
    const id = "act-" + a.id;
    const input = el("input", { type: "checkbox", id, "data-action": a.id });
    input.checked = a.recommended;
    opts.append(
      el(
        "li",
        {},
        el("label", { for: id }, input, el("span", {}, a.label + " ", el("span", { class: "count", text: `(${fmt(a.places)}곳)` }), a.caution ? el("span", { class: "caution", text: a.caution }) : null)),
      ),
    );
  }
  const maskInput = el("input", { type: "checkbox", id: "mask" });
  maskInput.checked = true;
  opts.append(el("li", {}, el("label", { for: "mask" }, maskInput, el("span", { text: hasHiddenPii ? "숨은 곳에 남는 개인정보 가리기" : "숨은 곳에 개인정보가 있으면 가리기" }))));
  show("copy-none", c.actions.length === 0 && !hasHiddenPii);
  show("result", false);
  show("report", true);
  $("verdict").scrollIntoView({ behavior: "smooth", block: "start" });
}

function copyOptions() {
  const ids = [...document.querySelectorAll("#opts input[data-action]")].filter((i) => i.checked).map((i) => i.dataset.action);
  const style = document.querySelector('input[name="style"]:checked').value;
  const q = new URLSearchParams({ remove: ids.length ? ids.join(",") : "none", mask: $("mask").checked ? "hidden" : "off", style, year: String(year) });
  return q.toString();
}

function copyName(name) {
  const dot = name.lastIndexOf(".");
  const base = dot > 0 ? name.slice(0, dot) : name;
  const ext = dot > 0 ? name.slice(dot) : ".xlsx";
  return `${base}-보내기용${ext}`;
}

async function makeCopy() {
  const btn = $("make");
  btn.disabled = true;
  setBusy("사본을 만드는 중이에요…");
  try {
    const r = await call("copy", current.bytes, copyOptions());
    setBusy("");
    if (!r.meta.ok) {
      fail(r.meta.message);
      return;
    }
    current.copy = { meta: r.meta, data: r.data, name: copyName(current.name) };
    renderCopy();
  } catch (e) {
    setBusy("");
    fail("사본을 만들지 못했어요. (" + e.message + ")");
  } finally {
    btn.disabled = false;
  }
}

function renderCopy() {
  const { meta } = current.copy;
  const a = meta.after;
  const b = meta.before;
  const good = a.hidden_pii === 0 && meta.left.length === 0 && meta.problems.length === 0;
  const box = $("result");
  box.className = "result" + (good ? "" : " bad");
  const list = el("ul", {});
  for (const d of meta.done) list.append(el("li", { text: d }));
  for (const d of meta.warnings) list.append(el("li", { text: "주의: " + d }));
  for (const d of meta.left) list.append(el("li", { text: "남음: " + d }));
  for (const d of meta.problems) list.append(el("li", { text: "문제: " + d }));
  box.replaceChildren(
    el("h4", { text: good ? "사본을 만들었어요. 다시 점검해 보니 숨은 곳에 개인정보가 없어요." : "사본을 만들었지만 남은 것이 있어요." }),
    el(
      "div",
      { class: "beforeafter" },
      el("span", {}, "숨은 곳의 개인정보 ", el("b", { text: `${fmt(b.hidden_pii)}건 → ${fmt(a.hidden_pii)}건` })),
      el("span", {}, "숨은 곳 ", el("b", { text: `${fmt(b.hidden_places)}곳 → ${fmt(a.hidden_places)}곳` })),
    ),
    el("p", { text: "다시 점검: " + meta.after_headline }),
    list,
    el("div", { class: "row" }, el("button", { class: "btn primary", id: "download", type: "button", text: `사본 내려받기 (${current.copy.name})` })),
  );
  $("download").addEventListener("click", download);
  show("result", true);
}

// The artifact viewer saves files through its downloads capability (a page
// in its frame cannot start a download itself); the standalone page uses a
// blob link. use() is asked once, early, because it can take a while.
let downloadsNs;
function downloads() {
  if (downloadsNs === undefined) {
    const use = window.claude && window.claude.use;
    downloadsNs = use ? Promise.resolve(use("downloads")).catch(() => null) : Promise.resolve(null);
  }
  return downloadsNs;
}

function downloadNote(text) {
  let p = document.getElementById("download-note");
  if (!p) {
    p = el("p", { id: "download-note", class: "caution-note" });
    $("result").append(p);
  }
  p.textContent = text;
}

async function download() {
  const { data, name } = current.copy;
  const dl = await downloads();
  if (dl) {
    try {
      await dl.save({ filename: name, data });
    } catch (e) {
      const code = e && e.code;
      if (code === "declined") return;
      if (code === "rate_limited") downloadNote("저장 확인 창이 이미 떠 있어요. 잠시 뒤 다시 눌러 주세요.");
      else downloadNote("이 화면에서는 사본을 저장하지 못했어요. 단독판(sendcheck.html)을 내려받아 열면 바로 저장돼요." + (code ? ` (${code})` : ""));
    }
    return;
  }
  const blob = new Blob([data], { type: "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet" });
  const url = URL.createObjectURL(blob);
  const a = el("a", { href: url, download: name });
  document.body.append(a);
  a.click();
  a.remove();
  setTimeout(() => URL.revokeObjectURL(url), 10000);
}

function sample() {
  const b64 = document.getElementById("sample").textContent.trim();
  const bin = atob(b64);
  const out = new Uint8Array(bin.length);
  for (let i = 0; i < bin.length; i++) out[i] = bin.charCodeAt(i);
  return out;
}

function init() {
  const drop = $("drop");
  const input = $("file");
  input.addEventListener("change", () => input.files[0] && load(input.files[0]));
  for (const ev of ["dragenter", "dragover"]) {
    drop.addEventListener(ev, (e) => {
      e.preventDefault();
      drop.classList.add("over");
    });
  }
  for (const ev of ["dragleave", "drop"]) drop.addEventListener(ev, () => drop.classList.remove("over"));
  drop.addEventListener("drop", (e) => {
    e.preventDefault();
    const f = e.dataTransfer.files[0];
    if (f) load(f);
  });
  // Dropping a file anywhere else must not open it in the browser.
  window.addEventListener("dragover", (e) => e.preventDefault());
  window.addEventListener("drop", (e) => e.preventDefault());
  $("try").addEventListener("click", () => run("예시-상담신청.xlsx", sample()));
  $("make").addEventListener("click", makeCopy);
  $("again").addEventListener("click", () => {
    show("report", false);
    input.value = "";
    window.scrollTo({ top: 0, behavior: "smooth" });
  });
  startWorker();
  downloads();
  ready.catch((e) => fail("이 브라우저에서는 점검 엔진을 시작하지 못했어요. 최신 크롬·엣지·사파리·파이어폭스에서 열어 주세요. (" + e.message + ")"));
}

init();
