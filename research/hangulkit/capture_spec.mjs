// Run es-hangul's own vitest spec files under plain Node and record every call the specs make,
// with es-hangul's real answer, as hangulkit fixtures.
//
//   node research/hangulkit/capture_spec.mjs <es-hangul source dir> > crates/hangulkit/tests/data/spec-cases.jsonl
//
// <es-hangul source dir> is the repository checkout fetched by fetch.sh (it holds src/).
// No npm install: TypeScript is stripped with node:module's stripTypeScriptTypes, `vitest` is a
// tiny in-process shim, and each spec's imports are wrapped so that every call to an es-hangul
// function is logged as {"fn", "args", "ok"} or {"fn", "args", "err"}. The shim also checks the
// spec's own expectations, so a spec that fails on its own source stops the capture.
import { registerHooks, stripTypeScriptTypes } from 'node:module';
import { readFileSync, readdirSync, statSync, existsSync } from 'node:fs';
import { join, resolve, dirname, relative } from 'node:path';
import { pathToFileURL, fileURLToPath } from 'node:url';
import { isDeepStrictEqual } from 'node:util';

const root = resolve(process.argv[2] ?? '.');
const src = join(root, 'src');
if (!existsSync(src)) {
  console.error(`capture_spec: ${src} not found`);
  process.exit(2);
}

// ---------- value encoding shared with the Rust test harness ----------
// Plain JSON, except numbers JSON cannot carry and undefined, which become {"$": "..."}.
export function enc(v) {
  if (v === undefined) return { $: 'undefined' };
  if (typeof v === 'number') {
    if (Number.isNaN(v)) return { $: 'NaN' };
    if (v === Infinity) return { $: 'Infinity' };
    if (v === -Infinity) return { $: '-Infinity' };
    if (Object.is(v, -0)) return { $: '-0' };
    return v;
  }
  if (typeof v === 'function') return { $: 'function' };
  if (Array.isArray(v)) return v.map(enc);
  if (v && typeof v === 'object') {
    const o = {};
    for (const k of Object.keys(v)) o[k] = enc(v[k]);
    return o;
  }
  return v;
}

const records = [];
let current = '';
globalThis.__hk_wrap = function wrap(name, f) {
  if (typeof f !== 'function') return f;
  return new Proxy(f, {
    apply(target, thisArg, args) {
      const a = enc(args);
      try {
        const r = Reflect.apply(target, thisArg, args);
        records.push({ spec: current, fn: name, args: a, ok: enc(r) });
        return r;
      } catch (e) {
        records.push({ spec: current, fn: name, args: a, err: String(e?.message ?? e) });
        throw e;
      }
    },
    get(target, p, recv) {
      const v = Reflect.get(target, p, recv);
      return typeof v === 'function' && typeof p === 'string' && p !== 'prototype' && p !== 'constructor'
        ? wrap(`${name}.${p}`, v)
        : v;
    },
  });
};

// ---------- minimal vitest ----------
const tests = [];
const stack = [];
function describe(name, fn) {
  stack.push(name);
  fn();
  stack.pop();
}
function it(name, fn) {
  tests.push({ name: [...stack, name].join(' > '), fn });
}
function fmt(tpl, args) {
  let i = 0;
  return String(tpl).replace(/%[sdifjo%]|\$\w+/g, m => (m === '%%' ? '%' : JSON.stringify(args[i++])));
}
it.each = table => (name, fn) =>
  table.forEach(row => it(fmt(name, Array.isArray(row) ? row : [row]), () => (Array.isArray(row) ? fn(...row) : fn(row))));
describe.each = table => (name, fn) =>
  table.forEach(row => describe(fmt(name, Array.isArray(row) ? row : [row]), () => (Array.isArray(row) ? fn(...row) : fn(row))));
it.skip = () => {};
it.todo = () => {};
describe.skip = () => {};
const test = it;

