"use strict";
// 내 PC 개인정보 파일 찾기 (piscan): the page. The engine is WebAssembly built
// from crates/piscan and runs in a Web Worker made from a blob, so the page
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
      const { meta, data } = call(m.op, new Uint8Array(m.bytes), m.opts);
      self.postMessage({ id: m.id, meta, data }, [data.buffer]);
    } catch (err) {
      // A trap leaves the instance unusable: report it, the page starts a new worker.
      self.postMessage({ id: m.id, crashed: String(err) });
    }
  };
}

// The engine is carried raw-deflated (build.py); the browser inflates it.
async function wasmBytes() {
  const b64 = document.getElementById("engine").textContent.trim();
  const bin = atob(b64);
  const raw = new Uint8Array(bin.length);
  for (let i = 0; i < bin.length; i++) raw[i] = bin.charCodeAt(i);
  const stream = new Blob([raw]).stream().pipeThrough(new DecompressionStream("deflate-raw"));
  return new Uint8Array(await new Response(stream).arrayBuffer());
}

let worker = null;
let ready = null;
let nextId = 1;
const pending = new Map();
let wasmCache = null;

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
  const w = worker;
  (wasmCache ? Promise.resolve(wasmCache) : wasmBytes())
    .then((bytes) => {
      wasmCache = bytes;
      const copy = bytes.slice();
      w.postMessage({ wasm: copy.buffer }, [copy.buffer]);
    })
    .catch((e) => w.onmessage({ data: { ready: false, error: String(e) } }));
}

/** call(op, bytes, opts) -> { meta, data } */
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
const EMPTY = new Uint8Array(0);
const year = Math.min(2099, Math.max(1900, new Date().getFullYear()));
let items = []; // { path, file, r } in the command line's order
let filter = "found";
let password = "";
let started = 0;

function el(tag, attrs, ...kids) {
  const e = document.createElement(tag);
  for (const [k, v] of Object.entries(attrs || {})) {
    if (v == null || v === false) continue;
    if (k === "class") e.className = v;
    else if (k === "text") e.textContent = v;
    else e.setAttribute(k, v === true ? "" : v);
  }
  for (const k of kids) if (k != null) e.append(k);
  return e;
}

const fmt = (n) => Number(n).toLocaleString("ko-KR");
const show = (id, on) => $(id).classList.toggle("hidden", !on);

function setBusy(text) {
  $("busy").textContent = text || "";
  show("busy", !!text);
}

function fail(msg) {
  $("error").textContent = msg;
  show("error", !!msg);
}

function kinds() {
  return [...document.querySelectorAll("#kinds input:checked")].map((i) => i.value);
}

function query(path, extra) {
  let q = "name=" + encodeURIComponent(path) + "&year=" + year + "&kinds=" + kinds().join(",");
  if (password) q += "&password=" + encodeURIComponent(password);
  return extra ? q + "&" + extra : q;
}

// ---- the files, in the command line's order: by name (UTF-8 bytes), files before
// the folders beside them

const enc = new TextEncoder();
function bytesCmp(a, b) {
  const x = enc.encode(a);
  const y = enc.encode(b);
  const n = Math.min(x.length, y.length);
  for (let i = 0; i < n; i++) if (x[i] !== y[i]) return x[i] - y[i];
  return x.length - y.length;
}

function walkOrder(a, b) {
  const p = a.path.split("/");
  const q = b.path.split("/");
  for (let i = 0; i < Math.min(p.length, q.length); i++) {
    if (p[i] === q[i]) continue;
    const pf = i === p.length - 1;
    const qf = i === q.length - 1;
    if (pf !== qf) return pf ? -1 : 1;
    return bytesCmp(p[i], q[i]);
  }
  return p.length - q.length;
}

function fromList(list) {
  return [...list].map((file) => ({ path: (file.webkitRelativePath || file.name).replace(/^\/+/, ""), file }));
}

