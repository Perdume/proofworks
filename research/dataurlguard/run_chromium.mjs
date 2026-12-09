// Oracle: Chromium's fetch() on every corpus input, from an about:blank page.
// Usage: node run_chromium.mjs CORPUS. Prints {"chromium-fetch": [...], "version": "..."}.
import { readFileSync } from 'node:fs';
import { createRequire } from 'node:module';
const require = createRequire(import.meta.url);
const { chromium } = require('playwright');

const corpus = JSON.parse(readFileSync(process.argv[2], 'utf8'));
const browser = await chromium.launch();
const page = await browser.newPage();
await page.goto('about:blank');
const rows = await page.evaluate(async (inputs) => {
  const hex = (b) => Array.from(new Uint8Array(b), (x) => x.toString(16).padStart(2, '0')).join('');
  const out = [];
  for (const inp of inputs) {
    try {
      const r = await fetch(inp);
      out.push([1, r.headers.get('content-type'), hex(await r.arrayBuffer())]);
    } catch (e) {
      out.push([0, e.name]);
    }
  }
  return out;
}, corpus);
const version = browser.version();
await browser.close();
process.stdout.write(JSON.stringify({ 'chromium-fetch': rows, version }) + '\n');
