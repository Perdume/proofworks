// Chromium oracle: <input type=email>, programmatic .value = s, then
// .value (after the type's value sanitization) and .validity.typeMismatch.
//   node run.js < corpus.hex > chromium.jsonl
// Output: {"a": "<hex of the sanitized value>"} when the value is non-empty and
// not a type mismatch, else {"r": 1, "v": "<hex of the sanitized value>"}.
// Uses the Playwright-bundled Chromium (PLAYWRIGHT_BROWSERS_PATH / default).
const { chromium } = require('playwright');
const readline = require('readline');

async function main() {
  const lines = [];
  const rl = readline.createInterface({ input: process.stdin, crlfDelay: Infinity });
  for await (const l of rl) lines.push(Buffer.from(l, 'hex').toString('utf8'));
  const browser = await chromium.launch();
  const page = await browser.newPage();
  await page.setContent('<input type=email id=e>');
  const version = browser.version();
  process.stderr.write(`chromium ${version}\n`);
  const out = [];
  const B = 4000;
  for (let i = 0; i < lines.length; i += B) {
    const batch = lines.slice(i, i + B);
    const res = await page.evaluate((xs) => {
      const e = document.getElementById('e');
      return xs.map((s) => { e.value = s; return [e.value, e.validity.typeMismatch]; });
    }, batch);
    for (const [v, mismatch] of res) {
      const h = Buffer.from(v, 'utf8').toString('hex');
      out.push(v !== '' && !mismatch ? JSON.stringify({ a: h }) : JSON.stringify({ r: 1, v: h }));
    }
  }
  await browser.close();
  process.stdout.write(out.join('\n') + (out.length ? '\n' : ''));
}
main().catch((e) => { console.error(e); process.exit(1); });
