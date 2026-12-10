#!/usr/bin/env node
// Run every cspguard oracle case in Chromium and record the console
// messages devfacts csp_check reproduces.
//
//   node console.js [CASES [OUT]]
//     CASES  default ../../../crates/cspguard/tests/data/cases.jsonl
//     OUT    default ../../../crates/devfacts/tests/data/csp_console.jsonl
//   JOBS=n   parallel browser contexts (default 8)
//   ONLY=id,id,...  run only these cases and print the records (debugging)
//
// The page set-up is cspguard's oracle (research/cspguard/oracle.js): the same
// documents, the same answers to every request, no server. This copy records
// instead, one JSON line per case, in case order:
//   id       the case id
//   console  every console message of a violation ("Loading the script 'URL'
//            violates the following Content Security Policy directive: ...",
//            and the lone fallback note Chromium logs for a blocked eval()),
//            sorted
//   errors   what the page's JavaScript sees: the error message of a blocked
//            fetch() logged by the Fetch API, the EvalError of eval(), the
//            CompileError of WebAssembly.compile() and the exception of
//            new Worker() (sorted)
//   ran      as in cspguard's record: the inline code, eval or WebAssembly
//            ran, the style applied, the <base> took effect, the framed page
//            rendered; null when not observable
//   net      as in cspguard's record: the URLs Chromium requested (sorted)
//
// A load is set up as in cspguard's oracle: connect goes through fetch()
// unless via says xhr, eventsource or beacon (ws: and wss: URLs open a
// WebSocket); an object is <object data type="image/png"> serving a PNG
// unless mime gives the type attribute and the Content-Type ("" leaves the
// attribute out), or tag says embed.
//
// devfacts' own cases (crates/devfacts/tests/data/csp_extra.jsonl: fetch()
// and upgrade-insecure-requests, <object> documents) go the same way:
//   node console.js ../../../crates/devfacts/tests/data/csp_extra.jsonl \
//     ../../../crates/devfacts/tests/data/csp_extra_chromium.jsonl
//
// The same script checks devfacts' fixes: csp_fixed.jsonl holds the cases
// with the tool's fixes applied (tests/csp_oracle.rs writes it), and
//   node console.js ../../../crates/devfacts/tests/data/csp_fixed.jsonl \
//     ../../../crates/devfacts/tests/data/csp_fixed_chromium.jsonl
// records what Chromium did with them.
'use strict';
const fs = require('fs');
const path = require('path');
const { chromium } = require('playwright');

const HERE = __dirname;
const IN = process.argv[2] || path.join(HERE, '../../../crates/cspguard/tests/data/cases.jsonl');
const OUT = process.argv[3] || path.join(HERE, '../../../crates/devfacts/tests/data/csp_console.jsonl');
const JOBS = Number(process.env.JOBS || 8);
const ONLY = process.env.ONLY ? new Set(process.env.ONLY.split(',').map(Number)) : null;

const GIF = Buffer.from('R0lGODlhAQABAIAAAAAAAP///yH5BAEAAAAALAAAAAABAAEAAAIBRAA7', 'base64');
const PNG = Buffer.from(
  'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==',
  'base64',
);

