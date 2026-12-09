// The built pages in a real browser (Playwright + Chromium), opened from file://:
// drop a workbook, read the report, make the recommended copy and download it.
// Checks: no network request at all, no console error (a CSP violation would
// show as one), the report says what the command line says, the downloaded
// copy is byte for byte the command line's copy, refusals are shown in words.
//
// usage: node e2e.mjs DIST_DIR SENDCHECK_BIN CASES_DIR [SCREENSHOT_DIR]
import { createRequire } from "node:module";
import { readFileSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { execFileSync } from "node:child_process";
import { join, resolve } from "node:path";
import { tmpdir } from "node:os";
import { pathToFileURL } from "node:url";

// Playwright is installed globally in the gate environment (require() finds it, import does not).
const { chromium } = createRequire(import.meta.url)("playwright");

const [dist, bin, cases, shots] = process.argv.slice(2);
const year = String(new Date().getFullYear());
const tmp = mkdtempSync(join(tmpdir(), "sendcheck-e2e-"));
const failures = [];
const expect = (ok, msg) => ok || failures.push(msg);

function cli(args) {
  try {
    return execFileSync(bin, args, { encoding: "utf8" });
  } catch (e) {
    return e.stdout;
  }
}

// A UTF-8 locale, as on any desktop: without one Chromium saves every
// non-ASCII download name as "download".
const browser = await chromium.launch({ env: { ...process.env, LANG: "C.UTF-8", LC_ALL: "C.UTF-8" } });
let steps = 0;
for (const name of ["sendcheck.html", "sendcheck.artifact.html"]) {
  const ctx = await browser.newContext({ acceptDownloads: true, viewport: { width: 1200, height: 900 } });
  const page = await ctx.newPage();
  const network = [];
  const errors = [];
  page.on("request", (r) => {
    const u = r.url();
    if (!/^(file|blob|data):/.test(u)) network.push(u);
  });
  page.on("console", (m) => m.type() === "error" && errors.push(m.text()));
  page.on("pageerror", (e) => errors.push(String(e)));
  await page.goto(pathToFileURL(resolve(dist, name)).href);

  for (const file of ["demo-mixed.xlsx", "referenced-hidden-sheet.xlsx", "control-decoys.xlsx"]) {
    const path = join(cases, file);
    const want = JSON.parse(cli(["check", path, "--json", "--year", year]));
    await page.setInputFiles("#file", path);
    await page.waitForFunction((h) => document.querySelector("#verdict h2")?.textContent === h, want.headline, { timeout: 30000 });
    const cards = await page.locator("#hidden .card").count();
    expect(cards === Math.max(want.hidden.length, 1), `${name} ${file}: ${cards} hidden cards, want ${want.hidden.length}`);
    const warnings = await page.locator("#warnings li").count();
    expect(warnings === want.warnings.length, `${name} ${file}: ${warnings} warnings, want ${want.warnings.length}`);
    if (shots && file === "demo-mixed.xlsx" && name === "sendcheck.html") await page.screenshot({ path: join(shots, "report.png"), fullPage: true });
    await page.click("#make");
    await page.waitForSelector("#download", { timeout: 30000 });
    const [dl] = await Promise.all([page.waitForEvent("download"), page.click("#download")]);
    const got = join(tmp, "got.xlsx");
    await dl.saveAs(got);
    const ref = join(tmp, "ref.xlsx");
    cli(["copy", path, ref, "--year", year]);
    expect(readFileSync(got).equals(readFileSync(ref)), `${name} ${file}: downloaded copy differs from the command line's`);
    expect(dl.suggestedFilename() === file.replace(".xlsx", "-보내기용.xlsx"), `${name} ${file}: file name ${dl.suggestedFilename()}`);
    if (shots && file === "demo-mixed.xlsx" && name === "sendcheck.html") await page.screenshot({ path: join(shots, "copy.png"), fullPage: true });
    await page.click("#again");
    steps++;
  }
  // The built-in example.
  await page.click("#try");
  await page.waitForSelector("#verdict h2", { timeout: 30000 });
  expect((await page.textContent("#verdict h2")).includes("개인정보"), `${name}: example shows no personal data`);
  // A file that is not a workbook is refused in words.
  const txt = join(tmp, "memo.txt");
  writeFileSync(txt, "그냥 메모");
  await page.setInputFiles("#file", txt);
  await page.waitForSelector("#error:not(.hidden)", { timeout: 30000 });
  expect((await page.textContent("#error")).includes("엑셀 파일"), `${name}: refusal text`);
  expect(network.length === 0, `${name}: network requests ${network.join(", ")}`);
  expect(errors.length === 0, `${name}: console errors ${errors.join(" | ")}`);
  await ctx.close();
}
await browser.close();
rmSync(tmp, { recursive: true, force: true });
if (failures.length) {
  console.error(failures.join("\n"));
  process.exit(1);
}
console.log(`e2e: 2 pages x ${steps / 2} workbooks dropped, reports match the command line, downloaded copies byte-identical, example and refusal shown, 0 network requests, 0 console errors`);
