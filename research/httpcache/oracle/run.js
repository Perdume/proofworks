'use strict';
// Run http-cache-semantics (the version pinned in package-lock.json) on every
// scenario of a corpus and record what it decides.
//
//   TZ=UTC node run.js CORPUS.jsonl RECORD.jsonl
//
// Per scenario: storable(), maxAge(), age(), stale(), timeToLive() at `now`,
// evaluateRequest(next) when the scenario has a later request, and
// revalidatedPolicy(next, validation) with the updated policy's answers when it
// has a validation response. The
// library's clock is the scenario's: response_time while the CachePolicy is
// built, `now` for every question after that. Header names are lower-cased
// into the plain object the library expects.
const fs = require('fs');
const CachePolicy = require('http-cache-semantics');
const version = require('http-cache-semantics/package.json').version;

if (process.env.TZ !== 'UTC') {
  console.error('run.js: run with TZ=UTC (Date.parse reads zone-less dates as local time)');
  process.exit(2);
}

let clock = 0;
class Policy extends CachePolicy {
  now() {
    return clock;
  }
}

function headers(list) {
  const o = {};
  for (const [k, v] of list) {
    const n = k.toLowerCase();
    o[n] = n in o ? `${o[n]}, ${v}` : v;
  }
  return o;
}

const [, , input, output] = process.argv;
const lines = fs.readFileSync(input, 'utf8').split('\n').filter(Boolean);
const out = [JSON.stringify({ 'http-cache-semantics': version })];
for (const line of lines) {
  const c = JSON.parse(line);
  const req = { method: c.request.method, headers: headers(c.request.headers) };
  const res = { status: c.response.status, headers: headers(c.response.headers) };
  clock = c.response_time * 1000;
  const p = new Policy(req, res, { shared: c.cache === 'shared' });
  clock = c.now * 1000;
  const r = {
    id: c.id,
    storable: p.storable(),
    max_age: p.maxAge(),
    age: p.age(),
    stale: p.stale(),
    ttl: p.timeToLive(),
  };
  if (c.next) {
    const e = p.evaluateRequest({ method: c.next.method, headers: headers(c.next.headers) });
    r.hit = !!e.response;
    r.reval = e.revalidation
      ? {
          sync: e.revalidation.synchronous,
          inm: e.revalidation.headers['if-none-match'] ?? null,
          ims: e.revalidation.headers['if-modified-since'] ?? null,
        }
      : null;
  }
  if (c.validation) {
    const vreq = c.next ? { method: c.next.method, headers: headers(c.next.headers) } : req;
    const v = p.revalidatedPolicy(vreq, { status: c.validation.status, headers: headers(c.validation.headers) });
    const q = v.policy;
    r.revalidated = {
      matches: v.matches,
      modified: v.modified,
      storable: q.storable(),
      max_age: q.maxAge(),
      age: q.age(),
      stale: q.stale(),
      ttl: q.timeToLive(),
    };
  }
  out.push(JSON.stringify(r));
}
fs.writeFileSync(output, out.join('\n') + '\n');
