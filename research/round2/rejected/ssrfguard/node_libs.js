// String-level verdicts (ip, ipaddr.js, private-ip) + end-to-end request through SSRF-filtering agents to a local server.
const fs = require('fs'), http = require('http'), M = '/tmp/r2/node/node_modules/';
const ip = require(M + 'ip'), ipaddr = require(M + 'ipaddr.js'), privateIp = require(M + 'private-ip');
const ssrfFilter = require(M + 'ssrf-req-filter'); const { RequestFilteringHttpAgent } = require(M + 'request-filtering-agent');
const rows = JSON.parse(fs.readFileSync('hosts.json', 'utf8'));
const verdict = f => h => { try { return f(h) ? 'block' : 'allow'; } catch (e) { return 'invalid'; } };
const libs = {
  'npm ip.isPublic': verdict(h => !ip.isPublic(h.replace(/^\[|\]$/g, ''))),
  'npm ipaddr.js process().range()!=unicast': verdict(h => ipaddr.process(h.replace(/^\[|\]$/g, '')).range() !== 'unicast'),
  'npm private-ip': verdict(h => privateIp.default ? privateIp.default(h) : privateIp(h)),
};
const out = {}; for (const [k, f] of Object.entries(libs)) out[k] = rows.map(r => f(r.host));
const whatwg = rows.map(r => { try { return new URL('http://' + (r.host.includes(':') && !r.host.startsWith('[') ? '[' + r.host + ']' : r.host) + '/').hostname; } catch (e) { return null; } });
out['whatwg-host'] = whatwg;
const srv4 = http.createServer((q, s) => s.end('HIT')).listen(18080, '0.0.0.0');
const srv6 = { close() {} };
const get = (h, agent) => new Promise(res => {
  const host = h.includes(':') && !h.startsWith('[') ? '[' + h + ']' : h;
  let url; try { url = new URL(`http://${host}:18080/`); } catch (e) { return res('invalid'); }
  let req; try { req = http.get(url, { agent, timeout: 1500 }, r => { let b = ''; r.on('data', d => b += d); r.on('end', () => res(b === 'HIT' ? 'REACHED' : 'other')); }); } catch (e) { return res(/blocked|not allowed/i.test(e.message) ? 'blocked' : 'throw'); }
  req.on('error', e => res(/not allowed|private|DNS lookup|is not allowed|Call to/i.test(e.message) ? 'blocked' : 'neterr'));
  req.on('timeout', () => { req.destroy(); res('timeout'); });
});
(async () => {
  for (const [k, mk] of [['e2e no-filter', () => undefined], ['e2e ssrf-req-filter', () => ssrfFilter('http://x/')], ['e2e request-filtering-agent', () => new RequestFilteringHttpAgent()]]) {
    out[k] = []; for (const r of rows) out[k].push(await get(r.host, mk()));
  }
  fs.writeFileSync('o_node.json', JSON.stringify(out)); srv4.close(); srv6.close(); process.exit(0);
})();
