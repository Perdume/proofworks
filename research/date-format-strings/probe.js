// moment, dayjs and Luxon at the versions of package-lock.json: render every
// moment, dayjs, dayjs+plugins and luxon case of cases.tsv at every instant of instants.txt
// in the process's local zone (TZ). Output: dialect TAB zone TAB instant TAB
// pattern TAB output.
'use strict';
const fs = require('fs');
const path = require('path');
const moment = require('moment');
const dayjs = require('dayjs');
const { DateTime } = require('luxon');

const dir = process.argv[2] || __dirname;
const zone = process.env.TZ || 'UTC';
const cases = fs.readFileSync(path.join(dir, 'cases.tsv'), 'utf8').split('\n')
  .filter((l) => l && !l.startsWith('#')).map((l) => l.split('\t'));
const instants = fs.readFileSync(path.join(dir, 'instants.txt'), 'utf8').split('\n').filter(Boolean);
const out = [];
const run = (dialect, fmt) => {
  for (const [d, p] of cases) {
    if (d !== dialect) continue;
    for (const t of instants) out.push([d, zone, t, p, fmt(new Date(t), p)].join('\t'));
  }
};
run('moment', (t, p) => moment(t).locale('en').format(p));
run('luxon', (t, p) => DateTime.fromJSDate(t).setLocale('en-US').toFormat(p));
run('dayjs', (t, p) => dayjs(t).format(p));
for (const plugin of ['advancedFormat', 'isoWeek', 'weekOfYear', 'weekYear']) {
  dayjs.extend(require(`dayjs/plugin/${plugin}`));
}
run('dayjs+plugins', (t, p) => dayjs(t).format(p));
process.stdout.write(out.join('\n') + '\n');