// A dropped folder: walk its entries (readEntries gives at most 100 at a time).
async function fromDrop(dt) {
  const out = [];
  const roots = [...dt.items].map((it) => it.webkitGetAsEntry && it.webkitGetAsEntry()).filter(Boolean);
  async function visit(entry) {
    if (entry.isFile) {
      const file = await new Promise((res, rej) => entry.file(res, rej)).catch(() => null);
      if (file) out.push({ path: entry.fullPath.replace(/^\/+/, ""), file });
      return;
    }
    if (!entry.isDirectory) return;
    const reader = entry.createReader();
    for (;;) {
      const batch = await new Promise((res, rej) => reader.readEntries(res, rej)).catch(() => []);
      if (!batch.length) break;
      for (const e of batch) await visit(e);
    }
  }
  for (const r of roots) await visit(r);
  if (!out.length && dt.files.length) return fromList(dt.files);
  return out;
}

// ---- scanning

function crashed(message) {
  return {
    format: "other", status: "unread", why: "damaged", message: "이 파일을 읽다가 멈췄어요. 직접 열어 확인하세요", detail: message,
    sure: 0, check: 0, kinds: [], hits: [], more: 0, notes: [], partial: false, incomplete: true, chars: 0, entries: [],
  };
}

async function scanOne(it) {
  try {
    let r = await call("scan", EMPTY, query(it.path, "size=" + it.file.size));
    if (r.meta.need) {
      const bytes = new Uint8Array(await it.file.arrayBuffer());
      r = await call("scan", bytes, query(it.path));
    }
    if (!r.meta.ok) return crashed(r.meta.message || "");
    delete r.meta.ok;
    return r.meta;
  } catch (e) {
    return crashed(String(e && e.message ? e.message : e));
  }
}

async function scanAll(list) {
  fail("");
  if (!kinds().length) {
    fail("찾을 것을 하나 이상 고르세요.");
    return;
  }
  if (!list.length) {
    fail("고른 폴더에 파일이 없어요.");
    return;
  }
  list.sort(walkOrder);
  items = list;
  password = "";
  $("pw").value = "";
  $("pw-note").textContent = "";
  $("lock-note").textContent = "";
  show("report", false);
  started = performance.now();
  let shown = 0;
  for (let i = 0; i < items.length; i++) {
    const now = performance.now();
    if (now - shown > 120 || i === 0) {
      setBusy(`살펴보는 중… ${fmt(i)} / ${fmt(items.length)} · ${items[i].path}`);
      shown = now;
    }
    items[i].r = await scanOne(items[i]);
  }
  const secs = (performance.now() - started) / 1000;
  setBusy("");
  for (const it of items) it.pick = it.r.sure > 0;
  filter = items.some((it) => it.r.sure + it.r.check > 0) ? "found" : "unread";
  render(secs);
  show("report", true);
  $("verdict").focus();
}

// ---- report

function lockedHere(r) {
  return (r.status === "unread" && (r.why === "locked" || r.why === "wrong-password")) || r.entries.some((e) => lockedHere(e));
}

function counts() {
  const c = { files: items.length, found: 0, sure: 0, check: 0, unread: 0, skipped: 0, locked: 0 };
  for (const { r } of items) {
    c.sure += r.sure;
    c.check += r.check;
    c.found += r.sure + r.check > 0 ? 1 : 0;
    c.unread += r.incomplete ? 1 : 0;
    c.skipped += r.status === "skipped" ? 1 : 0;
    c.locked += lockedHere(r) ? 1 : 0;
  }
  return c;
}

function card(cls, n, label) {
  return el("div", { class: "card " + cls }, el("b", { text: fmt(n) + "개" }), el("span", { text: label }));
}

