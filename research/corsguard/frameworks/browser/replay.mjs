// Replay recorded framework responses to Playwright Chromium.
//
//   node replay.mjs <input.json> <output.json>
//
// input.json (written by replay.py): {"cases": [{"i", "origin", "kind": "actual"|"preflight",
//   "fetch": {"method", "headers", "credentials", "body"?}, "status", "headers": [[name, value], ...]}]}
//
// Every host resolves to 127.0.0.1. Pages are served at the case's origin
// (https on 443, http on 80, self-signed certificate ignored); the API is
// https://api.example/c/<i>. For a "preflight" case the OPTIONS response is the
// recorded one and the actual request gets a permissive answer, so the fetch
// succeeds exactly when the preflight passed. For an "actual" case it is the
// other way round. Origin "null" runs in a sandboxed iframe.
import { createRequire } from 'node:module';
import { execFileSync } from 'node:child_process';
import fs from 'node:fs';
import http from 'node:http';
import https from 'node:https';
import os from 'node:os';
import path from 'node:path';

const require = createRequire(import.meta.url);
const { chromium } = require('playwright');

const input = JSON.parse(fs.readFileSync(process.argv[2], 'utf8'));
const cases = new Map(input.cases.map((c) => [c.i, c]));

function permissive(req, res) {
  const h = {
    'Access-Control-Allow-Origin': req.headers.origin || '*',
    'Access-Control-Allow-Credentials': 'true',
    'Content-Type': 'text/plain',
  };
  if (req.method === 'OPTIONS') {
    if (req.headers['access-control-request-method']) h['Access-Control-Allow-Methods'] = req.headers['access-control-request-method'];
    if (req.headers['access-control-request-headers']) h['Access-Control-Allow-Headers'] = req.headers['access-control-request-headers'];
    res.writeHead(204, h);
    return res.end();
  }
  res.writeHead(200, h);
  res.end('ok');
}

function recorded(c, req, res) {
  if (c.status === 'no-response') {
    req.socket.destroy();
    return;
  }
  const grouped = {};
  for (const [k, v] of c.headers) (grouped[k] ||= []).push(v);
  res.statusCode = c.status;
  for (const [k, vs] of Object.entries(grouped)) res.setHeader(k, vs.length === 1 ? vs[0] : vs);
  if (req.method !== 'OPTIONS') res.setHeader('X-Total-Count', '5');
  res.setHeader('Content-Type', 'text/plain');
  res.end(req.method === 'OPTIONS' ? '' : 'ok');
}

function handler(req, res) {
  const host = (req.headers.host || '').split(':')[0];
  if (host !== 'api.example') {
    res.writeHead(200, { 'Content-Type': 'text/html' });
    return res.end('<!doctype html><title>page</title>');
  }
  const m = /^\/c\/(\d+)$/.exec(req.url);
  const c = m && cases.get(Number(m[1]));
  if (!c) {
    res.writeHead(404);
    return res.end();
  }
  req.resume();
  const isPreflight = req.method === 'OPTIONS';
  if ((c.kind === 'preflight') === isPreflight) return recorded(c, req, res);
  return permissive(req, res);
}

const tmp = fs.mkdtempSync(path.join(os.tmpdir(), 'cors-replay-'));
execFileSync('openssl', ['req', '-x509', '-newkey', 'rsa:2048', '-nodes', '-days', '2', '-subj', '/CN=api.example',
  '-keyout', path.join(tmp, 'key.pem'), '-out', path.join(tmp, 'cert.pem')], { stdio: 'ignore' });
const tlsServer = https.createServer({ key: fs.readFileSync(path.join(tmp, 'key.pem')), cert: fs.readFileSync(path.join(tmp, 'cert.pem')) }, handler);
const plainServer = http.createServer(handler);
await new Promise((r) => tlsServer.listen(443, '127.0.0.1', r));
await new Promise((r) => plainServer.listen(80, '127.0.0.1', r));

const browser = await chromium.launch({
  args: ['--no-proxy-server', '--host-resolver-rules=MAP * 127.0.0.1', '--ignore-certificate-errors', '--disable-features=HttpsUpgrades,HttpsFirstBalancedModeAutoEnable'],
});
const context = await browser.newContext({ ignoreHTTPSErrors: true });
const results = {};
const messages = {};

const byOrigin = new Map();
for (const c of input.cases) {
  if (!byOrigin.has(c.origin)) byOrigin.set(c.origin, []);
  byOrigin.get(c.origin).push(c);
}

async function runAll(page, list, inFrame) {
  page.on('console', (msg) => {
    const t = msg.text();
    const m = /https:\/\/api\.example\/c\/(\d+)/.exec(t);
    if (m && /CORS policy/.test(t)) (messages[m[1]] ||= []).push(t);
  });
  const jobs = list.map((c) => ({ i: c.i, fetch: c.fetch }));
  const script = async (jobs) => {
    const out = {};
    for (const j of jobs) {
      const init = { method: j.fetch.method, headers: j.fetch.headers, credentials: j.fetch.credentials, mode: 'cors' };
      if (j.fetch.body !== undefined) init.body = j.fetch.body;
      try {
        const res = await fetch(`https://api.example/c/${j.i}`, init);
        await res.text();
        out[j.i] = { ok: true, status: res.status, exposed: res.headers.get('X-Total-Count') !== null };
      } catch (e) {
        out[j.i] = { ok: false, error: String(e) };
      }
    }
    return out;
  };
  if (!inFrame) return page.evaluate(script, jobs);
  // origin "null": a sandboxed srcdoc iframe runs the same loop and posts the result back.
  return page.evaluate(async ({ jobs, src }) => {
    const f = document.createElement('iframe');
    f.setAttribute('sandbox', 'allow-scripts');
    f.srcdoc = `<script>(${src})(${JSON.stringify(jobs)}).then((r) => parent.postMessage(r, '*'));<\/script>`;
    const done = new Promise((resolve) => window.addEventListener('message', (e) => resolve(e.data), { once: true }));
    document.body.appendChild(f);
    return done;
  }, { jobs, src: script.toString() });
}

for (const [origin, list] of byOrigin) {
  const page = await context.newPage();
  const pageOrigin = origin === 'null' ? 'https://app.example' : origin;
  await page.goto(pageOrigin + '/');
  Object.assign(results, await runAll(page, list, origin === 'null'));
  await page.waitForTimeout(300);
  await page.close();
}
const version = browser.version();
await browser.close();
tlsServer.close();
plainServer.close();
fs.rmSync(tmp, { recursive: true, force: true });

const out = input.cases.map((c) => ({
  i: c.i,
  ...results[c.i],
  message: (messages[c.i] || [])[0] || '',
}));
fs.writeFileSync(process.argv[3], JSON.stringify({ chromium: version, results: out }));
