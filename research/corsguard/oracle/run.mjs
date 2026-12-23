// Oracle: run every corsguard corpus case through Chromium (the program that
// ORACLE_CHROMIUM_PATH names, or Playwright's own when it is not set) and
// record what the browser did.
//
//   node run.mjs CORPUS.jsonl OUT.jsonl
//
// Five local servers stand in for five origins (fixed ports, overridable with
// CORSGUARD_PORT_BASE): A serves the page, B and C are cross-origin targets,
// D serves a page that Chromium is told lives in the public address space
// (--ip-address-space-overrides), so requests from it to B are Local Network
// Access requests; E is the same as D under a host name (public.test, mapped
// to 127.0.0.1), so its page is not a secure context. The servers speak raw HTTP/1.1 over TCP so every response
// header goes out byte for byte as the case says (duplicates, odd spacing).
//
// A case (one JSON object per line, see gen.py) names the page ("A", "null"
// for a sandboxed page with an opaque origin, "D" for the public page), the
// fetch() arguments, and per hop the preflight and actual responses. Hop k
// lives at /c/<id>/<k> on the origin the previous hop's Location points to.
// "{A}".."{E}" in URLs and header values stand for the origins.
//
// The record (one JSON object per line, in corpus order) holds, per case:
//   requests  every request the servers saw for the case, in order:
//             [method, hop, Origin, Access-Control-Request-Method,
//              Access-Control-Request-Headers] (null when absent)
//   sent      for each request header the case sets, the value the server
//             received on the first non-OPTIONS request (null when absent)
//   result    ["ok", status, [readable header names]] or ["error", message]
//   console   Chromium's CORS console message for the case, origins put back
//             as placeholders, or null
//   second    the same, for the follow-up fetch of a "repeat" case
import { createRequire } from 'node:module';
import { readFileSync, writeFileSync } from 'node:fs';
import net from 'node:net';
const require = createRequire(import.meta.url);
const { chromium } = require('playwright');

const [corpusPath, outPath] = process.argv.slice(2);
const cases = readFileSync(corpusPath, 'utf8').split('\n').filter(Boolean).map((l) => JSON.parse(l));
const base = +(process.env.CORSGUARD_PORT_BASE || 47801);
const ORIGINS = { A: base, B: base + 1, C: base + 2, D: base + 3, E: base + 4 };
// E is a name, not an IP literal: its page is not a secure context.
const HOST = { A: '127.0.0.1', B: '127.0.0.1', C: '127.0.0.1', D: '127.0.0.1', E: 'public.test' };
const origin = (k) => `http://${HOST[k]}:${ORIGINS[k]}`;
const subst = (s) => s.replace(/\{([ABCDE])\}/g, (_, k) => origin(k)).replace(/\{p([ABCDE])\}/g, (_, k) => String(ORIGINS[k]));
const unsubst = (s) => {
  for (const k of 'ABCDE') s = s.split(origin(k)).join(`{${k}}`);
  for (const k of 'ABCDE') s = s.split(`${HOST[k]}:${ORIGINS[k]}`).join(`${HOST[k]}:{p${k}}`);
  return s;
};
const byId = new Map(cases.map((c) => [c.id, c]));
const seen = new Map(cases.map((c) => [c.id, []]));
const sentValues = new Map();
const REASON = { 200: 'OK', 204: 'No Content', 301: 'Moved Permanently', 302: 'Found', 303: 'See Other', 307: 'Temporary Redirect', 308: 'Permanent Redirect', 404: 'Not Found', 500: 'Internal Server Error' };

function respond(ex, method) {
  let len = 0;
  const lines = [`HTTP/1.1 ${ex.status} ${REASON[ex.status] || 'X'}`];
  for (const [n, v] of ex.headers) {
    if (n.toLowerCase() === 'content-length') len = +v;
    lines.push(`${n}:${v === '' ? '' : ' '}${subst(v)}`);
  }
  const noBody = method === 'HEAD' || ex.status === 204 || ex.status === 304;
  return Buffer.from(lines.join('\r\n') + '\r\n\r\n' + (noBody ? '' : 'x'.repeat(len)), 'latin1');
}

