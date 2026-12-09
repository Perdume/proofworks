// Grapheme oracle: Intl.Segmenter (granularity "grapheme") of this Node's ICU.
//   node segment.js < corpus.txt > icu.txt
// Each output line: the code point length of every segment of the input line.
// Refuses to run unless ICU implements Unicode 17.0 (the version of the tables).
"use strict";
const want = "17.0";
if (process.versions.unicode !== want) {
  process.stderr.write(`segment.js: Node ICU ${process.versions.icu} implements Unicode ${process.versions.unicode}, need ${want}\n`);
  process.exit(2);
}
const seg = new Intl.Segmenter("und", { granularity: "grapheme" });
const input = require("fs").readFileSync(0, "utf8");
const out = [];
for (const line of input.split("\n")) {
  if (line === "") continue;
  const s = String.fromCodePoint(...line.split(" ").map((h) => parseInt(h, 16)));
  const lens = [];
  for (const { segment } of seg.segment(s)) lens.push([...segment].length);
  out.push(lens.join(" "));
}
process.stdout.write(out.join("\n") + "\n");
