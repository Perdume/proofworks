// The built pages in a real browser (Playwright + Chromium), opened from file://:
// pick a folder, read the summary, save the result workbook, open the locked
// files with a password, make the locked ZIP copy, try the example, drop folders.
// Checks: no network request at all, no console error (a CSP violation would
// show as one), the counts are the command line's, the downloaded workbook is
// byte for byte the command line's, the locked copy opens with its password only,
// a file that was not read is never counted among those that were.
//
// usage: node e2e.mjs DIST_DIR PISCAN_BIN CASES_DIR [SCREENSHOT_DIR]
import { createRequire } from "node:module";
import { mkdirSync, readFileSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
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

// A folder of a clean file, a photo and, in a subfolder, a list (the number is made up).
const folder = join(tmp, "자료");
mkdirSync(join(folder, "급여"), { recursive: true });
writeFileSync(join(folder, "메모.txt"), "회의는 세 시에 시작해요\n");
writeFileSync(join(folder, "사진.png"), "\x89PNG");
writeFileSync(join(folder, "급여/명단.txt"), "김민준 900101-1234568\n");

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
const finished = (page) => page.waitForSelector("#report:not(.hidden)", { timeout: 60000 });
const tried = (page) => page.waitForFunction(() => /열었어요|열린 문서가 없어요/.test(document.querySelector("#pw-note").textContent), null, { timeout: 60000 });
async function again(page) {
  await page.click("#again");
  await page.waitForFunction(() => window.scrollY === 0);
}
// Files dropped as the desktop does it: the page gets what the browser gives it.
async function drop(page, files) {
  const box = await page.locator("#drop").boundingBox();
  const at = { x: box.x + 40, y: box.y + 20, data: { items: [], files, dragOperationsMask: 1 } };
  const cdp = await page.context().newCDPSession(page);
  for (const type of ["dragEnter", "dragOver", "drop"]) await cdp.send("Input.dispatchDragEvent", { type, ...at });
  await finished(page);
}
// A dropped folder in which a file and a subfolder cannot be opened: runs in the page.
function dropUnreadable(handles) {
  const no = () => new DOMException("", "NotReadableError");
  const file = (name, text) => ({
    kind: "file", name, isDirectory: false,
    getFile: async () => { if (text) return new File([text], name); throw no(); },
    file: (ok, bad) => (text ? ok(new File([text], name)) : bad(no())),
  });
  const folder = (name, list) => ({
    kind: "directory", name, isDirectory: true,
    async *values() { if (!list) throw no(); yield* list; },
    createReader: () => ({ readEntries: (ok, bad) => (list ? ok(list.splice(0)) : bad(no())) }),
  });
  const top = folder("2024", [file("메모.txt", "회의는 세 시에 시작해요"), file("명단.xlsx"), folder("급여")]);
  const item = { kind: "file", getAsFile: () => null, webkitGetAsEntry: () => top };
  if (handles) item.getAsFileSystemHandle = async () => top;
  // a file that is on no disk, as a mail program gives its attachment
  const loose = { kind: "file", getAsFile: () => new File(["회의는 세 시에 시작해요"], "첨부.txt"), webkitGetAsEntry: () => null };
  const e = new Event("drop", { cancelable: true });
  Object.defineProperty(e, "dataTransfer", { value: { items: [item, loose] } });
  document.querySelector("#drop").dispatchEvent(e);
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
  await finished(page);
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
  await tried(page);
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

  // opened is what can be read now: the copy, though files in it keep a password of their own; not an
  // old .xls, whose lock is not opened here, nor a copy packed in a way that is not read
  const copy = readFileSync(zip);
  const packed = Buffer.from(copy);
  const field = Buffer.from([1, 0x99, 7, 0]);
  for (let i = packed.indexOf(field); i >= 0; i = packed.indexOf(field, i + 1)) packed[i + 9] = 14;
  const xls = Buffer.from([9, 8, 16, 0, 0, 6, 5, 0, ...Array(12).fill(0), 0x2f, 0, 54, 0, 1, 0, 1, 0, 1, 0, ...Array(48).fill(7)]);
  for (const [buffer, words] of [[copy, "암호로 1개를 열었어요."], [packed, "이 암호로 열린 문서가 없어요."]]) {
    await again(page);
    await page.setInputFiles("#files", [{ name: "사본.zip", mimeType: "application/zip", buffer }, { name: "옛 명단.xls", mimeType: "application/vnd.ms-excel", buffer: xls }]);
    await finished(page);
    await page.fill("#pw", "pa55word");
    await page.click("#pw-go");
    await tried(page);
    const said = await page.textContent("#pw-note");
    expect(said === words, `${name}: "${said}" after a password, want "${words}"`);
  }

  // the example folder
  await page.click("#again");
  await page.click("#try");
  await page.waitForFunction(() => /찾았어요/.test(document.querySelector("#verdict h2")?.textContent || "") && !document.querySelector("#report").classList.contains("hidden"), null, { timeout: 60000 });
  c = await cards(page);
  expect(c.join() === "2,2,1", `${name}: example cards ${c}`);

  // dropped: a folder, and a single file
  await again(page);
  await drop(page, [folder]);
  c = await cards(page);
  expect(c.join() === "1,0,1", `${name}: cards ${c} for a dropped folder`);
  const at = await page.textContent("#rows .path");
  expect(at === "자료/급여/명단.txt", `${name}: ${at} for a file of a dropped folder`);
  await again(page);
  await drop(page, [join(folder, "메모.txt")]);
  c = await cards(page);
  expect(c.join() === "0,0,0", `${name}: cards ${c} for a dropped file`);

  // what cannot be opened is listed, by handles (Chrome, Edge) and by entries (Firefox, Safari)
  for (const handles of [true, false]) {
    await again(page);
    await page.evaluate(dropUnreadable, handles);
    await finished(page);
    c = await cards(page);
    const verdict = await page.textContent("#verdict");
    const paths = await page.locator("#rows .path").allTextContents();
    expect(c.join() === "0,2,0" && ["읽지 못한 문서가 있어요", "파일 4개"].every((w) => verdict.includes(w)) && paths.join() === "2024/명단.xlsx,2024/급여/",
      `${name}: with a file and a folder that cannot be opened, cards ${c}, "${verdict}", rows ${paths}`);
  }

  // a photo that was skipped is not among the files read
  const photo = join(folder, "사진.png");
  for (const [files, words] of [[[join(folder, "메모.txt"), photo], ["문서 1개", "건너뛴 파일 1개"]], [[photo], ["살펴볼 문서가 없어요"]]]) {
    await again(page);
    await page.setInputFiles("#files", files);
    await finished(page);
    const verdict = await page.textContent("#verdict");
    expect(words.every((w) => verdict.includes(w)), `${name}: "${verdict}" does not say ${words}`);
  }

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
console.log(`e2e: ${pages} pages: a folder of ${plain.found} files with finds, ${plain.unread} unread and ${plain.skipped} skipped as the command line counts; workbook byte-identical before and after a password; the locked copy opens with its password only; example shown; a dropped folder is read, what cannot be opened is listed; 0 network requests, 0 console errors`);