function handle(port, method, path, headers) {
  const page = Object.entries(ORIGINS).find(([, p]) => p === port)[0];
  if (path === '/page') return Buffer.from('HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: 9\r\n\r\n<p>ok</p>');
  if (path === '/sandbox') return Buffer.from('HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Security-Policy: sandbox allow-scripts\r\nContent-Length: 9\r\n\r\n<p>ok</p>');
  const m = /^\/c\/([^/]+)\/(\d+)$/.exec(path);
  const c = m && byId.get(m[1]);
  if (!c) return Buffer.from('HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n');
  const hop = +m[2];
  const h = (n) => { const e = headers.find((x) => x[0] === n); return e ? unsubst(e[1]) : null; };
  seen.get(c.id).push([method, hop, h('origin'), h('access-control-request-method'), h('access-control-request-headers'), page]);
  if (!(method === 'OPTIONS' && h('access-control-request-method') !== null) && !sentValues.has(c.id)) {
    const names = [...new Set([...(c.headers || []).map(([n]) => n.toLowerCase()), 'content-type'])].sort();
    // FormData boundaries are random; the record keeps their shape only, so
    // two runs of the oracle produce the same bytes.
    const canon = (v) => v && v.replace(/(----WebKitFormBoundary)[A-Za-z0-9]{16}/g, '$1xxxxxxxxxxxxxxxx');
    sentValues.set(c.id, Object.fromEntries(names.map((n) => [n, canon(h(n))])));
  }
  const spec = c.hops[hop] || {};
  // A preflight is an OPTIONS request with Access-Control-Request-Method (a
  // page's own OPTIONS request is answered with the hop's response).
  const isPreflight = method === 'OPTIONS' && h('access-control-request-method') !== null;
  const ex = isPreflight ? spec.preflight : spec.response;
  if (!ex) return Buffer.from('HTTP/1.1 599 Unexpected\r\nContent-Length: 0\r\n\r\n');
  return respond(ex, method);
}

function serve(port) {
  const s = net.createServer((sock) => {
    let buf = Buffer.alloc(0);
    sock.on('data', (d) => {
      buf = Buffer.concat([buf, d]);
      for (;;) {
        const end = buf.indexOf('\r\n\r\n');
        if (end < 0) return;
        const lines = buf.subarray(0, end).toString('latin1').split('\r\n');
        const [method, path] = lines[0].split(' ');
        const headers = lines.slice(1).map((l) => { const i = l.indexOf(':'); return [l.slice(0, i).toLowerCase(), l.slice(i + 1).replace(/^[ \t]+|[ \t]+$/g, '')]; });
        const cl = +((headers.find((x) => x[0] === 'content-length') || [0, 0])[1]);
        if (buf.length < end + 4 + cl) return;
        buf = buf.subarray(end + 4 + cl);
        sock.write(handle(port, method, path, headers));
      }
    });
    sock.on('error', () => {});
  });
  return new Promise((ok, fail) => { s.once('error', fail); s.listen(port, '127.0.0.1', () => ok(s)); });
}

const servers = await Promise.all(Object.values(ORIGINS).map(serve));
// The full Chromium build (Playwright's default headless shell lacks the
// //chrome layer, and with it Chrome's network-context defaults: there `*` in
// Access-Control-Allow-Headers also covers Authorization). CORSGUARD_BROWSER=shell
// runs the headless shell instead, to see those differences.
const shell = process.env.CORSGUARD_BROWSER === 'shell';
const browser = await chromium.launch({
  ...(shell ? {} : { channel: 'chromium' }),
  ...(process.env.ORACLE_CHROMIUM_PATH ? { executablePath: process.env.ORACLE_CHROMIUM_PATH } : {}),
  args: [
    `--ip-address-space-overrides=127.0.0.1:${ORIGINS.D}=public,127.0.0.1:${ORIGINS.E}=public`,
    '--host-resolver-rules=MAP public.test 127.0.0.1',
  ],
});
const consoleBy = new Map();