function esc(s) {
  return s.replace(/&/g, '&amp;').replace(/"/g, '&quot;').replace(/</g, '&lt;').replace(/>/g, '&gt;');
}
function attr(name, v) {
  return v ? ` ${name}="${esc(v)}"` : '';
}

// Loads whose URL only exists at run time (blob:) or that scripts insert are
// done by act(); everything else is markup in the document.
function isDynamic(L) {
  return !!L.dynamic || L.url === 'blob:';
}

function documentFor(c) {
  const L = c.load;
  let head = '<!doctype html><html><head><meta charset="utf-8">';
  for (const m of c.meta) head += `<meta http-equiv="Content-Security-Policy" content="${esc(m)}">`;
  let body = '';
  const dyn = isDynamic(L);
  switch (L.kind) {
    case 'script':
      if (!dyn) body += `<script src="${esc(L.url)}"${attr('nonce', L.nonce)}${attr('integrity', L.integrity)}></script>`;
      break;
    case 'img':
      if (!dyn) body += `<img src="${esc(L.url)}">`;
      break;
    case 'frame':
      body += `<iframe src="${esc(L.url)}"></iframe>`;
      break;
    case 'style':
      if (!dyn) body += `<link rel="stylesheet" href="${esc(L.url)}"${attr('nonce', L.nonce)}>`;
      break;
    case 'object': {
      // mime: the type attribute and the Content-Type it is served with (a
      // PNG image by default); "" leaves the type attribute out (the server
      // still sends a PNG). tag embed uses <embed src>.
      const type = L.mime === '' ? '' : ` type="${esc(L.mime || 'image/png')}"`;
      if (L.tag === 'embed') body += `<embed src="${esc(L.url)}"${type}>`;
      else body += `<object data="${esc(L.url)}"${type}></object>`;
      break;
    }
    case 'inline-script':
      if (!dyn) body += `<script${attr('nonce', L.nonce)}${L.attrs || ''}>${L.content}</script>`;
      break;
    case 'inline-style':
      body += `<style${attr('nonce', L.nonce)}>${L.content}</style><div id="probe">x</div>`;
      break;
    case 'script-attr':
      body += `<button id="t" onclick="${esc(L.content)}">x</button>`;
      break;
    case 'style-attr':
      body += `<div id="probe" style="${esc(L.content)}">x</div>`;
      break;
    case 'javascript-url':
      body += `<a id="t" href="javascript:${esc(L.content)}">x</a>`;
      break;
    case 'base':
      head += `<base href="${esc(L.url)}">`;
      break;
    case 'form':
      body += `<form id="f" method="post" action="${esc(L.url)}"><input name="a" value="1"></form>`;
      break;
    case 'framed':
      body += '<p id="framed">framed</p>';
      break;
  }
  return head + '</head><body>' + body + '</body></html>';
}

// Runs in the page (main world, outside CSP) after load. Starts the load in
// a task of its own so that eval and friends are checked against the policy.
function act(L) {
  setTimeout(() => {
    let url = L.url;
    if (url === 'blob:') {
      const type = L.kind === 'img' ? 'image/gif' : L.kind === 'style' ? 'text/css' : 'text/javascript';
      url = URL.createObjectURL(new Blob(['1'], { type }));
    }
    const insert = (tag, props) => {
      const e = document.createElement(tag);
      for (const [k, v] of Object.entries(props)) if (v) e.setAttribute(k, v);
      (tag === 'script' || tag === 'link' ? document.head : document.body).append(e);
      return e;
    };
    switch (L.kind) {
      case 'script':
        if (L.dynamic || L.url === 'blob:') insert('script', { src: url, nonce: L.nonce, integrity: L.integrity });
        break;
      case 'img':
        if (L.url === 'blob:') insert('img', { src: url });
        break;
      case 'style':
        if (L.url === 'blob:') insert('link', { rel: 'stylesheet', href: url });
        break;
      case 'inline-script':
        if (L.dynamic) {
          const s = document.createElement('script');
          if (L.nonce) s.setAttribute('nonce', L.nonce);
          s.textContent = L.content;
          document.head.append(s);
        }
        break;
      case 'connect':
        // via: fetch (default), xhr, eventsource or beacon.
        if (/^wss?:/.test(url)) {
          try {
            new WebSocket(url);
          } catch (e) {}
        } else if (L.via === 'xhr') {
          try {
            const x = new XMLHttpRequest();
            x.open('GET', url);
            x.send();
          } catch (e) {}
        } else if (L.via === 'eventsource') {
          try {
            new EventSource(url);
          } catch (e) {}
        } else if (L.via === 'beacon') {
          try {
            navigator.sendBeacon(url, 'x');
          } catch (e) {}
        } else {
          fetch(url, { mode: 'no-cors' }).catch(() => {});
        }
        break;
      case 'font':
        new FontFace('f', `url("${url}")`).load().catch(() => {});
        break;
      case 'media': {
        const v = document.createElement('video');
        v.preload = 'auto';
        v.src = url;
        document.body.append(v);
        break;
      }
      case 'eval':
        try {
          eval('window.__ran = 1');
        } catch (e) {
          window.__err = `${e.name}: ${e.message}`;
        }
        break;
      case 'wasm':
        WebAssembly.compile(new Uint8Array([0, 97, 115, 109, 1, 0, 0, 0])).then(
          () => {
            window.__ran = 1;
          },
          (e) => {
            window.__err = `${e.name}: ${e.message}`;
          },
        );
        break;
      case 'worker':
        try {
          new Worker(url);
        } catch (e) {
          window.__err = `${e.name}: ${e.message}`;
        }
        break;
      case 'script-attr':
      case 'javascript-url':
        document.getElementById('t').click();
        break;
      case 'form':
        document.getElementById('f').submit();
        break;
    }
  }, 0);
}

function observe(L) {
  switch (L.kind) {
    case 'inline-script':
    case 'script-attr':
    case 'javascript-url':
    case 'eval':
    case 'wasm':
      return window.__ran === 1;
    case 'inline-style':
    case 'style-attr':
      return getComputedStyle(document.getElementById('probe')).color === 'rgb(1, 2, 3)';
    case 'base':
      return document.baseURI === new URL(L.url).href;
    default:
      return null;
  }
}

function responseFor(kind, L) {
  if (kind === 'object' && L.mime && L.mime !== 'image/png') {
    const svg = L.mime === 'image/svg+xml';
    return { contentType: L.mime, body: svg ? '<svg xmlns="http://www.w3.org/2000/svg"/>' : '<!doctype html><p>object</p>' };
  }
  switch (kind) {
    case 'script':
    case 'worker':
      return { contentType: 'text/javascript', body: 'window.__ran = 1' };
    case 'style':
      return { contentType: 'text/css', body: '' };
    case 'img':
      return { contentType: 'image/gif', body: GIF };
    case 'object':
      return { contentType: 'image/png', body: PNG };
    case 'font':
      return { contentType: 'font/woff2', body: 'wOF2' };
    case 'media':
      return { contentType: 'video/mp4', body: '' };
    case 'frame':
      return { contentType: 'text/html', body: '<!doctype html><p>frame</p>' };
    case 'form':
      return { status: 204, body: '' };
    default:
      return { contentType: 'text/plain', body: 'ok', headers: { 'access-control-allow-origin': '*' } };
  }
}

function headersFor(c) {
  const h = { 'content-type': 'text/html; charset=utf-8' };
  // Playwright cannot send a header twice; several values are one
  // comma-joined field, which is the same thing (RFC 9110 5.3).
  if (c.csp.length) h['content-security-policy'] = c.csp.join(', ');
  if (c.ro.length) h['content-security-policy-report-only'] = c.ro.join(', ');
  return h;
}

// Chromium 158 logs one console message per violation: "Loading the image
// 'URL' violates the following Content Security Policy directive: "img-src
// 'none'". ..." (inline checks quote the directive with ' instead of ",
// report-only ones say so). A blocked eval() logs nothing: the EvalError
// carries the message.
const VIOLATION = /violates the following (report-only )?Content Security Policy directive/;
// Error messages of the blocked API itself repeat the violation.
const ECHO = /^(Fetch API cannot load|Refused to )/;
// A blocked eval() logs only the fallback note; the rest is the EvalError's.
const NOTE = /^ Note that '[a-z-]+' was not explicitly set/;
// blob: URLs get a random UUID; the record uses the fixed one the tests use.
const fixedBlob = (t) =>
  t.replace(/(blob:[^'"\s]*?\/)[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}/g, '$100000000-0000-4000-8000-000000000000');

function opOf(text) {
  const m = /Content Security Policy directive(?: because .*? source of script)?:? ["']([^"'\s]*)/.exec(text);
  return (/report-only/.test(text) ? 'report:' : 'enforce:') + (m ? m[1].toLowerCase() : '?');
}

async function runCase(ctx, state, c) {
  const L = c.load;
  state.case = c;
  state.net = new Set();
  state.events = [];
  state.logs = [];
  state.changed = Date.now();
  const page = await ctx.newPage();
  // A WebSocket that passed the policy check is created (and then fails to
  // connect: there is no server). Playwright's routeWebSocket is not used: it
  // replaces the WebSocket constructor in the page, which skips CSP.
  page.on('websocket', (ws) => {
    state.net.add(ws.url());
    state.changed = Date.now();
  });
  const cdp = await ctx.newCDPSession(page);
  cdp.on('Log.entryAdded', (e) => {
    state.logs.push(e.entry.text);
    state.changed = Date.now();
  });
  await cdp.send('Log.enable');
  const start = L.kind === 'framed' ? L.parent : c.page;
  try {
    await page.goto(start, { waitUntil: 'load', timeout: 10000 });
  } catch (e) {
    // A blocked frame or a 204 can abort; the state still says what happened.
  }
  if (L.kind !== 'framed') await page.evaluate(act, L).catch(() => {});
  const t0 = Date.now();
  for (;;) {
    await page.waitForTimeout(40);
    const now = Date.now();
    if (now - t0 > 3000) break;
    if (now - t0 > 250 && now - state.changed > 200) break;
  }
  const err = L.kind === 'framed' ? null : await page.evaluate(() => window.__err || null).catch(() => null);
  let ran = null;
  let fu;
  if (L.kind === 'framed') {
    const f = page.frames().find((fr) => fr !== page.mainFrame());
    ran = false;
    if (f) {
      fu = f.url();
      ran = await f.evaluate(() => !!document.getElementById('framed')).catch(() => false);
    }
  } else {
    ran = await page.evaluate(observe, L).catch(() => null);
    if (L.kind === 'frame') {
      const f = page.frames().find((fr) => fr !== page.mainFrame());
      fu = f ? f.url() : null;
    }
  }
  await cdp.detach().catch(() => {});
  await page.close();
  const v = state.events
    .map((e) => JSON.stringify(e))
    .sort()
    .map((s) => JSON.parse(s));
  const ops = state.logs.filter((t) => VIOLATION.test(t)).map(opOf).sort();
  const warn = [
    ...new Set(state.logs.filter((t) => !VIOLATION.test(t) && !ECHO.test(t) && /Content.Security.Policy/i.test(t))),
  ].sort();
  if (process.env.DEBUG) console.error(c.id, state.logs);
  const console_ = state.logs.filter((t) => VIOLATION.test(t) || NOTE.test(t)).map(fixedBlob).sort();
  const errors = state.logs.filter((t) => ECHO.test(t)).map(fixedBlob);
  if (err) errors.push(fixedBlob(err));
  return { id: c.id, console: console_, errors: errors.sort(), ran, net: [...state.net].map(fixedBlob).sort() };
}

async function worker(browser, queue, results) {
  const ctx = await browser.newContext({ serviceWorkers: 'block' });
  const state = { case: null, net: new Set(), events: [], logs: [], changed: 0 };
  await ctx.exposeBinding('__cspv', (_src, e) => {
    state.events.push(e);
    state.changed = Date.now();
  });
  await ctx.addInitScript(() => {
    const send = window.__cspv;
    window.addEventListener(
      'securitypolicyviolation',
      (e) => send({ d: e.disposition, e: e.effectiveDirective, p: e.originalPolicy, b: e.blockedURI }),
      true,
    );
  });
  // Playwright does not route the request a fulfilled redirect leads to; it
  // goes to the (disabled) network and fails, but its request event shows
  // that Chromium followed the redirect, which it does only if the policy
  // allows the target.
  ctx.on('request', (req) => {
    if (req.redirectedFrom()) {
      state.net.add(req.url());
      state.changed = Date.now();
    }
  });
  await ctx.route('**/*', (route) => {
    const c = state.case;
    const req = route.request();
    const url = req.url();
    const L = c.load;
    const mainNav = req.isNavigationRequest() && req.frame() === req.frame().page().mainFrame();
    if (mainNav && L.kind === 'framed' && url === L.parent) {
      return route.fulfill({ status: 200, contentType: 'text/html', body: `<!doctype html><iframe src="${esc(c.page)}"></iframe>` });
    }
    if ((mainNav && L.kind !== 'framed' && url === c.page) || (L.kind === 'framed' && url === c.page)) {
      return route.fulfill({ status: 200, headers: headersFor(c), body: documentFor(c) });
    }
    if (url.endsWith('/favicon.ico')) return route.fulfill({ status: 404, body: '' });
    // Violation reports (report-uri) are not loads of the case.
    if (req.method() === 'POST' && req.headers()['content-type'] === 'application/csp-report') return route.fulfill({ status: 204, body: '' });
    state.net.add(url);
    state.changed = Date.now();
    if (L.redirect && url === L.url) {
      return route.fulfill({ status: 302, headers: { location: L.redirect }, body: '' });
    }
    const r = responseFor(L.kind, L);
    return route.fulfill({ status: r.status || 200, contentType: r.contentType, headers: r.headers, body: r.body });
  });
  for (;;) {
    const c = queue.shift();
    if (!c) break;
    results[c.id] = await runCase(ctx, state, c);
  }
  await ctx.close();
}

async function main() {
  let cases = fs
    .readFileSync(IN, 'utf8')
    .split('\n')
    .filter(Boolean)
    .map((l) => JSON.parse(l));
  if (ONLY) cases = cases.filter((c) => ONLY.has(c.id));
  const browser = await chromium.launch({
    // One renderer for the whole page, so the page's DevTools session sees
    // every console message (site isolation changes no CSP decision).
    // Nothing leaves the machine: requests Playwright does not answer fail
    // at name resolution.
    args: [
      '--disable-site-isolation-trials',
      '--disable-features=IsolateOrigins,site-per-process',
      '--no-proxy-server',
      '--host-resolver-rules=MAP * ~NOTFOUND',
    ],
  });
  const version = browser.version();
  const queue = cases.slice();
  const results = {};
  const t0 = Date.now();
  await Promise.all(Array.from({ length: Math.min(JOBS, cases.length) }, () => worker(browser, queue, results)));
  await browser.close();
  const lines = cases.map((c) => JSON.stringify(results[c.id]));
  if (ONLY) {
    for (const l of lines) console.log(l);
  } else {
    fs.writeFileSync(OUT, lines.join('\n') + '\n');
  }
  console.error(`chromium ${version}: ${cases.length} cases in ${((Date.now() - t0) / 1000).toFixed(1)} s`);
}

main().catch((e) => {
  console.error(e);
  process.exit(1);
});
