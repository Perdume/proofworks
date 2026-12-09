// Records what Node's WHATWG URL parser makes of host strings, for the
// "WHATWG URL parser" row of `proofkit check ip`.
//
//   node research/proofkit/whatwg-host.mjs > crates/proofkit/tests/data/whatwg-host.tsv
//
// Each line: the host string, the hostname of `http://HOST/`, the hostname of
// `http://[HOST]/` (how an IPv6 address stands in a URL). ERR means the URL
// parser throws. The generator is seeded, so a rerun on the same Node version
// reproduces the file byte for byte.

const seeds = [
  '127.0.0.1', '0177.0.0.1', '0x7f.1', '2130706433', '127.1', '1.2.3.4.5', '127.0.0.1.', '256.1.1.1',
  '8.8.8.8', '::1', '::ffff:10.0.0.1', '2606:4700:4700::1111', 'fe80::1%eth0', 'example.com', 'Example.COM',
  'localhost', 'db', '0x', '1.2.3', '0x7f000001', '017700000001', '1.2.3.4.', 'a.1', 'a.0x1', '1.0x', '08.8.8.8',
  '0.0.0.0', '255.255.255.255', '4294967295', '4294967296', '1.2.65535', '1.16777215', '0X7F.0.0.1', '00.0.0.0',
  '::', '1::', '::1.2.3.4', '1:2:3:4:5:6:7:8', '1:2:3:4:5:6:1.2.3.4', '0:0:0:0:0:ffff:7f00:1', '64:ff9b::1.2.3.4',
  '%31.2.3.4', '%31%32%37.0.0.1', '①②⑦.0.0.1', '１２７.0.0.1', '127。0。0。1',
  '127．0．0．1', '1.2.3.4%25', 'xn--a.1', 'a..1', '.1', '1.', '-1', '1-', '1_1', '0x.0x.0x.0x', '0xg',
  '09', '0.09', '1e3', '+1', 'a_b.example', 'bücher.example', 'faß.de', 'ｅxample.com', 'xn--bcher-kva.example',
  '%65xample.com', 'exa%2Dmple.com', '1.2.3.4:80', 'user@1.2.3.4', '1.2.3.4/x', '[::1]', '1.2.3.4 ', ' 1.2.3.4', '1.2.3.4#f',
  '0x7F.0x0.0x0.0x1', '0300.0250.0.1', '192.168.1', '192.11010305', '0xc0.0xa8.0x1.0x1', '1.2.3.0x', '1.2.3.08', '00000000177.1',
  // xn-- labels, valid and not: parsers written before the 2026 text of the standard validate them
  'xn--', 'xn--a', 'xn--a.example', 'XN--BCHER-KVA.example', 'xn--bcher-kva8.example', 'xn--pokxncvks', 'a.xn--b',
  'xn--nxasmq6b', 'xn--ls8h.la', 'xn--zca.de', 'xn--a-ecp.ru', 'xn--0.pt', 'xn--u-ccb.com', 'xn--1ch.com', 'xn--e1afmkfd.xn--p1ai',
  'xn--mnchen-3ya.de', 'xn--mnchen-3ya.1', 'xn---', 'xn--xn--a', 'xn--55qx5d', 'xn--abc', 'www.xn--80ak6aa92e.com', '%78n--a.example',
];
const alphabet = [...'0123456789.xXabcdefF:%-_[]/@#?\\ ', '１', '２', '７', '①', '。', '．', '｡', 'ß', 'é', '­', '‍'];

let state = 0x20261209;
function random() { // mulberry32
  state = (state + 0x6d2b79f5) | 0;
  let t = Math.imul(state ^ (state >>> 15), 1 | state);
  t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
  return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
}
const below = (n) => Math.floor(random() * n);
const pick = (list) => list[below(list.length)];

const numbers = [0, 1, 7, 8, 9, 10, 127, 255, 256, 65535, 65536, 16777215, 16777216, 4294967295, 4294967296, 2130706433];
function numeric() {
  const parts = [];
  for (let i = 1 + below(5); i > 0; i--) {
    const kind = below(10);
    if (kind < 4) parts.push(String(pick(numbers)));
    else if (kind < 6) parts.push('0' + pick(numbers).toString(8));
    else if (kind < 8) parts.push(pick(['0x', '0X']) + pick(numbers).toString(16));
    else parts.push(pick(['', 'a', '0x', '08', '00', '1a', 'x1']));
  }
  return parts.join('.');
}
function mutate(seed) {
  const chars = [...seed];
  for (let i = 1 + below(3); i > 0; i--) {
    const at = below(chars.length + 1);
    const op = below(3);
    if (op === 0 && at < chars.length) chars[at] = pick(alphabet);
    else if (op === 1 && at < chars.length) chars.splice(at, 1);
    else chars.splice(at, 0, pick(alphabet));
  }
  return chars.join('');
}

const inputs = new Set(seeds);
while (inputs.size < 4000) {
  const kind = below(10);
  let host;
  if (kind < 3) host = Array.from({ length: 1 + below(14) }, () => pick(alphabet)).join('');
  else if (kind < 7) host = mutate(pick(seeds));
  else host = numeric();
  if (host !== '') inputs.add(host);
}

function hostname(url) {
  try {
    return new URL(url).hostname;
  } catch {
    return 'ERR';
  }
}
const lines = [`# node ${process.version}: host, hostname of http://HOST/, hostname of http://[HOST]/ (ERR: the parser throws)`];
for (const host of [...inputs].sort()) {
  lines.push([host, hostname(`http://${host}/`), hostname(`http://[${host}]/`)].join('\t'));
}
process.stdout.write(lines.join('\n') + '\n');
