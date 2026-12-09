// Round 35 oracle probe for RFC 7386 JSON Merge Patch.
// Emits a JSON array of {doc, patch, expected} using the npm `json-merge-patch`
// reference implementation, PLUS the RFC 7386 Appendix A authoritative table
// (asserting the reference agrees with the RFC). Run: node probe.js > out.json
//
// Untrusted data note: this reads nothing untrusted; it only generates data.
const mp = require('json-merge-patch');

function apply(doc, patch) {
  // json-merge-patch.apply may mutate; deep-clone inputs first.
  const d = JSON.parse(JSON.stringify(doc));
  const p = JSON.parse(JSON.stringify(patch));
  return mp.apply(d, p);
}

// --- RFC 7386 Appendix A (authoritative) ---
const appendix = [
  [{"a":"b"}, {"a":"c"}, {"a":"c"}],
  [{"a":"b"}, {"b":"c"}, {"a":"b","b":"c"}],
  [{"a":"b"}, {"a":null}, {}],
  [{"a":"b","b":"c"}, {"a":null}, {"b":"c"}],
  [{"a":["b"]}, {"a":"c"}, {"a":"c"}],
  [{"a":"c"}, {"a":["b"]}, {"a":["b"]}],
  [{"a":{"b":"c"}}, {"a":{"b":"d","c":null}}, {"a":{"b":"d"}}],
  [{"a":[{"b":"c"}]}, {"a":[1]}, {"a":[1]}],
  [["a","b"], ["c","d"], ["c","d"]],
  [{"a":"b"}, ["c"], ["c"]],
  [{"a":"foo"}, null, null],
  [{"a":"foo"}, "bar", "bar"],
  [{"e":null}, {"a":1}, {"e":null,"a":1}],
  [[1,2], {"a":"b","c":null}, {"a":"b"}],
  [{}, {"a":{"bb":{"ccc":null}}}, {"a":{"bb":{}}}],
];

const out = [];
for (const [doc, patch, expected] of appendix) {
  const got = apply(doc, patch);
  if (JSON.stringify(got) !== JSON.stringify(expected)) {
    // Reference disagrees with the RFC: fail loudly so we don't trust it.
    console.error("REFERENCE MISMATCH vs RFC 7386:", JSON.stringify({doc, patch, expected, got}));
    process.exit(1);
  }
  out.push({doc, patch, expected, src: "rfc7386"});
}

// --- Random differential cases over a small structured space ---
let seed = 0x9e3779b97f4a7c15n;
function rnd() {
  // xorshift64*; return a float in [0,1)
  seed ^= seed >> 12n; seed ^= (seed << 25n) & 0xffffffffffffffffn; seed ^= seed >> 27n;
  const v = (seed * 0x2545F4914F6CDD1Dn) & 0xffffffffffffffffn;
  return Number(v >> 11n) / 9007199254740992;
}
function pick(arr){ return arr[Math.floor(rnd()*arr.length)]; }

function randValue(depth) {
  const leaves = [null, true, false, 0, 1, 42, -7, "x", "y", "", "foo"];
  if (depth >= 3 || rnd() < 0.45) return pick(leaves);
  if (rnd() < 0.5) {
    const n = Math.floor(rnd()*3);
    const a = []; for (let i=0;i<n;i++) a.push(randValue(depth+1));
    return a;
  }
  const keys = ["a","b","c","d"];
  const o = {};
  const n = Math.floor(rnd()*4);
  for (let i=0;i<n;i++) o[keys[i]] = randValue(depth+1);
  return o;
}
function randPatch(depth) {
  // Patches lean toward objects with occasional nulls (the interesting cases).
  if (depth >= 3 || rnd() < 0.3) {
    const leaves = [null, true, 1, "z", "replaced", [], ["x"], [1,2]];
    return pick(leaves);
  }
  const keys = ["a","b","c","d","e"];
  const o = {};
  const n = 1 + Math.floor(rnd()*4);
  for (let i=0;i<n;i++) {
    const k = keys[Math.floor(rnd()*keys.length)];
    o[k] = (rnd() < 0.3) ? null : randPatch(depth+1);
  }
  return o;
}

const N = 4000;
for (let i=0;i<N;i++) {
  const doc = randValue(0);
  const patch = randPatch(0);
  const expected = apply(doc, patch);
  out.push({doc, patch, expected, src: "diff"});
}

process.stdout.write(JSON.stringify(out));
