// npm range oracle for the version-ranges skill: node-semver (`semver`, the
// library npm resolves ranges with), pinned in package-lock.json.
// Reads a JSON array of {id, range, candidates} from argv[2] and prints one
// JSON object per case: whether the range parses, its comparator form
// (`new Range(r).range`, what npm actually tests), the candidates that satisfy
// it (default options: includePrerelease=false) and `maxSatisfying`, the
// version `npm install` picks when no dist-tag intervenes.
const fs = require('fs');
const semver = require('semver');

const cases = JSON.parse(fs.readFileSync(process.argv[2], 'utf8'));
for (const c of cases) {
  let valid = true;
  let desugared = null;
  try {
    desugared = new semver.Range(c.range).range;
  } catch (e) {
    valid = false;
  }
  const matches = valid ? c.candidates.filter((v) => semver.satisfies(v, c.range)) : [];
  const pick = valid ? semver.maxSatisfying(c.candidates, c.range) : null;
  process.stdout.write(JSON.stringify({ id: c.id, valid, desugared, matches, pick }) + '\n');
}