async function openPage(path, k, grant) {
  const ctx = await browser.newContext();
  if (grant) await ctx.grantPermissions(['local-network-access']);
  const page = await ctx.newPage();
  const cdp = await ctx.newCDPSession(page);
  cdp.on('Log.entryAdded', ({ entry }) => {
    const m = /^Access to fetch at '[^']*\/c\/([^/']+)\/\d+'/.exec(entry.text);
    if (!m) return;
    const list = consoleBy.get(m[1]) || [];
    list.push(unsubst(entry.text));
    consoleBy.set(m[1], list);
  });
  await cdp.send('Log.enable');
  await page.goto(`${origin(k)}${path}`);
  return { ctx, page };
}

// Runs in the page: one fetch per request description, all of a batch at once.
const runBatch = async (reqs) => {
  const one = async (r) => {
    const headers = new Headers();
    try {
      for (const [n, v] of r.headers) headers.append(n, v);
      const init = { method: r.method, headers, credentials: r.credentials, mode: 'cors' };
      const b = r.body;
      if (b === 'text') init.body = 'x';
      else if (b === 'urlencoded') init.body = new URLSearchParams('a=1');
      else if (b === 'formdata') { const f = new FormData(); f.append('a', '1'); init.body = f; }
      else if (b && b.startsWith('blob:')) init.body = new Blob(['x'], { type: b.slice(5) });
      else if (b === 'arraybuffer') init.body = new ArrayBuffer(1);
      const res = await fetch(r.url, init);
      await res.arrayBuffer();
      return ['ok', res.status, [...res.headers.keys()]];
    } catch (e) {
      return ['error', `${e.name}: ${e.message}`];
    }
  };
  const out = [];
  for (const r of reqs) {
    const first = await one(r);
    out.push(r.second ? [first, await one(r.second)] : [first]);
  }
  return out;
};

const pages = {
  A: await openPage('/page', 'A', false),
  null: await openPage('/sandbox', 'A', false),
  D: await openPage('/page', 'D', false),
  'D+': await openPage('/page', 'D', true),
  E: await openPage('/page', 'E', false),
};

const toReq = (c, r) => ({ url: subst(r.url), method: r.method, headers: (r.headers || []).map(([n, v]) => [n, subst(v)]), credentials: r.credentials, body: r.body });
const results = new Map();
const groups = {};
for (const c of cases) (groups[c.page] ||= []).push(c);
const BATCH = 24;
for (const [pg, list] of Object.entries(groups)) {
  const { page } = pages[pg];
  for (let i = 0; i < list.length; i += BATCH) {
    const chunk = list.slice(i, i + BATCH);
    // Cases in a batch run one after another inside the page, so the
    // preflight cache of a "repeat" case is not disturbed by its neighbours
    // (every case has its own URLs anyway).
    const res = await page.evaluate(runBatch, chunk.map((c) => ({ ...toReq(c, c), second: c.second ? toReq(c, { ...c.second, url: c.url }) : null })));
    chunk.forEach((c, j) => results.set(c.id, res[j]));
  }
}
await new Promise((r) => setTimeout(r, 1000));

const version = (shell ? 'headless-shell ' : '') + browser.version();
const lines = [JSON.stringify({ chromium: version })];
for (const c of cases) {
  const res = results.get(c.id);
  const reqs = seen.get(c.id);
  // Console messages arrive in fetch order; only a fetch that failed with
  // "Failed to fetch" can have one.
  const msgs = [...(consoleBy.get(c.id) || [])];
  const take = (r) => (r[0] === 'error' && r[1] === 'TypeError: Failed to fetch' && msgs.length ? msgs.shift() : null);
  const fix = (r) => r.map((x) => (typeof x === 'string' ? unsubst(x) : x));
  const rec = { id: c.id, requests: reqs.map((r) => r.slice(0, 5)), sent: sentValues.get(c.id) || null, result: fix(res[0]), console: take(res[0]) };
  if (c.second) {
    rec.second = { result: fix(res[1]), console: take(res[1]) };
  }
  if (msgs.length) rec.extra_console = msgs;
  lines.push(JSON.stringify(rec));
}
writeFileSync(outPath, lines.join('\n') + '\n');
await browser.close();
for (const s of servers) s.close();
console.error(`corsguard oracle: ${cases.length} cases through Chromium ${version}`);
process.exit(0);
