const fs = require('fs');
const { CronExpressionParser } = require('/tmp/r2/node/node_modules/cron-parser');
const { Cron } = require('/tmp/r2/node/node_modules/croner');
const cases = fs.readFileSync('cases.jsonl', 'utf8').trim().split('\n').map(JSON.parse);
const start = new Date(Date.UTC(2026, 0, 1, 0, 0));
const fmt = d => d.toISOString().slice(0, 16);
const impls = {
  'cron-parser': c => { const it = CronExpressionParser.parse(c.expr, { currentDate: start, tz: 'UTC' }); return c.ref.map(() => fmt(it.next().toDate())); },
  'croner': c => new Cron(c.expr, { timezone: 'UTC' }).nextRuns(c.ref.length, start).map(fmt),
};
const out = {};
for (const [name, fn] of Object.entries(impls)) {
  const t = Date.now();
  out[name] = cases.map(c => { try { return fn(c); } catch (e) { return 'ERR:' + String(e.message).slice(0, 40); } });
  console.error(name, Math.round(cases.length / ((Date.now() - t) / 1000)), 'exprs/s');
}
fs.writeFileSync('out_node.json', JSON.stringify(out));
