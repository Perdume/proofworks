// Node parseInt(s, 10) / parseInt(s) / Number(s) over cases.txt -> o_node.txt.
// Run with: node node_probe.js
const fs = require("fs");
const path = require("path");
const cases = fs.readFileSync(path.join(__dirname, "cases.txt"), "utf8").split("\n").slice(0, -1);
const out = cases.map((l) =>
  `ND\t${JSON.stringify(l)}\tparseInt10=${parseInt(l, 10)}\tparseIntAuto=${parseInt(l)}\tNumber=${Number(l)}\n`);
fs.writeFileSync(path.join(__dirname, "o_node.txt"), out.join(""));
