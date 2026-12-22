// Oracle: run the representative cache cases (cases.jsonl, from cases.py)
// through Chromium (the program that ORACLE_CHROMIUM_PATH names, or Playwright's
// own when it is not set) and record what its HTTP cache did.
//
//   node run.mjs cases.jsonl OUT.jsonl
//
// A local server (raw HTTP/1.1 over TCP, so every header goes out exactly as
// the case says, and no Date is added unless the case has one) serves case
// <id> at /c/<id>. Date placeholders ({date}, {date-1200}, {date+600:rfc850},
// see cases.py) are filled in when the server answers, from its own clock.
// Every answer is a full 200-class response whose body is the request count for
// the case ("1", then "2"), so a conditional request is never answered 304.
//
// The page fetch()es each URL twice with the case's request headers
// (redirect: "manual", so a 301 is not followed), one case after another, then
// waits a second for background revalidations. The record (one JSON object
// per line after the version line, in case order) holds:
//   requests  how many requests reached the server for the case
//   body      the second fetch's body: "1" when it came from the cache
//   inm, ims  If-None-Match / If-Modified-Since of the second request, or
//             null; an If-Modified-Since equal to the first response's
//             Last-Modified is written as "{last-modified}"
//   outcome   fresh (1 request), stale-while-revalidate (2 requests, body
//             "1"), validate (2 requests, conditional), forward (2 requests,
//             unconditional)
//   field     for a case that names one (`field`), that response header as
//             the page saw it on the first and on the second fetch (null when
//             absent)
import { createRequire } from 'node:module';
import { readFileSync, writeFileSync } from 'node:fs';
import net from 'node:net';
const require = createRequire(import.meta.url);
const { chromium } = require('playwright');

const [casesPath, outPath] = process.argv.slice(2);
const cases = readFileSync(casesPath, 'utf8').split('\n').filter(Boolean).map((l) => JSON.parse(l));
const port = +(process.env.HTTPCACHE_PORT || 47831);
const origin = `http://127.0.0.1:${port}`;
const byId = new Map(cases.map((c) => [c.id, c]));
const seen = new Map(cases.map((c) => [c.id, []]));
const lastModified = new Map();

const DAYS = ['Sun', 'Mon', 'Tue', 'Wed', 'Thu', 'Fri', 'Sat'];
const LONG = ['Sunday', 'Monday', 'Tuesday', 'Wednesday', 'Thursday', 'Friday', 'Saturday'];
const MONTHS = ['Jan', 'Feb', 'Mar', 'Apr', 'May', 'Jun', 'Jul', 'Aug', 'Sep', 'Oct', 'Nov', 'Dec'];
const p2 = (n) => String(n).padStart(2, '0');
function fmt(t, kind) {
  const d = new Date(t * 1000);
  const [Y, M, D, h, m, s, w] = [d.getUTCFullYear(), d.getUTCMonth(), d.getUTCDate(), d.getUTCHours(), d.getUTCMinutes(), d.getUTCSeconds(), d.getUTCDay()];
  const time = `${p2(h)}:${p2(m)}:${p2(s)}`;
  const imf = `${DAYS[w]}, ${p2(D)} ${MONTHS[M]} ${Y} ${time}`;
  switch (kind || 'imf') {
    case 'imf': return `${imf} GMT`;
    case 'rfc850': return `${LONG[w]}, ${p2(D)}-${MONTHS[M]}-${p2(Y % 100)} ${time} GMT`;
    case 'asctime': return `${DAYS[w]} ${MONTHS[M]} ${String(D).padStart(2, ' ')} ${time} ${Y}`;
    case 'plus0000': return `${imf} +0000`;
    case 'utc': return `${imf} UTC`;
    case 'lower': return `${imf} GMT`.toLowerCase();
    case 'iso': return `${Y}-${p2(M + 1)}-${p2(D)}T${time}Z`;
    default: throw new Error(`unknown date format ${kind}`);
  }
}
const fill = (v, now) => v.replace(/\{date(?:([+-]\d+))?(?::([a-z0-9]+))?\}/g, (_, off, kind) => fmt(now + (+off || 0), kind));