function render(secs) {
  const c = counts();
  const v = $("verdict");
  v.replaceChildren();
  const took = secs != null ? ` (${secs < 10 ? secs.toFixed(1) : Math.round(secs)}초)` : "";
  if (c.found) {
    v.className = "verdict danger";
    v.append(el("h2", { text: `개인정보가 든 파일 ${fmt(c.found)}개를 찾았어요` }),
      el("p", { text: `파일 ${fmt(c.files)}개를 살펴봤어요${took}. 확실 ${fmt(c.sure)}건, 확인 필요 ${fmt(c.check)}건이에요. 필요 없는 파일은 지우고, 보관해야 하면 암호를 거세요.` }));
  } else if (c.unread) {
    v.className = "verdict warn";
    v.append(el("h2", { text: "찾은 개인정보는 없지만, 읽지 못한 문서가 있어요" }),
      el("p", { text: `파일 ${fmt(c.files)}개를 살펴봤어요${took}. 읽지 못한 문서 ${fmt(c.unread)}개는 직접 열어 확인하세요: '0건'이 '안전'이라는 뜻은 아니에요.` }));
  } else {
    v.className = "verdict clean";
    v.append(el("h2", { text: "찾은 개인정보가 없어요" }), el("p", { text: `파일 ${fmt(c.files)}개를 모두 읽었어요${took}.` }));
  }
  $("cards").replaceChildren(
    card("danger", c.found, `개인정보가 있는 파일 (확실 ${fmt(c.sure)}건 · 확인 필요 ${fmt(c.check)}건)`),
    card("warn", c.unread, "읽지 못한 문서 (스캔 PDF·암호·손상·옛 형식): 직접 확인하세요"),
    card("muted", c.skipped, "건너뛴 파일 (사진·동영상·프로그램)"),
  );
  $("pw-count").textContent = c.locked ? `${fmt(c.locked)}개` : "";
  show("pw-panel", c.locked > 0);
  for (const b of document.querySelectorAll("#tabs button")) b.classList.toggle("on", b.dataset.f === filter);
  renderRows();
}

function tag(r) {
  if (r.status === "unread") return el("span", { class: "tag unread", text: "읽지 못함" });
  if (r.status === "skipped") return el("span", { class: "tag skipped", text: "건너뜀" });
  if (r.sure + r.check > 0) return el("span", { class: "tag found", text: r.incomplete ? "있음 · 일부 못 읽음" : "개인정보 있음" });
  if (r.incomplete) return el("span", { class: "tag unread", text: "일부 못 읽음" });
  return el("span", { class: "tag clean", text: "찾지 못함" });
}

function hitLine(h) {
  return el("li", {}, `${h.tier === "sure" ? "확실" : "확인 필요"} · ${h.label} `, el("span", { class: "val", text: h.masked }), el("span", { class: "at", text: ` · ${h.where}` }));
}

function explain(r) {
  const box = el("div", { class: "ex" });
  if (r.status !== "read") {
    box.append(r.message + (r.detail ? ` (${r.detail})` : ""));
    return box;
  }
  if (r.hits.length) {
    const h = r.hits[0];
    box.append(el("span", { text: `${h.label} ` }), el("span", { class: "val", text: h.masked }), el("span", { class: "at", text: ` · ${h.where}` }));
    if (r.hits.length > 1 || r.notes.length) {
      const d = el("details", {}, el("summary", { text: r.hits.length > 1 ? `모두 보기 (${fmt(r.hits.length + r.more)}건)` : "메모" }));
      if (r.hits.length > 1) d.append(el("ul", {}, ...r.hits.map(hitLine)));
      if (r.more) d.append(el("p", { text: `그 밖에 ${fmt(r.more)}건` }));
      for (const n of r.notes) d.append(el("p", { text: n }));
      box.append(d);
    }
  } else if (r.notes.length) {
    box.append(el("span", { class: "at", text: r.notes.join(" · ") }));
  }
  return box;
}

function wanted(r) {
  if (filter === "all") return r.status !== "skipped";
  if (filter === "skipped") return r.status === "skipped";
  if (filter === "unread") return r.incomplete;
  return r.sure + r.check > 0;
}

function memberRows(path, r, out) {
  for (const e of r.entries) {
    const p = `${path} › ${e.name}`;
    if (e.hits.length || e.status === "unread" || e.partial) {
      out.push(el("tr", { class: "member" }, el("td", {}), el("td", { class: "path", text: p }), el("td", {}, tag(e)),
        el("td", { class: "num", text: fmt(e.sure) }), el("td", { class: "num", text: fmt(e.check) }), el("td", {}, explain(e))));
    }
    memberRows(p, e, out);
  }
}

