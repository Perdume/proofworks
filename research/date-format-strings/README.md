# date-format-strings research

Oracle recordings behind
[skills/date-format-strings](../../skills/date-format-strings/SKILL.md) for the libraries
datefmt does not render yet: moment, Day.js (with and without plugins), Luxon, Go layouts,
PHP `date()` and PostgreSQL `to_char`, plus java.time's week rules per default locale.

| file | what |
|---|---|
| `cases.tsv` | dialect, pattern and the note shown in the reference table |
| `instants.txt` | the five instants every case is rendered at (UTC and Asia/Seoul) |
| `probe.js`, `probe.go`, `probe.php`, `probe_pg.py` | one renderer per library |
| `WeekRules.java` | first day and minimal days of java.time's week rules for 15 locales |
| `package.json`, `package-lock.json` | moment 2.31.0, dayjs 1.11.23, luxon 3.7.2 (`npm ci --ignore-scripts`) |
| `record.sh` | runs everything into a scratch directory; `--check` compares with the committed files |
| `recorded.tsv`, `weekrules.txt` | the recorded outputs (760 renderings, 15 locales) |
| `gen_reference.py` | writes the recorded tables of `reference/other-dialects.md`; `--check` |

Recorded on 2026-12-09 with node 22.23.5, go1.24.7, PHP 8.3.6, PostgreSQL 16.15 and JDK
21.0.13; `record.sh --check` re-ran all of it and printed `VERIFIED`.

```sh
research/date-format-strings/record.sh --check          # needs node, go, php, java, PostgreSQL server binaries
python3 research/date-format-strings/gen_reference.py --check
```

When datefmt gains these dialects (selection item D1b), the skill should run datefmt for them
instead, and this directory becomes a second opinion.
