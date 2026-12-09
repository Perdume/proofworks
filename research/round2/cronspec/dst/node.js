const fs = require('fs'); const { CronExpressionParser } = require('/tmp/r2/node/node_modules/cron-parser'); const { Cron } = require('/tmp/r2/node/node_modules/croner');
const E = JSON.parse(fs.readFileSync('exprs.json')); const out = { 'cron-parser': {}, 'croner': {} };
const starts = { spring: new Date('2026-03-08T04:00:00Z'), fall: new Date('2026-11-01T03:00:00Z') }; // 23:00 local the evening before
const f = d => d.toISOString().slice(8, 16) + 'Z';
for (const [tag, s] of Object.entries(starts)) for (const e of E) {
  const end = new Date(s.getTime() + 7 * 3600e3);
  const it = CronExpressionParser.parse(e, { currentDate: s, tz: 'America/New_York' }); const r = [];
  for (;;) { const t = it.next().toDate(); if (t > end) break; r.push(f(t)); } out['cron-parser'][`${tag} ${e}`] = r;
  const c = new Cron(e, { timezone: 'America/New_York' }); const r2 = []; let t = s;
  for (;;) { t = c.nextRun(t); if (!t || t > end) break; r2.push(f(t)); } out['croner'][`${tag} ${e}`] = r2;
}
fs.writeFileSync('o_node.json', JSON.stringify(out));