function renderRows() {
  const rows = [];
  let n = 0;
  for (const it of items) {
    if (!wanted(it.r)) continue;
    n++;
    if (rows.length > 6000) continue;
    const box = el("input", { type: "checkbox", title: "암호 ZIP 사본에 넣기", checked: it.pick });
    box.addEventListener("change", () => {
      it.pick = box.checked;
      updatePicks();
    });
    rows.push(el("tr", {}, el("td", { class: "pick" }, box), el("td", { class: "path", text: it.path }), el("td", {}, tag(it.r)),
      el("td", { class: "num", text: fmt(it.r.sure) }), el("td", { class: "num", text: fmt(it.r.check) }), el("td", {}, explain(it.r))));
    memberRows(it.path, it.r, rows);
  }
  $("rows").replaceChildren(...rows);
  const names = { found: "개인정보가 있는 파일이", unread: "읽지 못한 문서가", all: "문서가", skipped: "건너뛴 파일이" };
  $("list-note").textContent = n ? "" : `${names[filter]} 없어요.`;
  updatePicks();
}

function updatePicks() {
  const n = items.filter((it) => it.pick).length;
  $("lock-n").textContent = fmt(n);
  $("pick-all").checked = n > 0 && n === items.filter((it) => wanted(it.r)).length;
}

// ---- saving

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

async function save(name, data, type, note) {
  const dl = await downloads();
  if (dl) {
    try {
      await dl.save({ filename: name, data });
    } catch (e) {
      const code = e && e.code;
      if (code === "declined") return;
      note.className = "note bad";
      note.textContent = code === "rate_limited" ? "저장 확인 창이 이미 떠 있어요. 잠시 뒤 다시 눌러 주세요."
        : "이 화면에서는 저장하지 못했어요. 단독판(piscan.html)을 내려받아 열면 바로 저장돼요." + (code ? ` (${code})` : "");
    }
    return;
  }
  const url = URL.createObjectURL(new Blob([data], { type }));
  const a = el("a", { href: url, download: name });
  document.body.append(a);
  a.click();
  a.remove();
  setTimeout(() => URL.revokeObjectURL(url), 10000);
}

function today() {
  const d = new Date();
  return `${d.getFullYear()}${String(d.getMonth() + 1).padStart(2, "0")}${String(d.getDate()).padStart(2, "0")}`;
}

async function saveReport() {
  const records = items.map(({ path, r }) => JSON.stringify(Object.assign({ path }, r))).join("\n") + "\n";
  const out = await call("report", enc.encode(records), "");
  const note = $("list-note");
  if (!out.meta.ok) {
    note.className = "note bad";
    note.textContent = "결과 엑셀을 만들지 못했어요. (" + out.meta.message + ")";
    return;
  }
  await save(`개인정보-점검결과-${today()}.xlsx`, out.data, "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet", note);
}

function u32(n) {
  const b = new Uint8Array(4);
  new DataView(b.buffer).setUint32(0, n, true);
  return b;
}

async function makeLock() {
  const note = $("lock-note");
  note.className = "note";
  const picked = items.filter((it) => it.pick);
  const pw = $("lock-pw").value;
  if (!picked.length) return (note.className = "note bad", note.textContent = "표에서 묶을 파일을 고르세요.");
  if (pw.length < 4) return (note.className = "note bad", note.textContent = "암호는 4자 이상으로 정하세요.");
  if (pw !== $("lock-pw2").value) return (note.className = "note bad", note.textContent = "두 암호가 달라요. 다시 넣어 주세요.");
  note.textContent = "묶는 중…";
  const parts = [];
  for (const it of picked) {
    const name = enc.encode(it.path);
    const t = new Uint8Array(8);
    new DataView(t.buffer).setBigUint64(0, BigInt(Math.max(0, Math.floor((it.file.lastModified || 0) / 1000))), true);
    const data = new Uint8Array(await it.file.arrayBuffer());
    parts.push(u32(name.length), name, t, u32(data.length), data);
  }
  const total = parts.reduce((a, p) => a + p.length, 0);
  const input = new Uint8Array(total);
  let o = 0;
  for (const p of parts) {
    input.set(p, o);
    o += p.length;
  }
  const seed = crypto.getRandomValues(new Uint8Array(64));
  const hex = [...seed].map((b) => b.toString(16).padStart(2, "0")).join("");
  const out = await call("lock", input, "password=" + encodeURIComponent(pw) + "&seed=" + hex);
  if (!out.meta.ok) {
    note.className = "note bad";
    note.textContent = out.meta.message;
    return;
  }
  note.className = "note good";
  note.textContent = `파일 ${fmt(out.meta.files)}개를 암호 ZIP으로 묶었어요(${fmt(out.meta.bytes)}바이트). 사본을 열어 확인한 뒤 원본은 직접 지우세요. 암호를 잊으면 아무도 열 수 없어요.`;
  await save(`개인정보-암호사본-${today()}.zip`, out.data, "application/zip", note);
}

