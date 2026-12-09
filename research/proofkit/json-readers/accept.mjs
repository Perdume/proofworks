// Node's column of accept.py: for every line of hex on standard input, 1 when
// JSON.parse reads the text, 0 when it throws.
import { readFileSync } from 'node:fs';

const lines = readFileSync(0, 'utf8').split('\n');
lines.pop(); // the text ends with a line break; an empty line is the empty document
const answers = lines.map((hex) => {
  try {
    JSON.parse(Buffer.from(hex, 'hex').toString('utf8'));
    return 1;
  } catch {
    return 0;
  }
});
process.stdout.write(answers.join('\n') + '\n');
