// Node's String.prototype.normalize (ICU) over crates/unorm/tests/data/oracle-cases.txt.
// usage: node node_probe.js > ../../../crates/unorm/tests/data/oracle-node.txt
// Line per case: F;NFC;NFD;NFKC;NFKD where F is A when every code point of the
// input is assigned in this ICU's Unicode version (\p{Assigned}) and U
// otherwise. A form field is empty when the form leaves the input unchanged,
// "c" when NFKC equals NFC, "d" when NFKD equals NFD, "k" when NFKD equals
// NFKC, else the result as hex code points.
"use strict";
const fs = require("fs");
const path = require("path");
const hex = (s) => Array.from(s, (c) => c.codePointAt(0).toString(16).toUpperCase().padStart(4, "0")).join(" ");
const lines = fs.readFileSync(path.join(__dirname, "../../../crates/unorm/tests/data/oracle-cases.txt"), "utf8").split("\n").filter((l) => l.length);
const out = [`# String.prototype.normalize, ICU Unicode ${process.versions.unicode}`];
for (const l of lines) {
  const s = String.fromCodePoint(...l.split(" ").map((h) => parseInt(h, 16)));
  const assigned = Array.from(s).every((c) => /^\p{Assigned}$/u.test(c));
  const n = ["NFC", "NFD", "NFKC", "NFKD"].map((form) => s.normalize(form));
  const f = n.map((x, i) => (x === s ? "" : i === 2 && x === n[0] ? "c" : i === 3 && x === n[1] ? "d" : i === 3 && x === n[2] ? "k" : hex(x)));
  out.push((assigned ? "A" : "U") + ";" + f.join(";"));
}
process.stdout.write(out.join("\n") + "\n");
