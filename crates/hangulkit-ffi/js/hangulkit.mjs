// hangulkit for JavaScript: the WebAssembly build of hangulkit-ffi behind es-hangul's function names.
//
//   import { load } from './hangulkit.mjs';
//   const hangul = await load(await fs.readFile('hangulkit_ffi.wasm'));   // or fetch(...) in a browser
//   hangul.disassemble('값');                 // 'ㄱㅏㅂㅅ'
//   hangul.josa('사과', '이/가');             // '사과가'
//   hangul.numberToHangul(12345, { spacing: true });   // '일만 이천삼백사십오'
//
// Functions throw HangulkitError where es-hangul throws, with es-hangul's message; `.code` is one of
// ERROR_CODES. Strings cross into WebAssembly as UTF-8, so a lone surrogate (half of an emoji) becomes
// U+FFFD on the way in. No dependencies; runs in Node 18+, Deno, Bun and browsers.

/** The `HK_E_*` codes of include/hangulkit.h, by name. */
export const ERROR_CODES = Object.freeze({
  INVALID_JAMO: 1,
  INVALID_SOURCE: 2,
  INVALID_NEXT: 3,
  EMPTY_INPUT: 4,
  OUT_OF_RANGE: 5,
  INVALID_NUMBER: 6,
  UNSUPPORTED: 7,
  UNKNOWN_JOSA: 8,
  UTF8: 9,
  NONE: 10,
});

/** An error from hangulkit; `message` is es-hangul's message for the same input. */
export class HangulkitError extends Error {
  constructor(code, message) {
    super(message);
    this.name = 'HangulkitError';
    this.code = code;
  }
}

const encoder = new TextEncoder();
// ignoreBOM: a leading U+FEFF is part of the answer, not a byte order mark.
const decoder = new TextDecoder('utf-8', { ignoreBOM: true });

/**
 * Instantiate the WebAssembly module and return the API.
 * @param {BufferSource | WebAssembly.Module | Response | Promise<Response>} source
 */
export async function load(source) {
  source = await source;
  let instance;
  if (source instanceof WebAssembly.Module) {
    instance = await WebAssembly.instantiate(source, {});
  } else if (typeof Response !== 'undefined' && source instanceof Response) {
    instance = (await WebAssembly.instantiate(await source.arrayBuffer(), {})).instance;
  } else {
    instance = (await WebAssembly.instantiate(source, {})).instance;
  }
  return wrap(instance.exports);
}

/** Like {@link load}, for a module or bytes already in hand (no await). */
export function loadSync(source) {
  const module = source instanceof WebAssembly.Module ? source : new WebAssembly.Module(source);
  return wrap(new WebAssembly.Instance(module, {}).exports);
}

