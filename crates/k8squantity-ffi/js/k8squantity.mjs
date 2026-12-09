// k8squantity for JavaScript: Kubernetes resource.Quantity, bit-identical to
// apimachinery v0.37.3, via the zero-dependency k8squantity_ffi.wasm.
//
//   import { load } from './k8squantity.mjs';
//   const k = await load(fs.readFileSync('k8squantity_ffi.wasm'));
//   k.string('1.5Gi')          // '1536Mi'
//   k.describe('100m')         // { string, canonical, format, value, milliValue, ... }
//   k.compare('1Gi', '1G')     // 1
//   k.add('250m', '1.25')      // '1500m'
//   k.lint('1000E')            // [{ code: 'round-trip-changes-value', ... }]
//
// Errors throw QuantityError with .code: 'format' | 'numeric' | 'suffix' | 'panic' | 'too-large'.

const CODES = { '-1': 'format', '-2': 'numeric', '-3': 'suffix', '-4': 'panic', '-5': 'too-large' };
const MESSAGES = {
  format: "quantities must match the regular expression '^([+-]?[0-9.]+)([eEinumkKMGTP]*[-+]?[0-9]*)$'",
  numeric: 'unable to parse numeric part of quantity',
  suffix: "unable to parse quantity's suffix",
  panic: 'apimachinery panics on this input',
  'too-large': 'result too large',
};

export class QuantityError extends Error {
  constructor(code, input) {
    super(`${MESSAGES[code] ?? code}: ${JSON.stringify(input)}`);
    this.code = code;
  }
}

export async function load(wasmBytes) {
  const { instance } = await WebAssembly.instantiate(wasmBytes, {});
  const x = instance.exports;
  const enc = new TextEncoder();
  const dec = new TextDecoder();

  function withInput(s, f) {
    const b = typeof s === 'string' ? enc.encode(s) : s;
    const p = x.k8sq_alloc(b.length);
    new Uint8Array(x.memory.buffer, p, b.length).set(b);
    try {
      return f(p, b.length);
    } finally {
      x.k8sq_free(p, b.length);
    }
  }

  function callOut(fn, inputs) {
    let cap = 256;
    for (;;) {
      const out = x.k8sq_alloc(cap);
      try {
        const n = Number(run(fn, inputs, 0, [], out, cap));
        if (n < 0) throw new QuantityError(CODES[n], inputs.length === 1 ? inputs[0] : inputs);
        if (n <= cap) return dec.decode(new Uint8Array(x.memory.buffer, out, n).slice());
        cap = n;
      } finally {
        x.k8sq_free(out, cap);
      }
    }
  }

  function run(fn, inputs, i, args, out, cap) {
    if (i === inputs.length) return fn(...args, out, cap);
    return withInput(inputs[i], (p, n) => run(fn, inputs, i + 1, [...args, p, n], out, cap));
  }

  return {
    string: (q) => callOut(x.k8sq_string, [q]),
    canonical: (q) => callOut(x.k8sq_canonical, [q]),
    describe: (q) => JSON.parse(callOut(x.k8sq_describe, [q])),
    add: (a, b) => callOut(x.k8sq_add, [a, b]),
    sub: (a, b) => callOut(x.k8sq_sub, [a, b]),
    lint: (q) => JSON.parse(callOut(x.k8sq_lint, [q])),
    compare(a, b) {
      return withInput(a, (pa, na) =>
        withInput(b, (pb, nb) => {
          const errp = x.k8sq_alloc(4);
          try {
            const v = x.k8sq_cmp(pa, na, pb, nb, errp);
            const e = new Int32Array(x.memory.buffer, errp, 1)[0];
            if (e !== 0) throw new QuantityError(CODES[e], [a, b]);
            return v;
          } finally {
            x.k8sq_free(errp, 4);
          }
        }),
      );
    },
  };
}
