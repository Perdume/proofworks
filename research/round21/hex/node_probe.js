// Node Buffer.from(s, "hex") over cases.txt -> o_node.txt. Run with: node node_probe.js
// (cases.txt spells a tab as the two characters \t, like gp.go)
const fs = require("fs");
const path = require("path");
const cases = fs.readFileSync(path.join(__dirname, "cases.txt"), "utf8").split("\n").slice(0, -1)
  .map((l) => l.split("\\t").join("\t"));
const out = cases.map((l) => {
  const b = Buffer.from(l, "hex");
  return `ND\t${JSON.stringify(l)}\t${b.toString("hex")} (len ${b.length})\n`;
});
fs.writeFileSync(path.join(__dirname, "o_node.txt"), out.join(""));
