// Express + cors probe for research/corsguard/frameworks.
//
//   node probe.js ../cases.json
//
// Prints JSON lines (see ../run.py). Each config gets its own Express app on an
// ephemeral port; requests go over real HTTP with node:http so duplicate and
// raw header lines come back exactly as sent.
'use strict';
const fs = require('node:fs');
const http = require('node:http');
const path = require('node:path');
const express = require('express');
const cors = require('cors');

const ROUTE_METHODS = ['get', 'post', 'put', 'delete', 'patch'];

function emit(obj) {
  process.stdout.write(JSON.stringify(obj) + '\n');
}

function version(pkg) {
  return JSON.parse(fs.readFileSync(path.join(__dirname, 'node_modules', pkg, 'package.json'), 'utf8')).version;
}

// Abstract config -> cors() options. Returns [options | undefined, source text] or [null, reason].
function corsOptions(cfg) {
  const o = {};
  const src = [];
  const origins = cfg.origins;
  if (origins === 'default') {
    // cors() with no argument
  } else if (origins === '*') {
    o.origin = '*'; src.push("origin: '*'");
  } else if (Array.isArray(origins)) {
    o.origin = origins; src.push(`origin: ${JSON.stringify(origins).replace(/"/g, "'")}`);
  } else {
    o.origin = new RegExp(origins.regex); src.push(`origin: ${o.origin.toString()}`);
  }
  if (cfg.credentials) { o.credentials = true; src.push('credentials: true'); }
  for (const [key, name] of [['methods', 'methods'], ['headers', 'allowedHeaders'], ['expose', 'exposedHeaders']]) {
    const v = cfg[key];
    if (v === undefined || v === null) continue;
    o[name] = v;
    src.push(`${name}: ${JSON.stringify(v).replace(/"/g, "'")}`);
  }
  if (cfg.max_age !== undefined && cfg.max_age !== null) { o.maxAge = cfg.max_age; src.push(`maxAge: ${cfg.max_age}`); }
  if (cfg.private_network) return [null, 'cors 2.8.6 has no Private Network Access option'];
  if (origins === 'default') return [undefined, 'app.use(cors())'];
  return [o, `app.use(cors({ ${src.join(', ')} }))`];
}

function buildApp(options) {
  const app = express();
  app.use(options === undefined ? cors() : cors(options));
  for (const m of ROUTE_METHODS) {
    app[m]('/r', (req, res) => {
      res.set({ 'X-Handler': 'hit', 'X-Total-Count': '5' }).type('text/plain').send('ok');
    });
  }
  app.get('/boom', () => { throw new Error('boom'); });
  return app;
}

function send(port, req) {
  return new Promise((resolve) => {
    const headers = Object.assign({ Host: 'api.example' }, req.headers);
    const body = req.body || '';
    if (body) headers['Content-Length'] = String(Buffer.byteLength(body));
    const r = http.request({ host: '127.0.0.1', port, method: req.method, path: req.path, headers, agent: false }, (res) => {
      const raw = res.rawHeaders;
      const pairs = [];
      for (let i = 0; i < raw.length; i += 2) pairs.push([raw[i], raw[i + 1]]);
      res.resume();
      res.on('end', () => resolve([res.statusCode, pairs]));
    });
    r.on('error', (e) => resolve([`error: ${e.code || e.message}`, []]));
    r.end(body);
  });
}

async function main() {
  const cases = JSON.parse(fs.readFileSync(process.argv[2], 'utf8'));
  // Express prints unhandled errors to stderr; the probe only needs the response.
  console.error = () => {};
  emit({ type: 'meta', framework: 'express', versions: { express: version('express'), cors: version('cors') } });
  for (const cfg of cases.configs) {
    const [options, text] = corsOptions(cfg);
    if (options === null) {
      emit({ type: 'config', config: cfg.id, na: text });
      continue;
    }
    emit({ type: 'config', config: cfg.id, native: text });
    const server = buildApp(options).listen(0, '127.0.0.1');
    await new Promise((r) => server.once('listening', r));
    const { port } = server.address();
    for (const req of cases.requests) {
      const [status, headers] = await send(port, req);
      emit({ type: 'row', config: cfg.id, request: req.id, status, headers });
    }
    await new Promise((r) => server.close(r));
  }
}

main();