class AssertionError extends Error {}
function fail(msg) {
  throw new AssertionError(msg);
}
function throwsMatching(f, want) {
  let threw = false;
  let err;
  try {
    f();
  } catch (e) {
    threw = true;
    err = e;
  }
  if (!threw) fail('expected a throw');
  if (want === undefined) return;
  const msg = String(err?.message ?? err);
  if (typeof want === 'string' && !msg.includes(want)) fail(`error ${JSON.stringify(msg)} lacks ${JSON.stringify(want)}`);
  if (want instanceof RegExp && !want.test(msg)) fail(`error ${JSON.stringify(msg)} does not match ${want}`);
  if (typeof want === 'function' && !(err instanceof want)) fail(`error is not a ${want.name}`);
  if (want instanceof Error && msg !== want.message) fail(`error ${JSON.stringify(msg)} != ${JSON.stringify(want.message)}`);
}
function expect(actual) {
  const m = {
    toBe: e => Object.is(actual, e) || fail(`${JSON.stringify(actual)} !== ${JSON.stringify(e)}`),
    toEqual: e => isDeepStrictEqual(JSON.parse(JSON.stringify(actual ?? null)), JSON.parse(JSON.stringify(e ?? null))) || fail(`${JSON.stringify(actual)} != ${JSON.stringify(e)}`),
    toStrictEqual: e => isDeepStrictEqual(actual, e) || fail(`${JSON.stringify(actual)} != ${JSON.stringify(e)}`),
    toBeTruthy: () => !!actual || fail(`${JSON.stringify(actual)} is not truthy`),
    toBeFalsy: () => !actual || fail(`${JSON.stringify(actual)} is not falsy`),
    toBeUndefined: () => actual === undefined || fail(`${JSON.stringify(actual)} is not undefined`),
    toBeDefined: () => actual !== undefined || fail('undefined'),
    toBeNull: () => actual === null || fail(`${JSON.stringify(actual)} is not null`),
    toContain: e => actual.includes(e) || fail(`${JSON.stringify(actual)} lacks ${JSON.stringify(e)}`),
    toHaveLength: n => actual.length === n || fail(`length ${actual.length} != ${n}`),
    toThrow: e => throwsMatching(actual, e),
    toThrowError: e => throwsMatching(actual, e),
  };
  m.not = Object.fromEntries(
    Object.entries(m).map(([k, f]) => [
      k,
      (...a) => {
        let ok = true;
        try {
          f(...a);
        } catch (e) {
          if (!(e instanceof AssertionError)) throw e;
          ok = false;
        }
        if (ok) fail(`expected not.${k}`);
      },
    ])
  );
  return m;
}
const expectTypeOf = () => new Proxy(() => {}, { get: () => () => {} });
// chai's assert.throws(fn, ErrorClass, message)
const assert = { throws: (f, cls, msg) => (throwsMatching(f, cls), msg === undefined || throwsMatching(f, msg)) };
// Module mocking (vi.spyOn on an ESM namespace) cannot work without vitest; such tests are skipped.
class Skip extends Error {}
const vi = { spyOn: () => { throw new Skip('vi.spyOn'); } };
Object.assign(globalThis, { describe, it, test, expect, expectTypeOf, assert, vi });

