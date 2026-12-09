# surveystat

Survey answers into tables: the engine behind the Anollim survey report page
(`surveyreport`). A table of strings goes in (the header row and one row per
respondent, as Google Forms and Naver Form export them); plain tables come
out. Zero dependencies, `no_std` + `alloc`, `#![forbid(unsafe_code)]`, builds
for `wasm32-unknown-unknown`. No AI: nothing is summarized or classified.

Google Forms shows a summary per question but no cross tables, and a
checkbox column cannot be split at its commas:

- **Checkbox answers with a comma inside an option break a plain split.**
  Google joins the chosen options with `", "` in the form's order, so
  `기타(학원, 과외 등)` or `상담, 진로 지도` come out as two pieces. On the
  gate's 30 generated surveys (9 such options among 7 questions) a plain
  split gets **60.6 % of 10,243 checkbox answers wrong**; P30 measured 46.0 %
  on its own 6,603. surveystat learns the options from the answers and gets
  **0** wrong, with or without an option list pasted from the form editor.
- **Typed 기타 answers are kept apart.** Google appends what a respondent typed
  for 기타 after the chosen options (or as the answer of a one-choice
  question). Those are counted as `기타 응답` with their text, not as options.

## What it does

| | |
|---|---|
| kinds (`infer`) | answer time, one choice, checkboxes, word scale (`매우 그렇다…전혀 그렇지 않다` and 12 more), number scale (`1~5`, `0~10`, `척도`, `점수` in the title), grid row (`질문 [행]`), number, free text, date. Each guess carries a confidence and a reason in Korean (`여러 개 고른 응답이 71% (보기 4개)…`) so a page can show it and let the user change it |
| options (`learn_choices`, `split_check`) | a piece is joined to the next when its brackets are open, or when it never ends an answer and the same piece always follows it; options are ordered as the form lists them (Google joins in option order); with 20 answers or more an option only one respondent wrote is a typed 기타. Options joined by the follow rule alone are returned as `unsure`: two options always chosen together look the same |
| counts (`frequency`) | per option, share over **the respondents who answered** (empty answers counted apart); checkboxes by respondents (응답자 기준) and by mentions (응답 기준); answers outside the options with their text |
| statistics (`stats`) | n, mean, sd (n - 1, as pandas), median, min, max for word scales (n…1, or reversed), number scales and numbers. The mean is **exact**: answers are summed as decimals and the mean is the `f64` nearest the true quotient, so its rounded figure is that of the true mean (pandas sums in floating point and may be one unit in the last place off) |
| cross tables (`crosstab`) | a group question (학년) down, any counted or numeric question across: counts, row shares over who answered in the group, group means; a checkbox target counts "chose it" per option; a checkbox group puts a respondent in each chosen group |
| grids (`grid_tables`) | the rows of one `질문 [행]` question as one table (shared options, counts and mean per row) |
| free answers (`texts`) | without empty and "없음"-like answers (`없음`, `없습니다.`, `-`, `N/A`, …), in answer order or longest first |
| figures (`round_half_up`, `pct`) | shares with one decimal, means with two, 0.5 always up (never to the even side) |

`ColumnOptions` forces a kind, gives an option list (the list wins; pieces
outside it are typed 기타), a scale (highest first) or reverses scores.

## Command line

```sh
surveystat 응답.csv                       # every question as a text table
surveystat --by 학년 응답.csv              # + a cross table by 학년 for every other question
surveystat --options '4=알림장|문자|앱(하이클래스, 클래스팅)|가정통신문' 응답.csv
surveystat --kind 2=text --scale '5=매우 그렇다|그렇다|보통이다|그렇지 않다|전혀 그렇지 않다' --reverse 5 응답.csv
surveystat --types types.json --json 응답.csv   # one JSON line per file (CLI.md)
```

`<열>` is a column number (1-based, `q3` too), a title, or text found in one
title only. `types.json` maps columns to a kind id or to
`{"kind", "choices", "scale", "reverse"}`. CSV must be UTF-8 (a BOM is fine);
other encodings and `.xlsx` are read by the surveyreport bundle. Exit status:
0 every input tabled, 1 an input could not be read (not UTF-8, an unclosed
quote, empty, a setting naming no column), 2 usage or I/O error.

`--json` writes `input`, `ok`, `findings` (`surveystat/unsure-kind`,
`surveystat/unsure-choice`, `surveystat/other-answers`, all `low`), then
`respondents`, `questions` (kind, guess, options with count, `pct`,
`pct_mentions` and score, `other`, `stats` with exact `mean` and
`mean_text`, `texts`), `grids` and `cross` (`null` without `--by`).

## Gate

`make verify` (about 20 s cold, 9 s warm on 4 vCPU):

- `research/surveystat/gen.py` writes 30 surveys in Google's CSV shape (40-300
  respondents, 411 columns: one choice, checkboxes with the 9 comma options and
  typed 기타, word scales, 1~5 and 0~10 scales, word and number grids, whole
  and decimal numbers, dates in two shapes, free text, a group question).
  `research/surveystat/oracle.py` runs each through the CLI twice (options
  learned, then pasted with `--options`) with a cross table by the group
  question and recomputes everything with pandas: **kinds 411/411, 32,117/32,117
  figures equal** (counts with `value_counts`, cross tables with `crosstab`,
  group means with `groupby`, shares and means rounded from exact fractions,
  sd within 1e-12). The same runs on 10 surveys with a fresh seed each time.
- P30's own 30 surveys: kinds **380/380**.
- `cargo test`: the four committed surveys against the recorded pandas figures
  (no Python needed), 60 checkbox questions with comma options and typed 기타
  (0 wrong splits), pasted lists, settings, grids, 3,000 junk tables without a
  panic, the CLI.

`make verify-full` adds 5 fresh seeds of 30 surveys.

## Limits

- **No real export files yet.** The brief asks for one Google Forms and one
  Naver Form export made by the implementing thread. This thread has no
  Google or Naver account, so `tests/data/google-shape.csv` and
  `tests/data/naver-shape.csv` are **hand-made** in the shapes the services
  document (Google's CSV download: quoted cells, CRLF,
  `2026/03/05 2:07:33 오후 GMT+9`; a Naver Form result sheet saved as CSV:
  `응답일시`, `2026.03.05 14:07`). The 380/380 and 411/411 figures are on
  synthetic surveys. Replace the two files with real exports when someone
  can make them.
- An option that is always chosen together with the same other option, or a
  comma option that is always chosen alone, cannot be told from two options
  by the answers alone; it is returned in `unsure` and reported as a finding.
  Pasting the option list settles it.
- With 20 answers or more, a real option chosen by exactly one respondent is
  taken for a typed 기타 answer (checkboxes; one-choice questions only when
  they have more than 12 distinct answers). A pasted list settles it.
- One-choice options come in natural order (`2학년` before `10학년`): the
  answers do not show the form's order.
