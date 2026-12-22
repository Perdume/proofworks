// End-to-end in Chromium (Playwright): open each edition of dist/ from file://, read an
// Excel address list, check the notes and the columns found, lay the labels out on other
// sheets with other options, change a column by hand, paste a list and print it on
// envelopes, try a measured sheet, a CP949 CSV on the 65-cell sheet and an HTML ".xls" on
// large envelopes, correct a list with a title above its headings and choose it again, a
// first cell the sheet does not have, refuse a PDF. Every printout the page saves must
// equal, byte for byte, what the CLI prints for the same list and options. The artifact
// edition hides the print button and saves through the viewer's downloads capability
// (stood in for here).
//
// Then the paper: Chromium prints the stand-alone page itself and the saved printouts to
// PDF, and research/labelprint/pdfcheck.py (pdfplumber) finds every line of every label
// within 1 mm of where the engine (the CLI's layout --json) put it, inside its cell.
// Fails on any network request, console error or page error.
//
//   node apps/labelprint/tests/e2e.js [screenshot dir]
'use strict';
const fs = require('node:fs');
const os = require('node:os');
const path = require('node:path');
const { execFileSync } = require('node:child_process');
const { chromium } = require('playwright');

const APP = path.join(__dirname, '..');
const ROOT = path.join(APP, '..', '..');
const CLI = path.join(ROOT, 'target', 'release', 'labelprint');
const PDFCHECK = path.join(ROOT, 'research', 'labelprint', 'pdfcheck.py');
const FX = path.join(__dirname, 'fixtures');
const XLSX = path.join(FX, '주소록.xlsx');
const shots = process.argv[2];
const tmp = fs.mkdtempSync(path.join(os.tmpdir(), 'labelprint-e2e-'));
const must = (ok, msg) => { if (!ok) throw new Error(msg); };
const cli = (args) => execFileSync(CLI, args, { maxBuffer: 64 << 20 });
let files = 0;
const scratch = (name, bytes) => { const p = path.join(tmp, `${++files}-${name}`); fs.writeFileSync(p, bytes); return p; };

let pdfChecks = 0;
function pdfcheck(layoutArgs, pdf, what) {
  const lj = scratch('layout.json', cli(['layout', '--json', ...layoutArgs]));
  let out;
  try { out = execFileSync('python3', [PDFCHECK, lj, pdf]).toString().trim(); } catch (e) {
    throw new Error(`${what}: the printed PDF does not match the layout\n${e.stdout || ''}${e.stderr || ''}`);
  }
  pdfChecks++;
  console.log(`  ${what}: ${out.replace(/^pdfcheck [^:]*: /, '')}`);
}

// the pasted list (UTF-8, tab-separated, no heading row)
const PASTED = '김민준\t04524\t서울특별시 중구 세종대로 110\n이서연\t47545\t부산광역시 연제구 중앙대로 1001\n박도윤\t63122\t제주특별자치도 제주시 문연로 6\n';
const SENDER = '서울특별시 중구 세종대로 110\n서울시청 총무과';

