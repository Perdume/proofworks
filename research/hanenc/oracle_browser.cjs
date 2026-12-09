// Digests of what Chromium's TextDecoder('euc-kr') does (Playwright's bundled Chromium),
// in the serialization of oracle.py: per input, u32 LE count then u32 LE code points.
// Prints one JSON object. Node's own TextDecoder is not used: it decodes 'euc-kr' as
// KS X 1001 only (see crates/hanenc/FINDINGS.md).
const { chromium } = require('playwright');
const { createHash } = require('node:crypto');

(async () => {
  const browser = await chromium.launch();
  const page = await browser.newPage();
  const rows = await page.evaluate(() => {
    const td = new TextDecoder('euc-kr');
    const out = { single: [], pairs: [] };
    for (let b = 0; b <= 0xff; b++) out.single.push(Array.from(td.decode(Uint8Array.of(b)), (c) => c.codePointAt(0)));
    for (let lead = 0x81; lead <= 0xfe; lead++)
      for (let trail = 0; trail <= 0xff; trail++)
        out.pairs.push(Array.from(td.decode(Uint8Array.of(lead, trail)), (c) => c.codePointAt(0)));
    return out;
  });
  const version = browser.version();
  await browser.close();
  const digest = (list) => {
    const h = createHash('sha256');
    for (const cps of list) {
      const b = Buffer.alloc(4 * (cps.length + 1));
      b.writeUInt32LE(cps.length, 0);
      cps.forEach((cp, i) => b.writeUInt32LE(cp, 4 * (i + 1)));
      h.update(b);
    }
    return h.digest('hex');
  };
  console.log(JSON.stringify({
    chromium: version,
    'cp949-decode-pairs': [rows.pairs.length, digest(rows.pairs)],
    'cp949-decode-single': [rows.single.length, digest(rows.single)],
  }));
})();
