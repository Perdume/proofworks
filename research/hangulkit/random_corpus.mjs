// Seeded random differential corpus: random inputs for every es-hangul function, with the
// answer of the published npm package (es-hangul 2.4.0; 1.5.0 for chosungIncludes and
// hangulIncludes, which 2.x dropped).
//
//   node research/hangulkit/random_corpus.mjs <data dir> <cases per function> <seed> > corpus.jsonl
//
// <data dir> is where fetch.sh unpacked the packages. One JSON object per line:
// {"fn", "args", "ok"} or {"fn", "args", "err"}, the same format as capture_spec.mjs.
import { createRequire } from 'node:module';
import { join, resolve } from 'node:path';

const require = createRequire(import.meta.url);
const dir = resolve(process.argv[2] ?? '/tmp/hangulkit-data');
const N = Number(process.argv[3] ?? 300);
let seed = Number(process.argv[4] ?? 1) >>> 0;
const h = require(join(dir, 'es-hangul-2.4.0/package/dist/index.js'));
const v1 = require(join(dir, 'es-hangul-1.5.0/package/dist/index.js'));

// mulberry32
function rnd() {
  seed = (seed + 0x6d2b79f5) >>> 0;
  let t = seed;
  t = Math.imul(t ^ (t >>> 15), t | 1);
  t ^= t + Math.imul(t ^ (t >>> 7), t | 61);
  return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
}
const int = n => Math.floor(rnd() * n);
const pick = a => a[int(a.length)];

function enc(v) {
  if (v === undefined) return { $: 'undefined' };
  if (typeof v === 'number') {
    if (Number.isNaN(v)) return { $: 'NaN' };
    if (v === Infinity) return { $: 'Infinity' };
    if (v === -Infinity) return { $: '-Infinity' };
    if (Object.is(v, -0)) return { $: '-0' };
    return v;
  }
  if (Array.isArray(v)) return v.map(enc);
  if (v && typeof v === 'object') return Object.fromEntries(Object.entries(v).map(([k, x]) => [k, enc(x)]));
  return v;
}
function rec(fn, f, args) {
  const r = { fn, args: enc(args) };
  try {
    r.ok = enc(f(...args));
  } catch (e) {
    r.err = String(e?.message ?? e);
  }
  process.stdout.write(JSON.stringify(r) + '\n');
}

