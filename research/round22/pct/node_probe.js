// Node decodeURIComponent over cases.txt -> o_node.txt. Run with: node node_probe.js
const fs = require("fs");
const path = require("path");
const cases = fs.readFileSync(path.join(__dirname, "cases.txt"), "utf8").split("\n").slice(0, -1);
const out = cases.map((l) => {
  let r;
  try {
    r = JSON.stringify(decodeURIComponent(l));
  } catch (e) {
    r = `ERR(${e.name})`;
  }
  return `ND\t${JSON.stringify(l)}\tdecodeURIComponent=${r}\n`;
});
fs.writeFileSync(path.join(__dirname, "o_node.txt"), out.join(""));
