# research/wdiff

Scripts behind `crates/wdiff`'s full gate (`make verify-full` in the crate).

- `p10_check.py BIN`: re-creates the texts of probe p10 (`research/nondev/probes3/p10_wdiff.py`,
  same code, seed 2), runs `wdiff --json` on them, and checks that exactly the three edits come
  back with their classes and lines (`기간 30일 → 60일`, `금액 9,400,000원 → 9,900,000원`,
  `글자 계좌 이체로 → 현금으로`). Prints the command line time and Python `difflib`'s time on the
  probe's whitespace words.
- `json_check.py BIN [CASES] [SEED]`: random Korean documents (words, numbers with units,
  brackets, every kind of white space, characters outside the BMP) revised at random in
  Python, compared with `wdiff --json --exact`, and replayed in Python on UTF-16 code units
  (what JavaScript reads): slices equal `old`/`new`, byte and UTF-16 offsets name the same
  text, replacing every hunk gives the new text, parts inside hunks, move pairs linked, stats
  consistent.

Neither needs anything outside the Python 3 standard library.