(async () => {
  execFileSync('cargo', ['build', '-q', '--release', '-p', 'labelprint', '--bin', 'labelprint'], { cwd: ROOT, stdio: 'inherit' });
  // the CLI reads the pasted list under the name the page gives it
  const PASTE_FILE = path.join(tmp, '붙여넣은 주소.txt');
  fs.writeFileSync(PASTE_FILE, PASTED);
  // a UTF-8 locale, or Chromium on Linux names Korean downloads "download"
  const browser = await chromium.launch({ env: { ...process.env, LANG: 'C.UTF-8', LC_ALL: 'C.UTF-8' } });
  let total = 0;
  for (const edition of ['labelprint.html', 'labelprint.artifact.html']) {
    const artifact = edition.includes('artifact');
    let steps = 0;
    const ctx = await browser.newContext({ acceptDownloads: true, viewport: { width: 1200, height: 900 }, deviceScaleFactor: shots ? 2 : 1 });
    if (artifact) {
      // the artifact viewer's downloads capability, recording what is saved
      await ctx.addInitScript(() => {
        window.__saved = [];
        window.claude = {
          use: async (cap) => (cap !== 'downloads' ? null : {
            save: async ({ filename, data }) => {
              const b = new Uint8Array(await data.arrayBuffer());
              let s = '';
              for (let i = 0; i < b.length; i += 0x8000) s += String.fromCharCode(...b.subarray(i, i + 0x8000));
              window.__saved.push({ filename, b64: btoa(s) });
            },
          }),
        };
      });
    }
    const page = await ctx.newPage();
    const requests = [], errors = [];
    page.on('request', (r) => { const u = r.url(); if (!/^(file|blob|data):/.test(u)) requests.push(u); });
    page.on('console', (m) => { if (m.type() === 'error') errors.push(m.text()); });
    page.on('pageerror', (e) => errors.push(String(e)));
    await page.goto('file://' + path.join(APP, 'dist', edition));
    await page.waitForFunction(() => document.querySelectorAll('#template option').length >= 11);
    const settle = () => page.waitForFunction(() => document.querySelector('#preview').dataset.busy === '0', null, { timeout: 30000 });
    const text = (sel) => page.textContent(sel);
    const save = async () => {
      await settle();
      if (artifact) {
        const k = await page.evaluate(() => window.__saved.length);
        await page.click('#download');
        await page.waitForFunction((n) => window.__saved.length > n, k);
        const s = await page.evaluate(() => window.__saved[window.__saved.length - 1]);
        const bytes = Buffer.from(s.b64, 'base64');
        return { name: s.filename, bytes, path: scratch('saved.html', bytes) };
      }
      const [d] = await Promise.all([page.waitForEvent('download'), page.click('#download')]);
      const p = path.join(tmp, `${++files}-download.html`);
      await d.saveAs(p);
      return { name: d.suggestedFilename(), bytes: fs.readFileSync(p), path: p };
    };
    const same = async (cliArgs, name, what) => {
      const d = await save();
      must(d.name === name, `${what}: saved as ${d.name}, not ${name}`);
      must(d.bytes.equals(cli(['print', ...cliArgs])), `${what}: the saved printout differs from the CLI's`);
      steps++;
      return d;
    };
    // print a saved printout the way a person would (open it, Ctrl+P) and check the paper
    const paper = async (d, layoutArgs, what) => {
      if (artifact) return;
      const p = await ctx.newPage();
      await p.goto('file://' + d.path);
      const pdf = path.join(tmp, `${++files}-print.pdf`);
      await p.pdf({ path: pdf, preferCSSPageSize: true, printBackground: true });
      await p.close();
      pdfcheck(layoutArgs, pdf, what);
    };

    // 1. an Excel list: the notes, the columns found, two pages of 14 labels
    await page.setInputFiles('#in', XLSX);
    await page.waitForFunction(() => document.querySelector('#list-summary').textContent.startsWith('주소 18곳'));
    await settle();
    must((await text('#list-summary')).includes('주소가 없는 줄 1개는 뺐어요'), 'the row without an address');
    const rules = await page.$$eval('#notes li', (ls) => ls.map((l) => l.dataset.rule));
    for (const r of ['old-postcode', 'region-mismatch', 'area-moved', 'new-postcode-area', 'missing-address', 'renamed-area', 'lost-zero', 'duplicate']) {
      must(rules.includes(r), `note ${r} missing (${rules})`);
    }
    must((await page.inputValue('#map-postcode')) === '4' && (await page.inputValue('#map-address')) === '5' && (await page.inputValue('#map-name')) === '1', 'columns found');
    must((await text('#print-summary')).includes('2쪽'), 'a4-14: 2 pages');
    must((await page.locator('#preview .lp-page').count()) === 2 && (await page.locator('#preview .lp-box').count()) === 18, 'pages and labels in the preview');
    must((await page.locator('#preview .lp-ghost').count()) === 28, 'the sheet\'s cells, dashed');
    must((await page.isHidden('#print')) === artifact && (await page.isVisible('#artifact-note')) === artifact, 'print button and viewer note');
    if (shots) await page.screenshot({ path: path.join(shots, `labelprint-${artifact ? 'artifact' : 'page'}-1.png`), fullPage: true });
    await same(['--title', '주소록 라벨', XLSX], '주소록 라벨.html', 'a4-14');

    // 2. the 24-cell sheet from cell 5, 님, postcode at the bottom, in postcode order, once each
    await page.selectOption('#template', 'a4-24');
    await page.fill('#start', '5');
    await page.selectOption('#honorific', '님');
    await page.selectOption('#postcode', 'bottom');
    await page.selectOption('#sort', 'postcode');
    await page.check('#skip-dup');
    await settle();
    must((await text('#print-summary')).includes('주소 17곳'), 'one duplicate skipped: ' + (await text('#print-summary')));
    const opts24 = ['--template', 'a4-24', '--start', '5', '--honorific', '님', '--postcode', 'bottom', '--sort', 'postcode', '--skip-duplicates'];
    await same([...opts24, '--title', '주소록 라벨', XLSX], '주소록 라벨.html', 'a4-24 with options');
    if (!artifact) {
      const pdf = path.join(tmp, `${++files}-page.pdf`);
      await page.pdf({ path: pdf, preferCSSPageSize: true, printBackground: true });
      pdfcheck([...opts24, XLSX], pdf, 'the page itself printed (A4 24칸, from cell 5)');
    }
    if (shots) await page.screenshot({ path: path.join(shots, `labelprint-${artifact ? 'artifact' : 'page'}-2.png`), fullPage: true });

    // 3. a column changed by hand: no 직함 after the names
    await page.selectOption('#map-title', '-1');
    await settle();
    must(!(await page.textContent('#preview')).includes('주무관'), 'the title column still prints');
    await same([...opts24, '--map', 'title=0', '--title', '주소록 라벨', XLSX], '주소록 라벨.html', 'a column by hand');

    // 4. a pasted list on small envelopes with the sender
    await page.selectOption('#honorific', '귀하');
    await page.selectOption('#postcode', 'top');
    await page.selectOption('#sort', 'list');
    await page.uncheck('#skip-dup');
    await page.fill('#start', '1');
    await page.click('#paste-open');
    await page.fill('#paste', PASTED);
    await page.click('#paste-go');
    await page.waitForFunction(() => document.querySelector('#list-summary').textContent.startsWith('주소 3곳'));
    await page.selectOption('#template', 'env-small');
    must(await page.isVisible('#sender') && await page.isHidden('#start'), 'envelope options');
    await page.fill('#sender', SENDER);
    await settle();
    must((await text('#print-summary')).includes('3쪽'), 'one envelope a page');
    const envSmall = ['--template', 'env-small', '--sender', SENDER.replace('\n', '|')];
    let d = await same([...envSmall, '--title', '붙여넣은 주소 봉투', PASTE_FILE], '붙여넣은 주소 봉투.html', 'small envelopes');
    await paper(d, [...envSmall, PASTE_FILE], 'small envelopes printed');

    // 5. a sheet measured with a ruler
    await page.selectOption('#template', 'custom');
    must(await page.isVisible('#custom') && (await page.inputValue('#c-cols')) === '3', 'the measured-sheet fields start from the last sheet (A4 24칸)');
    for (const [id, v] of [['c-cols', '2'], ['c-rows', '4'], ['c-w', '95'], ['c-h', '60'], ['c-top', '20'], ['c-left', '8'], ['c-px', '99'], ['c-py', '65']]) await page.fill('#' + id, v);
    await settle();
    d = await same(['--grid', '2,4,95,60,20,8,99,65', '--title', '붙여넣은 주소 라벨', PASTE_FILE], '붙여넣은 주소 라벨.html', 'a measured sheet');
    await paper(d, ['--grid', '2,4,95,60,20,8,99,65', PASTE_FILE], 'a measured sheet printed');
    // cells off the paper: said in words, no preview
    await page.fill('#c-cols', '9');
    await page.fill('#c-w', '50');
    await page.fill('#c-px', '50');
    await settle();
    must((await text('#paper-status')).includes('밖으로') && await page.isHidden('#step-print'), 'a sheet bigger than A4');

    // 6. a CP949 CSV on the 65-cell sheet with the cells' outlines
    await page.selectOption('#template', 'a4-65');
    await page.check('#guides');
    await page.setInputFiles('#in', path.join(FX, '학부모-cp949.csv'));
    await page.waitForFunction(() => document.querySelector('#list-summary').textContent.startsWith('주소 30곳'));
    must((await text('#list-status')).includes('CP949'), 'the encoding named');
    d = await same(['--template', 'a4-65', '--guides', '--title', '학부모-cp949 라벨', path.join(FX, '학부모-cp949.csv')], '학부모-cp949 라벨.html', 'a4-65');
    await paper(d, ['--template', 'a4-65', '--guides', path.join(FX, '학부모-cp949.csv')], 'A4 65칸 printed');

    // 7. an HTML table saved as .xls, on large envelopes, moved 1.5 mm right and 1 mm up
    await page.uncheck('#guides');
    await page.selectOption('#template', 'env-large');
    await page.fill('#off-x', '1.5');
    await page.fill('#off-y', '-1');
    await page.setInputFiles('#in', path.join(FX, '은행-html.xls'));
    await page.waitForFunction(() => document.querySelector('#list-status').textContent.includes('은행-html.xls'));
    // the sender typed for the small envelopes stays
    const envLarge = ['--template', 'env-large', '--offset', '1.5,-1', '--sender', SENDER.replace('\n', '|')];
    d = await same([...envLarge, '--title', '은행-html 봉투', path.join(FX, '은행-html.xls')], '은행-html 봉투.html', 'large envelopes');
    await paper(d, [...envLarge, path.join(FX, '은행-html.xls')], 'large envelopes printed');

    // 8. a list with a title, corrected in the spreadsheet and chosen again: a person's second
    // choice of the same file, which setInputFiles would turn into a new one
    await page.selectOption('#template', 'a4-14');
    const mine = path.join(tmp, '모임 주소록.csv');
    const cdp = await ctx.newCDPSession(page);
    const choose = async (address) => {
      fs.writeFileSync(mine, `봄 모임 주소록,,\n이름,우편번호,주소\n김민준,${address}\n`);
      const { root } = await cdp.send('DOM.getDocument');
      const { nodeId } = await cdp.send('DOM.querySelector', { nodeId: root.nodeId, selector: '#in' });
      await cdp.send('DOM.setFileInputFiles', { files: [mine], nodeId });
      await page.waitForFunction((a) => document.querySelector('#preview').textContent.includes(a), address.split(',')[1], { timeout: 10000 })
        .catch(() => { throw new Error(`the list with ${address} was not read`); });
      await settle();
    };
    await choose('04524,서울특별시 중구 세종대로 110');
    must((await text('#header-text')).startsWith('2행이 제목줄이에요') && (await page.locator('#preview .lp-box').count()) === 1, 'the title and the headings are not printed');
    await choose('06234,서울특별시 강남구 테헤란로 123');
    await page.fill('#start', '15');
    await settle();
    must((await text('#paper-status')).includes('1부터 14') && await page.isHidden('#step-print'), 'no 15th cell: ' + await text('#paper-status'));
    await page.fill('#start', '1');
    steps++;

    // 9. a file that is not a list: refused in words
    await page.setInputFiles('#in', { name: '스캔.pdf', mimeType: 'application/pdf', buffer: Buffer.from('%PDF-1.4\n%\xe2\xe3\n') });
    await page.waitForFunction(() => document.querySelector('#list-status').classList.contains('err'));
    must((await text('#list-status')).includes('주소 목록 파일이 아니에요') && await page.isHidden('#step-check'), 'a PDF refused');
    steps++;

    must(requests.length === 0, 'network requests: ' + requests.join(', '));
    must(errors.length === 0, 'console errors: ' + errors.join(' | '));
    console.log(`labelprint e2e ${edition}: ${steps} steps, no network request, no console error`);
    total += steps;
    await ctx.close();
  }
  await browser.close();
  console.log(`labelprint e2e: both editions, ${total} steps, ${pdfChecks} printouts checked on paper (PDF)`);
})().catch((e) => { console.error('labelprint e2e: FAIL ' + (e.stack || e)); process.exit(1); });
