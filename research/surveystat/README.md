# surveystat research scripts

Run from a scratch directory, scripts with `python3 -I` (they need pandas; the
crate's `make verify` skips them with a note when pandas is missing).

```sh
S=/tmp/ss && mkdir -p $S && cargo build --release -p surveystat
python3 -I research/surveystat/gen.py $S/gen 30 30                     # 30 surveys + truth.json (seed 30)
python3 -I research/surveystat/oracle.py target/release/surveystat $S/gen
python3 -I research/surveystat/gen.py $S/new 30 $RANDOM && python3 -I research/surveystat/oracle.py target/release/surveystat $S/new
(cd $S && python3 -I $OLDPWD/research/surveystat/p30_kinds.py $OLDPWD/research/nondev/probes10/p30_survey.py $OLDPWD/target/release/surveystat $S/p30)
```

- `gen.py`: Google Forms CSV-shaped surveys (P30's generator widened: 9 checkbox
  options with commas, typed 기타 answers in checkbox and one-choice questions,
  dates, decimal numbers, 0~10 scales, number grids, a group question first).
  `truth.json` holds each column's kind and options and, per row, the options
  chosen and the typed text; it is used for scoring only.
- `oracle.py`: each survey through `surveystat --json --by <group>` twice
  (options learned, then pasted with `--options`), every figure recomputed
  with pandas (`value_counts`, `crosstab`, `groupby`, `mean`, `std`,
  `median`) and exact fractions. `--record FILE form..` also writes the pandas
  figures of the named surveys (the crate's `tests/data/pandas.json`).
- `p30_kinds.py`: P30's own 30 surveys, kinds compared with P30's truth.
