// Emphasis next to CJK text: markdown-it 15.0.3 (CommonMark 0.31.2 preset) with and without
// markdown-it-cjk-friendly 3.0.0, on hand-picked Korean/Chinese/Japanese sentences and on
// generated strings (fixed seed). Writes JSON [{md, strict, cjk}] to stdout.
//
//   node cjk_oracle.mjs > cjk-oracle.json
import MarkdownIt from 'markdown-it';
import cjkFriendly from 'markdown-it-cjk-friendly';
import { readFileSync } from 'node:fs';

const strict = new MarkdownIt('commonmark');
const cjk = new MarkdownIt('commonmark').use(cjkFriendly);

const picked = [
  '**굵게**는 중요합니다.',
  '**"인용"**을 했다.',
  '이것은 **강조(괄호)**가 있다.',
  '**이 문장은 굵게.**이어서 씁니다.',
  '*기울임*과 **굵게**와 ***둘 다***.',
  '파일은 **`config.toml`**에 있습니다.',
  '**참고:**아래를 보세요.',
  '결과는 **50%**였다.',
  '**[링크]**를 눌러',
  '「**강조**」라고',
  '**「강조」**라고',
  '이건 __밑줄 강조__는 아니다.',
  '한국어*기울임*한국어',
  '**한국어.**한국어',
  '日本語の**「強調」**です。',
  '中文**强调。**中文',
  '**テスト**です',
  'これは**テスト（括弧）**です。',
  '**⚠️ 주의**: 저장하세요.',
  '**주의⚠️**를 보세요.',
  '葛󠄀**강조**葛󠄀',
  '**🙂**는 이모지',
  'English **bold**text.',
  'a**"b"**c',
  '**ㄱ**은 자음',
  '그는 ***"정말"***이라고 했다.',
  '**1.**항목',
  '~~취소~~는 지원 안 함',
];

// xorshift32, fixed seed
let x = 0x2545f491;
const rnd = (n) => {
  x ^= x << 13; x >>>= 0;
  x ^= x >>> 17;
  x ^= x << 5; x >>>= 0;
  return x % n;
};
const pieces = [
  '*', '*', '**', '**', '***', '_', '__',
  '한국어', '굵게', '는', '을', '가', '漢字', '中文', 'ひらがな', 'カタカナ', 'ㄱ',
  '。', '、', '「', '」', '（', '）', '！', '？', '…', '“', '”', '《', '》', '・', '〜',
  'abc', 'x', '1', '"', "'", '(', ')', '.', ',', '!', '?', '-', ':',
  ' ', ' ', '　', '😀', '€', '♥', '⚠️', '葛\u{E0100}', '︎',
];
const generated = [];
for (let i = 0; i < 4000; i++) {
  const n = 3 + rnd(8);
  let s = '';
  for (let j = 0; j < n; j++) s += pieces[rnd(pieces.length)];
  generated.push(s.trim() || 'x');
}
const out = [...picked, ...generated].map((md) => ({ md, strict: strict.render(md), cjk: cjk.render(md) }));
const pkg = (p) => JSON.parse(readFileSync(new URL(`./node_modules/${p}/package.json`, import.meta.url))).version;
process.stdout.write(JSON.stringify({
  oracle: `markdown-it ${pkg('markdown-it')} + markdown-it-cjk-friendly ${pkg('markdown-it-cjk-friendly')}`,
  cases: out,
}, null, 0) + '\n');