function handle(method, path, headers) {
  const m = /^\/c\/([^/?]+)$/.exec(path);
  const c = m && byId.get(m[1]);
  if (path === '/page') return Buffer.from('HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nCache-Control: no-store\r\nContent-Length: 9\r\n\r\n<p>ok</p>');
  if (!c) return Buffer.from('HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nCache-Control: no-store\r\n\r\n');
  const h = (n) => { const e = headers.find((x) => x[0] === n); return e ? e[1] : null; };
  const list = seen.get(c.id);
  list.push({ method, inm: h('if-none-match'), ims: h('if-modified-since') });
  const now = Math.floor(Date.now() / 1000);
  const body = String(list.length);
  const lines = [`HTTP/1.1 ${c.response.status} X`];
  for (const [n, v] of c.response.headers) {
    const filled = fill(v, now);
    if (list.length === 1 && n.toLowerCase() === 'last-modified') lastModified.set(c.id, filled);
    lines.push(`${n}: ${filled}`);
  }
  lines.push(`Content-Length: ${body.length}`, 'Content-Type: text/plain');
  return Buffer.from(lines.join('\r\n') + '\r\n\r\n' + (method === 'HEAD' ? '' : body), 'latin1');
}

const server = net.createServer((sock) => {
  let buf = Buffer.alloc(0);
  sock.on('data', (d) => {
    buf = Buffer.concat([buf, d]);
    for (;;) {
      const end = buf.indexOf('\r\n\r\n');
      if (end < 0) return;
      const lines = buf.subarray(0, end).toString('latin1').split('\r\n');
      const [method, path] = lines[0].split(' ');
      const headers = lines.slice(1).map((l) => { const i = l.indexOf(':'); return [l.slice(0, i).toLowerCase(), l.slice(i + 1).trim()]; });
      const cl = +((headers.find((x) => x[0] === 'content-length') || [0, 0])[1]);
      if (buf.length < end + 4 + cl) return;
      buf = buf.subarray(end + 4 + cl);
      sock.write(handle(method, path, headers));
    }
  });
  sock.on('error', () => {});
});
await new Promise((ok, fail) => { server.once('error', fail); server.listen(port, '127.0.0.1', ok); });

// The full Chromium build, as for corsguard (research/corsguard/oracle/run.mjs).
const browser = await chromium.launch({
  channel: 'chromium',
  ...(process.env.ORACLE_CHROMIUM_PATH ? { executablePath: process.env.ORACLE_CHROMIUM_PATH } : {}),
});
const ctx = await browser.newContext();
const page = await ctx.newPage();
await page.goto(`${origin}/page`);

const bodies = await page.evaluate(async (list) => {
  const out = [];
  for (const c of list) {
    const go = async (r) => {
      const init = { method: r.method, headers: r.headers, redirect: 'manual' };
      if (r.method === 'POST') init.body = 'x';
      const res = await fetch(`/c/${c.id}`, init);
      if (res.type === 'opaqueredirect') return ['redirect', null];
      return [await res.text(), c.field ? res.headers.get(c.field) : null];
    };
    const first = await go(c.request);
    const second = await go(c.next);
    out.push([second[0], c.field ? [first[1], second[1]] : null]);
  }
  return out;
}, cases.map((c) => ({ id: c.id, request: c.request, next: c.next, field: c.field })));
await new Promise((r) => setTimeout(r, 1000));

const lines = [JSON.stringify({ chromium: browser.version() })];
cases.forEach((c, i) => {
  const reqs = seen.get(c.id);
  const second = reqs[1] || { inm: null, ims: null };
  const ims = second.ims !== null && second.ims === lastModified.get(c.id) ? '{last-modified}' : second.ims;
  let [body, field] = bodies[i];
  // A redirect's body is not readable; what matters is whether the second
  // fetch reached the server.
  if (body === 'redirect') body = reqs.length === 1 ? '1' : '2';
  const outcome = reqs.length === 1 ? 'fresh' : body === '1' ? 'stale-while-revalidate' : second.inm !== null || second.ims !== null ? 'validate' : 'forward';
  const rec = { id: c.id, requests: reqs.length, body, inm: second.inm, ims, outcome };
  if (c.field) rec.field = field;
  lines.push(JSON.stringify(rec));
});
writeFileSync(outPath, lines.join('\n') + '\n');
await browser.close();
server.close();
console.log(`run.mjs: ${cases.length} cases through Chromium ${lines[0]}`);