// ---------- input pools ----------
const syllable = () => String.fromCharCode(0xac00 + int(11172));
const commonSyl = [...'가나다라마바사아자차카타파하각난닫랄맘밥삿앙잦찿캌탙팦핳값닭삶앉않읽밝젊넓핥읊싫없옷꽃밭낮부엌잎흙밖몫있었갔겠좋놓넣쌓많끓닳뚫싫'];
const realWords = ['국물', '신라', '백마', '해돋이', '같이', '굳이', '굳히다', '좋고', '놓다', '잡혀', '낳지', '묵호', '집현전', '압구정', '낙동강', '울릉', '대관령', '종로', '왕십리', '별내', '학여울', '알약', '밭이', '닭을', '값을', '앉아', '읽는', '밟는', '넓네', '맑게', '디귿이', '기역이', '솜이불', '식용유', '한여름', '서울역', '물약', '설익다', '먹는', '닫는', '밥물', '칼날', '담력', '신문로', '옷 한 벌', '숱하다', '맞히다', '깻잎', '전역', '베갯잇', '물엿', '늑막염', '콩엿', '담요', '눈요기', '영업용', '휘발유'];
const compat = () => String.fromCharCode(0x3131 + int(51));
const conjoining = () => String.fromCharCode(pick([0x1100 + int(19), 0x1161 + int(21), 0x11a8 + int(27), 0x1100 + int(256)]));
const ascii = () => pick([...'abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789.,!?-_/']);
const spaces = [' ', ' ', ' ', '\t', '\n', ' ', '　', '﻿', ' ', ' ', '\u0085', '​'];
const misc = ['é', 'ñ', 'Å', 'ﬁ', 'Ω', 'ｱ', '漢', '字', '😀', '👍🏽', '𝄞', 'é', '̣', 'Ǆ', '①', '㈀', 'Ḍ̇'];
function piece(w) {
  const r = rnd();
  if (r < w.syl) return rnd() < 0.5 ? syllable() : pick(commonSyl);
  if (r < w.syl + w.jamo) return compat();
  if (r < w.syl + w.jamo + 0.05) return conjoining();
  if (r < w.syl + w.jamo + 0.18) return ascii();
  if (r < w.syl + w.jamo + 0.28) return pick(spaces);
  return pick(misc);
}
function text(maxLen = 10, w = { syl: 0.5, jamo: 0.15 }) {
  const n = int(maxLen + 1);
  let s = '';
  for (let i = 0; i < n; i++) s += piece(w);
  return s;
}
const hangulText = () => (rnd() < 0.4 ? pick(realWords) : Array.from({ length: 1 + int(6) }, () => (rnd() < 0.1 ? ' ' : rnd() < 0.5 ? pick(commonSyl) : syllable())).join(''));
const jamoText = () => Array.from({ length: 1 + int(12) }, () => (rnd() < 0.8 ? compat() : rnd() < 0.5 ? syllable() : pick([' ', 'a', '1', '😀']))).join('');
const choseong = () => pick([...'ㄱㄲㄴㄷㄸㄹㅁㅂㅃㅅㅆㅇㅈㅉㅊㅋㅌㅍㅎ']);
const vowelAny = () => pick(['ㅏ', 'ㅐ', 'ㅗ', 'ㅜ', 'ㅣ', 'ㅡ', 'ㅘ', 'ㅝ', 'ㅢ', 'ㅗㅏ', 'ㅜㅓ', 'ㅡㅣ', 'ㅗㅐ', 'ㅏㅏ', 'a', '']);
const jongAny = () => pick(['', '', 'ㄱ', 'ㄲ', 'ㄳ', 'ㄱㅅ', 'ㄹㄱ', 'ㄺ', 'ㅎ', 'ㅆ', 'ㄸ', 'ㅃ', 'ㅉ', 'ㄴㅎ', 'x']);
const josaPairs = ['이/가', '을/를', '은/는', '으로/로', '와/과', '이나/나', '이란/란', '아/야', '이랑/랑', '이에요/예요', '으로서/로서', '으로써/로써', '으로부터/로부터', '이라/라'];
function number() {
  const r = rnd();
  if (r < 0.05) return pick([0, -0, NaN, Infinity, -Infinity, 1e21, 1e-7, 1.5e-7, 1e-6, 123e20, -1e21, 2 ** 53, 2 ** 53 + 2, 9007199254740993]);
  if (r < 0.45) return int(10 ** (1 + int(8)));
  if (r < 0.6) return int(10 ** (1 + int(20)));
  if (r < 0.7) return Number((rnd() * 10 ** int(10)).toFixed(int(6)));
  if (r < 0.8) return -int(10 ** (1 + int(12)));
  if (r < 0.9) return pick([1, 10, 11, 100, 1000, 1100, 1111, 10000, 10001, 11111, 100000000, 100010000, 1000000000000, 10 ** 16, 10 ** 20]);
  return rnd() * 10 ** (int(30) - 10);
}
function amountString() {
  const r = rnd();
  if (r < 0.5) return String(int(10 ** (1 + int(15))));
  if (r < 0.7) return int(10 ** (1 + int(9))).toLocaleString('en-US') + pick(['원', '', ' 원', '.00', '.50', '.05']);
  if (r < 0.8) return '0'.repeat(int(4)) + int(1000) + (rnd() < 0.5 ? '.' + int(1000) : '');
  if (r < 0.85) return pick(['', '.', '0', '000', '.000', '0.0', '1.2.3', 'abc', '₩1,000', '１２３', '9'.repeat(81), '1' + '0'.repeat(79), '1e21']);
  // groups of inner 1s only, where es-hangul drops the group unit (110000000 → 일억천)
  if (r < 0.9) return pick(['110000000', '210000000', '101000000', '100100000', '5130010089266335', '111110000', '1000010000', '31100000000', '1' + '0110'.repeat(1 + int(6)) + '0000']);
  return text(6, { syl: 0.2, jamo: 0.1 }) + int(100000);
}
const smallNum = max => (rnd() < 0.85 ? 1 + int(max) : pick([0, -1, max + 1, 1.5, NaN, Infinity, max, 100, 1000, 12345, 1e21]));

