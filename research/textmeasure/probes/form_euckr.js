// Chromium probe for textmeasure::legacy::form_bytes: what a <textarea> in a
// form on a page labelled EUC-KR submits. Characters the encoding (WHATWG
// euc-kr, i.e. CP949) has are sent as their bytes, others as the decimal
// reference &#N;, line breaks as CR LF. Prints one line per text: its code
// points (hex), the number of bytes Chromium sent (after percent-decoding)
// and those bytes as latin1.
//   NODE_PATH=$(npm root -g) node form_euckr.js                 # built-in cases
//   NODE_PATH=$(npm root -g) node form_euckr.js - < corpus.jsonl  # one JSON string per line
const http = require("http");
const { chromium } = require("playwright");
const fs = require("fs");
const BUILT_IN = ["\uAC00", "\uB620", "A", "\u20AC", "\u{1F600}", "\uAC00\u{1F600}\uB098", "\u00E9", "e\u0301", "\u{20000}",
  "\u{1F44D}\u{1F3FD}", "\uD55C\uAE00 OK", "\u3000", "\u2460", "\u00A0", "~", "a\nb", "a\r\nb", "a\rb"];
const TEXTS = process.argv[2] === "-" ? fs.readFileSync(0, "utf8").split("\n").filter((l) => l).map((l) => JSON.parse(l)) : BUILT_IN;
let got = null;
const server = http.createServer((req, res) => {
  if (req.method === "POST") {
    const chunks = [];
    req.on("data", (d) => chunks.push(d));
    req.on("end", () => { got = Buffer.concat(chunks).toString("latin1"); res.end("ok"); });
    return;
  }
  res.setHeader("content-type", "text/html; charset=euc-kr");
  res.end('<meta charset="euc-kr"><form method=post action=/x><textarea name=t></textarea><button>go</button></form>');
});
function decode(body) {
  // application/x-www-form-urlencoded: t=<percent-encoded bytes>, '+' for space.
  const v = body.slice(2).replace(/\+/g, " ");
  const out = [];
  for (let i = 0; i < v.length; i++) {
    if (v[i] === "%") { out.push(parseInt(v.slice(i + 1, i + 3), 16)); i += 2; } else out.push(v.charCodeAt(i));
  }
  return Buffer.from(out);
}
server.listen(0, async () => {
  const port = server.address().port;
  const browser = await chromium.launch();
  const page = await browser.newPage();
  for (const t of TEXTS) {
    await page.goto(`http://127.0.0.1:${port}/`);
    await page.$eval("textarea", (e, v) => { e.value = v; }, t);
    got = null;
    await Promise.all([page.waitForNavigation(), page.click("button")]);
    const bytes = decode(got);
    const cps = [...t].map((c) => c.codePointAt(0).toString(16).toUpperCase().padStart(4, "0")).join(" ");
    console.log(`${cps}\t${bytes.length}\t${JSON.stringify(bytes.toString("latin1"))}`);
  }
  await browser.close();
  server.close();
});
