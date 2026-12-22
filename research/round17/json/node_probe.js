const fs = require("fs");
const data = JSON.parse(fs.readFileSync(require("path").join(__dirname, "cases.json"), "utf8"));
function render(v) {
  if (v === null) return "null";
  if (typeof v === "number") {
    if (!Number.isFinite(v)) return "f:" + String(v);
    if (Object.is(v, -0)) return "i:-0"; // String(-0) is "0"
    return (Number.isInteger(v) ? "i:" : "f:") + String(v);
  }
  if (typeof v === "string") return "s:" + JSON.stringify(v).slice(1, -1);
  if (typeof v === "object") {
    return "{" + Object.entries(v).map(([k, val]) => `${k}:${render(val)}`).join(",") + "}";
  }
  return String(v);
}
const out = {};
for (const [name, doc] of Object.entries(data.cases)) {
  try {
    out[name] = render(JSON.parse(doc));
  } catch (e) {
    out[name] = "ERR:" + e.name;
  }
}
fs.writeFileSync(require("path").join(__dirname, "o_node.json"), JSON.stringify({ "node JSON.parse": out }));
console.log("node done");