async function retryLocked() {
  const pw = $("pw").value;
  const note = $("pw-note");
  if (!pw) {
    note.className = "note bad";
    note.textContent = "암호를 넣어 주세요.";
    return;
  }
  password = pw;
  const todo = items.filter((it) => lockedHere(it.r));
  let opened = 0;
  for (let i = 0; i < todo.length; i++) {
    setBusy(`암호로 다시 살펴보는 중… ${fmt(i)} / ${fmt(todo.length)} · ${todo[i].path}`);
    todo[i].r = await scanOne(todo[i]);
    if (!lockedHere(todo[i].r)) opened++;
    if (todo[i].r.sure > 0) todo[i].pick = true;
  }
  setBusy("");
  render(null);
  note.className = opened ? "note good" : "note bad";
  note.textContent = opened ? `암호로 ${fmt(opened)}개를 열었어요.` : "이 암호로 열린 문서가 없어요.";
}

function sampleFiles() {
  const list = JSON.parse(document.getElementById("sample").textContent);
  return list.map(({ name, b64 }) => {
    const bin = atob(b64);
    const b = new Uint8Array(bin.length);
    for (let i = 0; i < bin.length; i++) b[i] = bin.charCodeAt(i);
    return { path: name, file: new File([b], name.split("/").pop(), { lastModified: Date.UTC(2026, 2, 2) }) };
  });
}

function init() {
  const drop = $("drop");
  $("folder").addEventListener("change", (e) => scanAll(fromList(e.target.files)).finally(() => (e.target.value = "")));
  $("files").addEventListener("change", (e) => scanAll(fromList(e.target.files)).finally(() => (e.target.value = "")));
  for (const ev of ["dragenter", "dragover"]) {
    drop.addEventListener(ev, (e) => {
      e.preventDefault();
      drop.classList.add("over");
    });
  }
  for (const ev of ["dragleave", "drop"]) drop.addEventListener(ev, () => drop.classList.remove("over"));
  drop.addEventListener("drop", async (e) => {
    e.preventDefault();
    scanAll(await fromDrop(e.dataTransfer));
  });
  // Dropping a file anywhere else must not open it in the browser.
  window.addEventListener("dragover", (e) => e.preventDefault());
  window.addEventListener("drop", (e) => e.preventDefault());
  $("try").addEventListener("click", () => scanAll(sampleFiles()));
  for (const b of document.querySelectorAll("#tabs button")) {
    b.addEventListener("click", () => {
      filter = b.dataset.f;
      for (const x of document.querySelectorAll("#tabs button")) x.classList.toggle("on", x === b);
      renderRows();
    });
  }
  $("pick-all").addEventListener("change", (e) => {
    for (const it of items) if (wanted(it.r)) it.pick = e.target.checked;
    renderRows();
  });
  $("save").addEventListener("click", saveReport);
  $("lock").addEventListener("click", makeLock);
  $("pw-go").addEventListener("click", retryLocked);
  $("again").addEventListener("click", () => {
    show("report", false);
    window.scrollTo({ top: 0, behavior: "smooth" });
  });
  if (typeof DecompressionStream === "undefined") {
    fail("이 브라우저는 너무 오래되어 점검 엔진을 열지 못해요. 최신 크롬·엣지·사파리·파이어폭스에서 열어 주세요.");
    return;
  }
  startWorker();
  downloads();
  ready.catch((e) => fail("이 브라우저에서는 점검 엔진을 시작하지 못했어요. 최신 크롬·엣지·사파리·파이어폭스에서 열어 주세요. (" + e.message + ")"));
}

init();
