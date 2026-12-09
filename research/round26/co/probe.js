// gitignore-dialect CODEOWNERS oracle: codeowners-utils (uses the `ignore`
// npm package = gitignore semantics) with FIRST-match precedence, which is how
// GitLab-style / many CI linters resolve ownership. Reads a JSON array of
// suites from argv[1], prints "label\tpath\towners".
const fs = require('fs');
const { parse, matchFile } = require('codeowners-utils');

const suites = JSON.parse(fs.readFileSync(process.argv[2], 'utf8'));
const lines = [];
for (const s of suites) {
  const entries = parse(s.text);
  for (const p of s.paths) {
    const m = matchFile(p, entries);
    const owners = m ? m.owners.join(',') : '';
    lines.push(s.label + '\t' + p + '\t' + owners);
  }
}
process.stdout.write(lines.join('\n') + '\n');
