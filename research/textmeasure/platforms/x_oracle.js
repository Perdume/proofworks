// twitter-text parseTweet over a corpus: one JSON string per line in, one
// line out: "weightedLength valid permillage validRangeEnd" (configs.version3,
// what X uses), or "error <message>" when the library throws.
//
//   node x_oracle.js [v2|v3] < corpus.txt > out.txt
'use strict';
const readline = require('readline');
const tt = require('twitter-text');
const which = process.argv[2] || 'v3';
const config = which === 'v2' ? tt.configs.version2 : tt.configs.version3;
const rl = readline.createInterface({ input: process.stdin, crlfDelay: Infinity });
const out = [];
rl.on('line', (line) => {
  const text = JSON.parse(line);
  try {
    const p = tt.parseTweet(text, config);
    out.push(`${p.weightedLength} ${p.valid} ${p.permillage} ${p.validRangeEnd}`);
  } catch (e) {
    out.push(`error ${String(e && e.name)}`);
  }
});
rl.on('close', () => process.stdout.write(out.join('\n') + (out.length ? '\n' : '')));
