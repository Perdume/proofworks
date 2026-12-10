// Random CommonMark inputs (fixed seed) rendered by commonmark.js 0.31.2, the reference
// JavaScript implementation of the same specification version.
// Writes JSON {oracle, cases: [{md, html}]} to stdout.
//
//   node commonmark_oracle.mjs > commonmark-oracle.json
import { Parser, HtmlRenderer } from 'commonmark';
import { readFileSync } from 'node:fs';

const reader = new Parser();
const writer = new HtmlRenderer();
const render = (s) => writer.render(reader.parse(s));

let x = 0x6d647061;
const rnd = (n) => {
  x ^= x << 13; x >>>= 0;
  x ^= x >>> 17;
  x ^= x << 5; x >>>= 0;
  return x % n;
};
const pieces = [
  '*', '**', '_', '__', '`', '```', '~~~', '[', ']', '(', ')', '![', '<', '>', '!', '&amp;', '&#35;', '&copy;',
  '\\', '\n', '\n\n', '\t', ' ', '  ', '    ', '#', '##', '-', '---', '+', '=', '1.', '2)', '"', "'", 'a', 'b',
  'foo', 'http://x.y', '<http://a.b>', '<a@b.c>', '<div>', '</div>', '<!-- c -->', '<span>', '[a]: /u "t"\n',
  '[a]', '[a][]', '[b](/v)', '> ', '- ', '* ', '1. ', '강조', '。', 'é', 'ẞ', 'ss', '%20', '|',
];
const cases = [];
for (let i = 0; i < 5000; i++) {
  const n = 1 + rnd(24);
  let s = '';
  for (let j = 0; j < n; j++) s += pieces[rnd(pieces.length)];
  cases.push({ md: s, html: render(s) });
}
const pkg = (p) => JSON.parse(readFileSync(new URL(`./node_modules/${p}/package.json`, import.meta.url))).version;
process.stdout.write(JSON.stringify({ oracle: `commonmark.js ${pkg('commonmark')}`, cases }) + '\n');
