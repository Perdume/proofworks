// Batch driver: the JavaScript YAML readers over hex-encoded YAML streams.
//
// usage: node batch.mjs js-yaml-4.1|js-yaml-4.3|js-yaml-5|yaml|actions < hexlines
//
//   js-yaml-4.1, js-yaml-4.3, js-yaml-5   loadAll(text) with the defaults
//   yaml      eemeli/yaml parseAllDocuments(text), each document's toJS();
//             a document with errors is an error (warnings are not)
//   actions   GitHub's workflow parser (@actions/workflow-parser): its
//             YamlObjectReader token stream, mapping keys as strings and the
//             template reader's case-insensitive duplicate-key rule
//
// Output: one canonical line per stream (see ../README.md).
import { createInterface } from 'node:readline';
import * as jsyaml5 from 'js-yaml';
import { createRequire } from 'node:module';
import * as YAML from 'yaml';
import { YamlObjectReader } from '@actions/workflow-parser/workflows/yaml-object-reader';

const require = createRequire(import.meta.url);
const jsyaml41 = require('js-yaml-4.1');
const jsyaml43 = require('js-yaml-4.3');

function jstr(s) {
  let out = '"';
  for (const ch of s) {
    const o = ch.codePointAt(0);
    if (ch === '"') out += '\\"';
    else if (ch === '\\') out += '\\\\';
    else if (o < 0x20 || o === 0x7f || (o >= 0xd800 && o <= 0xdfff)) out += '\\u' + o.toString(16).padStart(4, '0');
    else out += ch;
  }
  return out + '"';
}

function fbits(x) {
  if (Number.isNaN(x)) return 'nan';
  const dv = new DataView(new ArrayBuffer(8));
  dv.setFloat64(0, x);
  return dv.getBigUint64(0).toString(16).padStart(16, '0');
}

function utc(d) {
  const t = d.getTime();
  if (Number.isNaN(t)) return 'invalid';
  let s = d.toISOString(); // YYYY-MM-DDTHH:MM:SS.sssZ (years outside 0..9999 get a sign)
  s = s.replace(/\.(\d+)Z$/, (_, f) => (/^0+$/.test(f) ? 'Z' : '.' + f.replace(/0+$/, '') + 'Z'));
  return s;
}

function hex(bytes) {
  return Array.from(bytes, (b) => b.toString(16).padStart(2, '0')).join('');
}

function canon(v) {
  if (v === null || v === undefined) return 'null';
  if (v === true) return 'true';
  if (v === false) return 'false';
  if (typeof v === 'number') return `{"num":"${fbits(v)}"}`;
  if (typeof v === 'bigint') return `{"int":"${v}"}`;
  if (typeof v === 'string') return jstr(v);
  if (v instanceof Date) return `{"time":"${utc(v)}"}`;
  if (v instanceof Uint8Array) return `{"binary":"${hex(v)}"}`;
  if (Array.isArray(v)) return '[' + v.map(canon).join(',') + ']';
  if (v instanceof Map) return '{"map":[' + [...v].map(([k, x]) => `[${canon(k)},${canon(x)}]`).sort().join(',') + ']}';
  if (v instanceof Set) return '{"set":[' + [...v].map(canon).sort().join(',') + ']}';
  if (typeof v === 'object') {
    const proto = Object.getPrototypeOf(v);
    if (proto !== Object.prototype && proto !== null) return `{"other":${jstr(v.constructor ? v.constructor.name : 'object')}}`;
    return '{"map":[' + Object.keys(v).map((k) => `[${jstr(k)},${canon(v[k])}]`).sort().join(',') + ']}';
  }
  return `{"other":${jstr(typeof v)}}`;
}

// sort() above compares UTF-16 code units; the other drivers compare bytes.
// Re-sort by UTF-8 bytes so every driver orders map entries the same way.
function byteSort(list) {
  const enc = new TextEncoder();
  return list
    .map((s) => [Buffer.from(enc.encode(s)), s])
    .sort((a, b) => Buffer.compare(a[0], b[0]))
    .map((x) => x[1]);
}

function canonSorted(v) {
  if (Array.isArray(v)) return '[' + v.map(canonSorted).join(',') + ']';
  if (v instanceof Map) return '{"map":[' + byteSort([...v].map(([k, x]) => `[${canonSorted(k)},${canonSorted(x)}]`)).join(',') + ']}';
  if (v instanceof Set) return '{"set":[' + byteSort([...v].map(canonSorted)).join(',') + ']}';
  if (v !== null && typeof v === 'object' && !(v instanceof Date) && !(v instanceof Uint8Array)) {
    const proto = Object.getPrototypeOf(v);
    if (proto === Object.prototype || proto === null)
      return '{"map":[' + byteSort(Object.keys(v).map((k) => `[${jstr(k)},${canonSorted(v[k])}]`)).join(',') + ']}';
  }
  return canon(v);
}

// GitHub's workflow parser: walk the YamlObjectReader events into a value.
function actionsRead(text) {
  const r = new YamlObjectReader(undefined, text);
  if (r.errors.length) throw new Error('YAMLError: ' + r.errors[0].message);
  r.validateStart();
  const value = () => {
    const lit = r.allowLiteral();
    if (lit) return literal(lit);
    if (r.allowSequenceStart()) {
      const out = [];
      while (!r.allowSequenceEnd()) out.push(value());
      return out;
    }
    if (r.allowMappingStart()) {
      const out = new Map();
      const upper = new Set();
      while (!r.allowMappingEnd()) {
        const k = r.allowLiteral();
        if (!k) throw new Error('KeyError: mapping key is not a scalar');
        const key = String(k.value);
        const v = value();
        if (upper.has(key.toUpperCase())) throw new Error(`DuplicateKey: '${key}' is already defined`);
        upper.add(key.toUpperCase());
        out.set(key, v);
      }
      return out;
    }
    throw new Error('ReaderError: unexpected event');
  };
  const literal = (t) => {
    const name = t.constructor.name;
    if (name === 'NullToken') return null;
    if (name === 'BooleanToken' || name === 'NumberToken' || name === 'StringToken') return t.value;
    throw new Error('ReaderError: token ' + name);
  };
  const v = value();
  r.validateEnd();
  return [v];
}

const readers = {
  'js-yaml-4.1': (t) => jsyaml41.loadAll(t),
  'js-yaml-4.3': (t) => jsyaml43.loadAll(t),
  'js-yaml-5': (t) => jsyaml5.loadAll(t),
  yaml: (t) => {
    const docs = YAML.parseAllDocuments(t);
    if (!Array.isArray(docs)) return []; // an empty stream
    return docs.map((d) => {
      if (d.errors.length) throw new Error(`${d.errors[0].code}: ${d.errors[0].message}`);
      return d.toJS({ maxAliasCount: 100 });
    });
  },
  actions: actionsRead,
};

const which = process.argv[2];
const read = readers[which];
if (!read) {
  console.error('reader must be one of ' + Object.keys(readers).join(', '));
  process.exit(2);
}
const rl = createInterface({ input: process.stdin, crlfDelay: Infinity });
const out = [];
for await (const line of rl) {
  const text = Buffer.from(line.trim(), 'hex').toString('utf8');
  let res;
  try {
    res = '[' + read(text).map(canonSorted).join(',') + ']';
  } catch (e) {
    const msg = String(e && e.message !== undefined ? e.message : e).replace(/\n/g, ' ').slice(0, 300);
    res = `{"error":${jstr(`${e && e.name ? e.name : 'Error'}: ${msg}`)}}`;
  }
  out.push(res);
}
process.stdout.write(out.join('\n') + (out.length ? '\n' : ''));
