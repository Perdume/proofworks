// Node's atob() is the Infra forgiving-base64 decode (throws on failure).
// Prints, for every string over ALPHABET of length <= MAXLEN (in the order
// of `dump base64`), the decoded bytes as hex or "!" for failure.
const [alphabetHex, maxLen] = [process.argv[2], Number(process.argv[3])];
const alphabet = alphabetHex.match(/../g).map((h) => String.fromCharCode(parseInt(h, 16)));
const out = [];
let idx = [];
for (;;) {
  const s = idx.map((i) => alphabet[i]).join('');
  try { out.push(Buffer.from(atob(s), 'latin1').toString('hex')); } catch { out.push('!'); }
  let k = idx.length;
  for (;;) {
    if (k === 0) { if (idx.length === maxLen) { process.stdout.write(out.join('\n') + '\n'); process.exit(0); } idx = new Array(idx.length + 1).fill(0); break; }
    k -= 1; idx[k] += 1;
    if (idx[k] < alphabet.length) break;
    idx[k] = 0;
  }
}
