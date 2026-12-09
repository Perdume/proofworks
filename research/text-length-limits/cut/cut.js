// The longest start of `text` at most `max` long, cut between grapheme clusters.
// unitLength measures one cluster: (s) => s.length for UTF-16 units (JavaScript
// .length, HTML maxlength), (s) => [...s].length for code points,
// (s) => new TextEncoder().encode(s).length for UTF-8 bytes, () => 1 for clusters.
function cut(text, max, unitLength = (s) => s.length) {
  let used = 0, end = 0;
  for (const { segment, index } of new Intl.Segmenter().segment(text)) {
    const n = unitLength(segment);
    if (used + n > max) break;
    used += n;
    end = index + segment.length;
  }
  return text.slice(0, end);
}

// cut.sh: each input line is "UNIT MAX HEX..." (code points); prints the cut as hex.
const units = { utf16: (s) => s.length, code_points: (s) => [...s].length,
  utf8: (s) => new TextEncoder().encode(s).length, graphemes: () => 1 };
for (const line of require("fs").readFileSync(0, "utf8").split("\n")) {
  if (!line) continue;
  const [unit, max, ...hex] = line.split(" ");
  const out = cut(String.fromCodePoint(...hex.map((h) => parseInt(h, 16))), Number(max), units[unit]);
  console.log([...out].map((c) => c.codePointAt(0).toString(16).toUpperCase().padStart(4, "0")).join(" "));
}