function wrap(x) {
  const bytes = (p, n) => new Uint8Array(x.memory.buffer, p, n);

  // Copy strings into wasm memory, run `call(...pairs, out, cap)`, decode the answer, free everything.
  function text(strings, call) {
    const ins = strings.map((s) => {
      const b = encoder.encode(String(s));
      const p = x.hk_alloc(b.length);
      bytes(p, b.length).set(b);
      return [p, b.length];
    });
    try {
      let cap = 64;
      for (;;) {
        const size = cap;
        const out = x.hk_alloc(size);
        try {
          const r = call(ins, out, size);
          if (r >= 0n) {
            const n = Number(r);
            if (n <= size) return decoder.decode(bytes(out, n));
            cap = n;
            continue;
          }
          const v = -r;
          const code = Number(v >> 32n);
          const n = Number(v & 0xffffffffn);
          if (n > size) {
            cap = n;
            continue;
          }
          throw new HangulkitError(code, decoder.decode(bytes(out, n)));
        } finally {
          x.hk_free(out, size);
        }
      }
    } finally {
      for (const [p, n] of ins) x.hk_free(p, n);
    }
  }

  const str1 = (f) => (s) => text([s], ([[p, n]], o, c) => f(p, n, o, c));
  const str2 = (f) => (a, b) => text([a, b], ([[p, n], [q, m]], o, c) => f(p, n, q, m, o, c));
  const num = (f) => (value, flag) => text([], (_, o, c) => f(Number(value), flag ? 1 : 0, o, c));
  function pred(strings, call) {
    const ins = strings.map((s) => {
      const b = encoder.encode(String(s));
      const p = x.hk_alloc(b.length);
      bytes(p, b.length).set(b);
      return [p, b.length];
    });
    try {
      const r = call(ins);
      if (r < 0) throw new HangulkitError(-r, 'input is not UTF-8');
      return r === 1;
    } finally {
      for (const [p, n] of ins) x.hk_free(p, n);
    }
  }
  const pred1 = (f) => (s) => pred([s], ([[p, n]]) => f(p, n));
  const pred2 = (f) => (a, b) => pred([a, b], ([[p, n], [q, m]]) => f(p, n, q, m));

  const josa = str2(x.hk_josa);
  josa.pick = str2(x.hk_josa_pick);

  const api = {
    disassemble: str1(x.hk_disassemble),
    disassembleToGroups: (s) => Array.from(String(s), (c) => [...api.disassemble(c)]),
    assemble: (words) => text([[...words].join('')], ([[p, n]], o, c) => x.hk_assemble(p, n, o, c)),
    binaryAssemble: str2(x.hk_binary_assemble),
    combineCharacter: (choseong, jungseong, jongseong = '') =>
      text([choseong, jungseong, jongseong], ([[a, an], [b, bn], [d, dn]], o, c) =>
        x.hk_combine_character(a, an, b, bn, d, dn, o, c),
      ),
    combineVowels: str2(x.hk_combine_vowels),
    removeLastCharacter: str1(x.hk_remove_last_character),

    getChoseong: (word, options) =>
      text([word], ([[p, n]], o, c) => x.hk_get_choseong(p, n, options?.keepNonHangul ? 1 : 0, o, c)),
    getJungseong: str1(x.hk_get_jungseong),
    getJongseong: str1(x.hk_get_jongseong),
    hasBatchim: (s, options) =>
      pred([s], ([[p, n]]) =>
        x.hk_has_batchim(p, n, options?.only === 'single' ? 1 : options?.only === 'double' ? 2 : 0),
      ),
    isHangulCharacter: pred1(x.hk_is_hangul_character),
    isHangulAlphabet: pred1(x.hk_is_hangul_alphabet),
    isHangul: (s) => typeof s === 'string' && pred1(x.hk_is_hangul)(s),
    canBeChoseong: pred1(x.hk_can_be_choseong),
    canBeJungseong: pred1(x.hk_can_be_jungseong),
    canBeJongseong: pred1(x.hk_can_be_jongseong),

    chosungIncludes: pred2(x.hk_choseong_includes),
    choseongIncludes: pred2(x.hk_choseong_includes),
    hangulIncludes: pred2(x.hk_hangul_includes),

    josa,

    numberToHangul: (n, options) => num(x.hk_number_to_hangul)(n, options?.spacing),
    numberToHangulMixed: (n, options) => num(x.hk_number_to_hangul_mixed)(n, options?.spacing),
    amountToHangul: (amount) => str1(x.hk_amount_to_hangul)(String(amount)),
    susa: (n, classifier) => num(x.hk_susa)(n, classifier),
    days: (n) => num(x.hk_days)(n, 0),
    seosusa: (n) => num(x.hk_seosusa)(n, 0),

    standardizePronunciation: (s, options = { hardConversion: true }) =>
      text([s], ([[p, n]], o, c) => x.hk_standardize_pronunciation(p, n, options.hardConversion ? 1 : 0, o, c)),
    romanize: str1(x.hk_romanize),

    convertQwertyToAlphabet: str1(x.hk_convert_qwerty_to_alphabet),
    convertQwertyToHangul: str1(x.hk_convert_qwerty_to_hangul),
    convertHangulToQwerty: str1(x.hk_convert_hangul_to_qwerty),

    // Beyond es-hangul.
    /** Korean number words back to an integer (`'일억이천만'` → `120000000n`), or null. */
    hangulToNumber(s) {
      try {
        return BigInt(str1(x.hk_hangul_to_number)(s));
      } catch (e) {
        if (e instanceof HangulkitError && e.code === ERROR_CODES.NONE) return null;
        throw e;
      }
    },
    /** Official-document amount words, every 1 spoken: `1100` → `'일천일백'`. */
    gongmunWords: (amount) => str1(x.hk_gongmun_words)(String(amount)),
    /** Official-document amount: `113560` → `'금113,560원(금일십일만삼천오백육십원)'`. */
    gongmunAmount: (amount) => str1(x.hk_gongmun_amount)(String(amount)),
  };
  return Object.freeze(api);
}
