// node-semver's answers for lockdiff's version questions.
//
//   node semver.js <semver-dir> < pairs.txt > semver.tsv
//
// Each stdin line is "<a>\t<b>". Output columns:
//   a  b  cmp  diff  caret
// cmp   = semver.compare(a, b) (-1/0/1), or "invalid" when either is not a
//         strict version (semver.valid)
// diff  = semver.diff(a, b) or "null"; "-" when invalid
// caret = semver.satisfies(b, "^" + a) (true/false); "-" when invalid
const fs = require('fs');
const path = require('path');
const semver = require(path.resolve(process.argv[2]));
const out = [];
for (const line of fs.readFileSync(0, 'utf8').split('\n')) {
  if (!line) continue;
  const [a, b] = line.split('\t');
  if (semver.valid(a) === null || semver.valid(b) === null) {
    out.push([a, b, 'invalid', '-', '-'].join('\t'));
    continue;
  }
  out.push([a, b, String(semver.compare(a, b)), String(semver.diff(a, b)), String(semver.satisfies(b, '^' + a))].join('\t'));
}
process.stdout.write(out.join('\n') + '\n');