// ---------- cases ----------
const cases = {
  disassemble: () => [text()],
  disassembleToGroups: () => [text(6)],
  disassembleCompleteCharacter: () => [rnd() < 0.7 ? syllable() : text(2)],
  assemble: () => [Array.from({ length: int(5) }, () => (rnd() < 0.7 ? jamoText() : text(4)))],
  combineCharacter: () => (rnd() < 0.8 ? [choseong(), vowelAny(), jongAny()] : [pick([choseong(), compat(), 'a', 'ㄳ']), vowelAny()]),
  combineVowels: () => [pick(['ㅗ', 'ㅜ', 'ㅡ', 'ㅏ', 'ㅣ', 'a', '']), pick(['ㅏ', 'ㅐ', 'ㅣ', 'ㅓ', 'ㅔ', 'ㅗ', 'b', ''])],
  canBeChoseong: () => [pick([compat(), choseong(), syllable(), 'ㄱㄱ', '', 'a'])],
  canBeJungseong: () => [pick([compat(), vowelAny(), syllable(), 'ㅗㅏ', 'ㅏㅗ', '', 'a'])],
  canBeJongseong: () => [pick([compat(), jongAny(), syllable(), '', 'ㄹㄱ', 'ㄱㄹ'])],
  getChoseong: () => (rnd() < 0.5 ? [text()] : [text(), { keepNonHangul: rnd() < 0.7 }]),
  getJungseong: () => [text()],
  getJongseong: () => [text()],
  hasBatchim: () => [text(4), pick([undefined, { only: 'single' }, { only: 'double' }, {}])],
  josa: () => [rnd() < 0.15 ? pick(['URL', 'API', 'SQL', 'CPU', 'K', 'iOS', 'Mac', '3', '10', '']) : text(4, { syl: 0.8, jamo: 0.05 }), pick(josaPairs)],
  'josa.pick': () => [text(3, { syl: 0.8, jamo: 0.05 }), pick(josaPairs)],
  removeLastCharacter: () => [text(5)],
  convertHangulToQwerty: () => [text(8)],
  convertQwertyToAlphabet: () => [text(8, { syl: 0.1, jamo: 0.1 })],
  convertQwertyToHangul: () => [Array.from({ length: int(14) }, () => (rnd() < 0.8 ? pick([...'qwertyuiopasdfghjklzxcvbnmQWERTOP']) : ascii())).join('') + (rnd() < 0.2 ? text(3) : '')],
  amountToHangul: () => [rnd() < 0.8 ? amountString() : number()],
  numberToHangul: () => (rnd() < 0.5 ? [number()] : [number(), { spacing: rnd() < 0.5 }]),
  numberToHangulMixed: () => (rnd() < 0.5 ? [number()] : [number(), { spacing: rnd() < 0.5 }]),
  days: () => [smallNum(30)],
  susa: () => [smallNum(100), rnd() < 0.5],
  seosusa: () => [rnd() < 0.7 ? smallNum(99) : number()],
  standardizePronunciation: () => (rnd() < 0.3 ? [hangulText()] : [hangulText() + (rnd() < 0.3 ? text(3) : ''), { hardConversion: rnd() < 0.5 }]),
  romanize: () => [rnd() < 0.9 ? hangulText() : text(6)],
};
// JavaScript's Number::toString, which numberToHangul, numberToHangulMixed and amountToHangul
// read digits from: random bit patterns, and values halfway between two shortest candidates.
const bits = new BigUint64Array(1);
const f64 = new Float64Array(bits.buffer);
const toStringCases = () => {
  const r = rnd();
  if (r < 0.4) {
    bits[0] = (BigInt(int(2 ** 32)) << 32n) | BigInt(int(2 ** 32));
    return [Number.isNaN(f64[0]) ? 1 : f64[0]];
  }
  if (r < 0.7) return [(2 ** (44 + int(9)) + int(2 ** 30)) + pick([0.25, 0.75, 0.125, 0.375, 0.625, 0.875, 0.5, 0.0625])];
  if (r < 0.85) return [number()];
  return [Number((rnd() * 10 ** (int(40) - 20)).toPrecision(1 + int(17)))];
};
const v1cases = {
  chosungIncludes: () => {
    const t = hangulText() + (rnd() < 0.3 ? text(3) : '');
    const ch = h.getChoseong(t);
    const q = rnd() < 0.6 && ch.length ? ch.slice(int(ch.length), int(ch.length) + 1 + int(3)) : pick([jamoText(), choseong() + choseong(), 'ㄱ ㅅ', '', ' ', syllable()]);
    return [t, q];
  },
  hangulIncludes: () => {
    const t = hangulText();
    const d = h.disassemble(t);
    const part = d.slice(int(d.length), int(d.length) + 1 + int(5)) || 'ㄱ';
    let q;
    try {
      q = rnd() < 0.6 ? h.assemble([part]) : pick([jamoText(), syllable(), '', 'ㄱ']);
    } catch {
      q = part; // es-hangul's assemble throws on some jamo runs; search for the raw jamo then
    }
    return [t, q];
  },
};

for (const [name, gen] of Object.entries(cases)) {
  const f = name === 'josa.pick' ? h.josa.pick : h[name];
  for (let i = 0; i < N; i++) rec(name, f, gen());
}
for (let i = 0; i < N; i++) rec('numberToString', x => String(x), toStringCases());
for (const [name, gen] of Object.entries(v1cases)) {
  for (let i = 0; i < N; i++) rec(name, v1[name], gen());
}