// ---------- module loading: strip types, resolve '@/' and extensionless paths, wrap spec imports ----------
const shimURL = 'hk-shim:vitest';
function resolveFile(base) {
  for (const cand of [base, `${base}.ts`, join(base, 'index.ts')]) {
    if (existsSync(cand) && statSync(cand).isFile()) return cand;
  }
  return null;
}
registerHooks({
  resolve(specifier, context, next) {
    if (specifier === 'vitest') return { url: shimURL, shortCircuit: true };
    let base = null;
    if (specifier.startsWith('@/')) base = join(src, specifier.slice(2));
    else if ((specifier === '.' || specifier.startsWith('./') || specifier.startsWith('../')) && context.parentURL?.startsWith('file:'))
      base = resolve(dirname(fileURLToPath(context.parentURL)), specifier);
    if (base) {
      const f = resolveFile(base);
      if (f) return { url: pathToFileURL(f).href, shortCircuit: true };
    }
    return next(specifier, context);
  },
  load(url, context, next) {
    if (url === shimURL) {
      return {
        format: 'module',
        source: 'export const { describe, it, test, expect, expectTypeOf, assert, vi } = globalThis;',
        shortCircuit: true,
      };
    }
    if (url.startsWith('file:') && url.endsWith('.ts')) {
      let code = readFileSync(fileURLToPath(url), 'utf8');
      // `import { Syllable } from './rules.types'` names only types; type stripping cannot know that.
      code = code.replace(/^import\s+\{[^}]*\}\s+from\s+['"][^'"]*\.types['"];?$/gm, '');
      if (url.endsWith('.spec.ts')) code = wrapImports(code);
      return { format: 'module', source: stripTypeScriptTypes(code), shortCircuit: true };
    }
    return next(url, context);
  },
});

// `import a, { b, c as d } from 'x'` -> import the originals under private names, then bind the
// spec's names to logging wrappers. Type-only imports and vitest are left alone.
function wrapImports(code) {
  const binds = [];
  code = code.replace(/^import\s+(?!type\b)([\s\S]*?)\s+from\s+(['"])([^'"]+)\2;?/gm, (all, clause, q, from) => {
    if (from === 'vitest') return all;
    const parts = [];
    let rest = clause.trim();
    const brace = rest.indexOf('{');
    let def = brace === -1 ? rest : rest.slice(0, brace).replace(/,\s*$/, '').trim();
    const named = brace === -1 ? '' : rest.slice(brace + 1, rest.lastIndexOf('}'));
    if (def.startsWith('* as ')) {
      return all;
    }
    if (def) {
      parts.push(`__orig_${def}`);
      binds.push(`const ${def} = globalThis.__hk_wrap(${JSON.stringify(def)}, __orig_${def});`);
    }
    const names = named
      .split(',')
      .map(s => s.trim())
      .filter(Boolean)
      .filter(s => !s.startsWith('type '));
    if (names.length) {
      const inner = names.map(s => {
        const [orig, alias] = s.split(/\s+as\s+/);
        const local = alias ?? orig;
        binds.push(`const ${local} = globalThis.__hk_wrap(${JSON.stringify(orig)}, __orig_${local});`);
        return `${orig} as __orig_${local}`;
      });
      parts.push(`{ ${inner.join(', ')} }`);
    }
    return `import ${parts.join(', ')} from ${q}${from}${q};`;
  });
  // Bindings go after the last import so they see the imported originals.
  let cut = 0;
  const m = [...code.matchAll(/^import\s[\s\S]*?from\s+['"][^'"]+['"];?$/gm)];
  if (m.length) cut = m[m.length - 1].index + m[m.length - 1][0].length;
  return code.slice(0, cut) + '\n' + binds.join('\n') + '\n' + code.slice(cut);
}

// ---------- run ----------
function walk(d) {
  return readdirSync(d)
    .sort()
    .flatMap(n => {
      const p = join(d, n);
      return statSync(p).isDirectory() ? walk(p) : p.endsWith('.spec.ts') ? [p] : [];
    });
}
let failed = 0;
let passed = 0;
let skipped = 0;
for (const file of walk(src)) {
  current = relative(src, file);
  tests.length = 0;
  await import(pathToFileURL(file).href);
  for (const t of tests) {
    try {
      await t.fn();
      passed++;
    } catch (e) {
      if (e instanceof Skip) {
        skipped++;
        console.error(`SKIP ${current} :: ${t.name}: needs ${e.message}`);
        continue;
      }
      failed++;
      console.error(`FAIL ${current} :: ${t.name}: ${e.message}`);
    }
  }
}
for (const r of records) process.stdout.write(JSON.stringify(r) + '\n');
console.error(`capture_spec: ${passed} spec tests passed, ${failed} failed, ${skipped} skipped, ${records.length} calls recorded`);
process.exit(failed ? 1 : 0);
