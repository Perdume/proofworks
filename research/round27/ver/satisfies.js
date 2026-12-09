// npm semver-range oracle: node-semver (`semver`). Reads a JSON array of
// [version, range] pairs from argv[2]; prints "version\trange\tvalid\tsat"
// where valid=1 if the range parses, sat=1 if version satisfies it (default
// options, includePrerelease=false). The de-facto reference for npm ranges.
const fs = require('fs');
const semver = require('semver');

const pairs = JSON.parse(fs.readFileSync(process.argv[2], 'utf8'));
const out = [];
for (const [v, r] of pairs) {
  let valid = 0;
  let sat = 0;
  try {
    // throws on an invalid range
    // eslint-disable-next-line no-new
    new semver.Range(r);
    valid = 1;
    sat = semver.satisfies(v, r) ? 1 : 0;
  } catch (e) {
    valid = 0;
    sat = 0;
  }
  out.push(v + '\t' + r + '\t' + valid + '\t' + sat);
}
process.stdout.write(out.join('\n') + '\n');
