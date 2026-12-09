// cron-parser / croner adapter for the cronspec stdin protocol (see croniter_adapter.py).
// Usage: NODE_PATH=<node_modules> node node_adapter.js cron-parser|croner
const lib = process.argv[2];
const lines = require('fs').readFileSync(0, 'utf8').split('\n').filter(Boolean);
const out = [];
for (const line of lines) {
  const [zone, expr, start, n] = line.split('\t');
  const from = new Date(Number(start) * 1000);
  let runs = [];
  try {
    if (lib === 'cron-parser') {
      const { CronExpressionParser } = require('cron-parser');
      let it;
      try { it = CronExpressionParser.parse(expr, { currentDate: from, tz: zone }); } catch (e) { out.push('!error ' + String(e.message).split(/\s+/).join(' ').slice(0, 120)); continue; }
      try { for (let i = 0; i < Number(n); i++) runs.push(String(it.next().getTime() / 1000)); } catch (e) { runs.push('!throw:' + String(e.message).replace(/\s+/g, '_')); }
    } else if (lib === 'croner') {
      const { Cron } = require('croner');
      let c;
      try { c = new Cron(expr, { timezone: zone }); } catch (e) { out.push('!error ' + String(e.message).split(/\s+/).join(' ').slice(0, 120)); continue; }
      let t = from;
      for (let i = 0; i < Number(n); i++) {
        const next = c.nextRun(t);
        if (!next) { runs.push('!stop'); break; }
        runs.push(String(next.getTime() / 1000));
        t = next;
      }
    } else throw new Error('unknown library ' + lib);
  } catch (e) { runs.push('!throw:' + String(e.message).replace(/\s+/g, '_')); }
  out.push(runs.join(' '));
}
process.stdout.write(out.join('\n') + '\n');
