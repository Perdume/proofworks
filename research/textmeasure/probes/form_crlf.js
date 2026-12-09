const http = require('http');
// Chromium probe for FINDINGS.md: textarea maxlength counts a line break as one
// UTF-16 unit, form submission sends it as CRLF (two).
//   NODE_PATH=$(npm root -g) node form_crlf.js
const { chromium } = require("playwright");
const server = http.createServer((req, res) => {
  if (req.method === 'POST') {
    let b = ''; req.on('data', d => b += d); req.on('end', () => { res.end('got:' + b); });
    return;
  }
  res.setHeader('content-type', 'text/html');
  res.end('<form method=post action=/x><textarea name=t maxlength=3></textarea><button>go</button></form>');
});
server.listen(0, async () => {
  const port = server.address().port;
  const browser = await chromium.launch();
  const page = await browser.newPage();
  await page.goto(`http://127.0.0.1:${port}/`);
  await page.click('textarea');
  await page.keyboard.type('a');
  await page.keyboard.press('Enter');
  await page.keyboard.type('bcd');
  const v = await page.$eval('textarea', t => JSON.stringify([t.value, t.value.length, t.textLength, t.validity.tooLong]));
  console.log('typed with maxlength=3 ->', v);
  await page.$eval('textarea', t => { t.removeAttribute('maxlength'); t.value = 'a\nb'; });
  await Promise.all([page.waitForNavigation(), page.click('button')]);
  console.log('submitted "a\\nb" ->', await page.textContent('body'));
  console.log(await browser.version());
  await browser.close(); server.close();
});
