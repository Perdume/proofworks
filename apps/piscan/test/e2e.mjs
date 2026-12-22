// The built pages in a real browser (Playwright + Chromium), opened from file://:
// pick a folder, read the summary, save the result workbook, open the locked
// files with a password, make the locked ZIP copy, try the example.
// Checks: no network request at all, no console error (a CSP violation would
// show as one), the counts are the command line's, the downloaded workbook is
// byte for byte the command line's, the locked copy opens with its password only.
//
// usage: node e2e.mjs DIST_DIR PISCAN_BIN CASES_DIR [SCREENSHOT_DIR]
import { createRequire } from "node:module";
import { readFileSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { spawnSync } from "node:child_process";
import { basename, dirname, join, resolve } from "node:path";
import { tmpdir } from "node:os";
import { pathToFileURL } from "node:url";

// Playwright is installed globally in the gate environment (require() finds it, import does not).
const { chromium } = createRequire(import.meta.url)("playwright");

const [dist, bin, casesArg, shots] = process.argv.slice(2);
const cases = resolve(casesArg);
const year = String(new Date().getFullYear());
const tmp = mkdtempSync(join(tmpdir(), "piscan-e2e-"));
const failures = [];
const expect = (ok, msg) => ok || failures.push(msg);
const pw = join(tmp, "pw.txt");
writeFileSync(pw, "1234\n");

// The command line from the folder's parent, so its paths are the page's (cases/…).
function cli(args) {
  const r = spawnSync(resolve(bin), args, { cwd: dirname(cases), encoding: "utf8", maxBuffer: 1 << 28 });
  if (r.status !== 0 && r.status !== 1) throw new Error(`piscan ${args.join(" ")}: exit ${r.status} ${r.stderr}`);
  return r.stdout;
}
function want(extra) {
  const lines = cli(["scan", "--json", "--fail-on", "never", "--year", year, ...extra, basename(cases)]).trim().split("\n").map((l) => JSON.parse(l));
  return {
    found: lines.filter((j) => j.sure + j.check > 0).length,
    unread: lines.filter((j) => j.incomplete).length,
    skipped: lines.filter((j) => j.status === "skipped").length,
    picked: lines.filter((j) => j.sure > 0),
    by: Object.fromEntries(lines.map((j) => [j.input, j])),
  };
}
function cards(page) {
  return page.$$eval("#cards .card b", (bs) => bs.map((b) => Number(b.textContent.replace(/[^0-9]/g, ""))));
}
async function download(page, button, to) {
  const [dl] = await Promise.all([page.waitForEvent("download", { timeout: 30000 }), page.click(button)]);
  await dl.saveAs(to);
  return dl.suggestedFilename();
}

// A UTF-8 locale, as on any desktop: without one Chromium saves every
// non-ASCII download name as "download", and the renderer can hang on Korean paths.
const browser = await chromium.launch({ env: { ...process.env, LANG: "C.UTF-8", LC_ALL: "C.UTF-8" } });
const plain = want([]);
const opened = want(["--password-file", pw]);
let pages = 0;
for (const name of ["piscan.html", "piscan.artifact.html"]) {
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

  // a folder
  await page.setInputFiles("#folder", cases);
  await page.waitForSelector("#report:not(.hidden)", { timeout: 60000 });
  let c = await cards(page);
  expect(c.join() === [plain.found, plain.unread, plain.skipped].join(), `${name}: cards ${c}, want ${plain.found},${plain.unread},${plain.skipped}`);
  expect((await page.textContent("#verdict h2")).includes("찾았어요"), `${name}: verdict`);
  const rows = await page.locator("#rows > tr:not(.member)").count();
  expect(rows === plain.found, `${name}: ${rows} rows under 개인정보 있음, want ${plain.found}`);
  if (shots && name === "piscan.html") await page.screenshot({ path: join(shots, "report.png"), fullPage: true });

  // the result workbook = the command line's
  const got = join(tmp, "got.xlsx");
  const fname = await download(page, "#save", got);
  const ref = join(tmp, "ref.xlsx");
  rmSync(ref, { force: true });
  cli(["report", "--fail-on", "never", "--year", year, "-o", ref, basename(cases)]);
  expect(readFileSync(got).equals(readFileSync(ref)), `${name}: downloaded workbook differs from the command line's`);
  expect(/^개인정보-점검결과-\d{8}\.xlsx$/.test(fname), `${name}: workbook name ${fname}`);

  // the locked files, with their password
  await page.fill("#pw", "1234");
  await page.click("#pw-go");
  await page.waitForFunction(() => /열었어요|열린 문서가 없어요/.test(document.querySelector("#pw-note").textContent), null, { timeout: 60000 });
  c = await cards(page);
  expect(c.join() === [opened.found, opened.unread, opened.skipped].join(), `${name}: after the password, cards ${c}, want ${opened.found},${opened.unread},${opened.skipped}`);
  const got2 = join(tmp, "got2.xlsx");
  await download(page, "#save", got2);
  rmSync(ref);
  cli(["report", "--fail-on", "never", "--year", year, "--password-file", pw, "-o", ref, basename(cases)]);
  expect(readFileSync(got2).equals(readFileSync(ref)), `${name}: workbook after the password differs from the command line's`);

  // the locked copy of the files with sure finds
  const picked = Number(await page.textContent("#lock-n"));
  expect(picked === opened.picked.length, `${name}: ${picked} files picked, want ${opened.picked.length}`);
  await page.fill("#lock-pw", "abc");
  await page.fill("#lock-pw2", "abc");
  await page.click("#lock");
  expect((await page.textContent("#lock-note")).includes("4자"), `${name}: short password not refused`);
  await page.fill("#lock-pw", "pa55word");
  await page.fill("#lock-pw2", "pa55word");
  const zip = join(tmp, "copy.zip");
  const zname = await download(page, "#lock", zip);
  expect(/^개인정보-암호사본-\d{8}\.zip$/.test(zname), `${name}: copy name ${zname}`);
  const zpw = join(tmp, "zpw.txt");
  writeFileSync(zpw, "pa55word\n");
  const inside = JSON.parse(cli(["scan", "--json", "--fail-on", "never", "--password-file", zpw, zip]));
  // files that needed 1234 stay locked inside the copy (it only knows pa55word)
  const sure = opened.picked.reduce((a, j) => a + plain.by[j.input].sure, 0);
  const incomplete = opened.picked.some((j) => plain.by[j.input].incomplete);
  expect(inside.entries.length === picked && inside.incomplete === incomplete && inside.sure === sure,
    `${name}: the copy holds ${inside.entries.length} files, ${inside.sure} sure finds (incomplete ${inside.incomplete}), want ${picked}, ${sure} (${incomplete})`);
  const closed = JSON.parse(cli(["scan", "--json", "--fail-on", "never", zip]));
  expect(closed.entries.every((e) => e.why === "locked"), `${name}: the copy opens without its password`);
  if (shots && name === "piscan.html") await page.screenshot({ path: join(shots, "locked.png"), fullPage: true });

  // the example folder
  await page.click("#again");
  await page.click("#try");
  await page.waitForFunction(() => /찾았어요/.test(document.querySelector("#verdict h2")?.textContent || "") && !document.querySelector("#report").classList.contains("hidden"), null, { timeout: 60000 });
  c = await cards(page);
  expect(c.join() === "2,2,1", `${name}: example cards ${c}`);

  expect(network.length === 0, `${name}: network requests ${network.join(", ")}`);
  expect(errors.length === 0, `${name}: console errors ${errors.join(" | ")}`);
  await ctx.close();
  pages++;
}
await browser.close();
rmSync(tmp, { recursive: true, force: true });
if (failures.length) {
  console.error(failures.join("\n"));
  process.exit(1);
}
console.log(`e2e: ${pages} pages: a folder of ${plain.found} files with finds, ${plain.unread} unread and ${plain.skipped} skipped as the command line counts; workbook byte-identical before and after a password; the locked copy opens with its password only; example shown; 0 network requests, 0 console errors`);
