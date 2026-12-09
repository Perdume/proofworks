---
name: pairwise-tests
description: Designs combinatorial (pairwise / all-pairs / t-wise) test cases with covarr, a verified covering-array generator, instead of writing the combination table by hand, and audits existing test tables for combinations they miss. Use when a function, form, config, CLI or feature has several parameters whose combinations are too many to test exhaustively, for browser x OS x locale x device matrices, feature-flag and configuration matrices, table-driven or parametrized tests (pytest.mark.parametrize, Go table tests, Jest test.each, JUnit), PICT models, or when the user asks "which combinations should we test", "too many combinations", "pairwise", "all pairs", "what does our test matrix miss", "cut down this test matrix". Also for Korean requests about 조합 테스트, 페어와이즈, 조합이 너무 많아, 테스트 매트릭스, 기존 테스트가 놓친 조합.
---

# Pairwise tests

A test table in which every value of every parameter appears is not a pairwise table. The
hand-written table in [fixtures/existing.tsv](fixtures/existing.tsv) has every browser, OS,
locale and payment method and looks thorough. It misses 37 of the 83 pairs that can occur,
and one of its rows cannot run at all. Models, people and greedy one-shot generators all produce
tables like that.

**Never write or extend a combination table by hand, and never claim coverage you did not
check.** Generate it with covarr, check it with covarr, and report what the tool printed.

How this differs from other pairwise skills and tools:

- **Every pair is recounted.** `covarr check` recounts every required combination of any
  table (covarr's own, PICT's, a hand-written one), so "covers all pairs" is a checked fact,
  not a property assumed of the model's or a generator's output.
- **Existing tests are kept.** `check --missing` lists exactly which combinations a table
  misses and which rows break a constraint, by line; `gen --seeds` keeps those rows and adds
  only what is missing. Regenerating from scratch would rewrite every test.
- **Real models.** Constraints, invalid values (`~`), and sub-models that raise the strength
  only for the parameters that interact (`{ A, B, C } @ 3`), in PICT's model syntax. covarr
  warns when a constraint names a value that does not exist or makes a value untestable.
- **Small tables.** On covarr's 39-model benchmark its tables are never larger than those of
  NIST's IPOG-F, AETG, allpairspy or a Rust port of PICT, and 20% smaller in geometric mean
  than the best of the first three
  ([BENCH.md](https://github.com/Perdume/proofworks/blob/main/crates/covarr/bench/BENCH.md)).
- **One binary.** No Python, Node or .NET runtime, no network; the same model, seed and move
  budget give the same table on every machine.

## Tools, in order of preference

1. **MCP tool `test_matrix`** of the proofkit server (`proofkit mcp`; the plugin registers it),
   if it is connected: `mode` `generate` or `check`, the PICT `model` text (or `parameters`
   `{name: [values]}` plus `constraints`), `strength`, `existing_rows` as `{parameter: value}`
   objects, `limit`. It returns the rows (existing rows first), or the missing combinations
   and the rows that break a constraint, with the recount (`coverage`, `verified`,
   `lower_bound`) and `warnings`. Same engine, same counts and warnings as the CLI below.
2. **`proofkit covarr`** (the same engine on the command line). If `proofkit` is not on `PATH`
   and `cargo` is, install it (one binary with every tool of this workspace, no
   dependencies):

   ```sh
   cargo install --git https://github.com/Perdume/proofworks proofkit
   ```

   `proofkit covarr gen MODEL [-t N] [--seeds TABLE] [--format tsv|csv|json] [--quiet]`,
   `proofkit covarr check MODEL TABLE [-t N] [--missing N|all]`,
   `proofkit covarr shrink MODEL TABLE [--subset]`. PICT's own flags work too
   (`proofkit covarr MODEL /o:3 /e:seeds.tsv`). A standalone `covarr` binary, where installed,
   takes the same arguments.
3. **Neither is available**: if Microsoft PICT is installed, generate with it, but say that the
   table was not independently checked. Otherwise give the user the install command, write the
   model file (steps 1-3 below) so they can generate it, and do not present a hand-made table
   as pairwise.

## Procedure

### 1. Parameters and values

Find what varies: function arguments, form fields, config keys, flags, environments
(browser, OS, locale, device), data shapes. For each, pick a few **representative values**,
not every possible one: one per equivalence class (inputs the code treats the same way),
plus the boundaries the code branches on (`0`, `1`, max, max + 1, empty). Mark values that
must be rejected with `~`: covarr puts at most one of them in a row, so a rejected row fails
for one known reason. The table grows with the product of the two largest value counts, so
split a parameter with many values or test it separately.

Write the model to a file next to the tests (for example `tests/checkout.model`), so the
next person regenerates instead of hand-editing:

```text
Browser: Chrome, Firefox, Safari, Edge
OS:      Windows, macOS, Linux, iOS, Android
```

### 2. Constraints

Combinations that cannot exist (Safari on Windows) or must not be generated go below the
parameters, one per statement, each ending in `;`:

```text
IF [Browser] = "Safari" THEN [OS] IN {"macOS", "iOS"};
IF [Payment] = "ApplePay" THEN [Browser] = "Safari";
```

Do not use constraints to drop combinations that are merely unlikely: what a constraint
excludes is never tested. Syntax (`AND`, `OR`, `NOT`, `ELSE`, `<`, `LIKE`, comparing two
parameters, aliases, references) and how covarr differs from PICT:
[reference/model-syntax.md](reference/model-syntax.md).

### 3. Strength

Strength 2 (pairwise, the default) is the usual choice. Raise it only for the parameters
that have failed together or share code, with a sub-model, instead of `-t 3` for everything.
[fixtures/service.model](fixtures/service.model) gives `Driver`, `Pool` and `TLS` every
3-way combination and keeps the other four options pairwise:

```console
$ proofkit covarr gen service.model --quiet > cases.tsv
$ proofkit covarr check service.model cases.tsv
21 rows: 0 violate constraints, 0 incomplete; 0 of 146 required 2-way and sub-model tuples missing (lower bound 19 rows)
$ grep -v '@ 3' service.model > pairwise.model
$ proofkit covarr gen pairwise.model --quiet | tail -n +2 | wc -l
12
$ proofkit covarr gen service.model -t 3 --quiet | tail -n +2 | wc -l
36
```

Pairwise only: 12 rows. With the sub-model: 21. Every option 3-way: 36. The full product of
the seven options is 972 combinations.

### 4. Generate, then check

```console
$ proofkit covarr gen checkout.model --quiet
Browser	OS	Locale	Payment
Safari	iOS	en-US	ApplePay
Chrome	Android	ar-SA	PayPal
Firefox	Linux	ko-KR	PayPal
Edge	Windows	en-US	PayPal
Edge	macOS	ko-KR	Card
Chrome	Linux	de-DE	Card
Firefox	macOS	ar-SA	PayPal
Safari	macOS	en-US	Card
Chrome	Linux	en-US	Card
Safari	iOS	ar-SA	ApplePay
Safari	iOS	ko-KR	ApplePay
Firefox	Windows	de-DE	PayPal
Edge	Windows	ar-SA	Card
Chrome	iOS	de-DE	Card
Chrome	macOS	en-US	Card
Firefox	Android	en-US	Card
Safari	iOS	ar-SA	PayPal
Edge	Android	de-DE	PayPal
Chrome	Windows	ko-KR	PayPal
Chrome	Linux	ar-SA	Card
Chrome	Android	ko-KR	PayPal
Safari	macOS	de-DE	ApplePay
```

22 tests instead of the 240 in the full product. Always pass `--quiet` (without it, progress
and statistics go to stderr) and always check what you will hand over:

```console
$ proofkit covarr gen checkout.model --quiet > checkout.tsv
$ proofkit covarr check checkout.model checkout.tsv; echo "exit=$?"
22 rows: 0 violate constraints, 0 incomplete; 0 of 83 required 2-way tuples missing (lower bound 20 rows)
exit=0
```

`lower bound` is a floor no table can beat (here the 5 x 4 OS-locale pairs), so 22 rows is
within 2 of optimal. Read every `warning:` line covarr prints before using the table (see
the traps below). The output is deterministic; `--seed N` gives a different table of about
the same size, `--moves N` caps the search (default 4,000,000, a few seconds), `--time S`
caps it by wall clock for very large models (then not deterministic).

### 5. Existing tests: find the gaps, keep the rows, add the rest

Turn the existing cases into a tab-separated table whose header names the model's
parameters (drop columns such as expected results; an empty cell is a missing value). Then:

```console
$ proofkit covarr check checkout.model existing.tsv --missing 6; echo "exit=$?"
10 rows: 1 violate constraints, 0 incomplete; 37 of 83 required 2-way tuples missing (lower bound 20 rows)
existing.tsv: line 9: not counted: breaks checkout.model line 10: IF [Browser] = "Edge" THEN [OS] <> "Linux";
missing: Browser=Chrome, OS=Linux
missing: Browser=Firefox, OS=macOS
missing: Browser=Firefox, OS=Android
missing: Browser=Edge, OS=macOS
missing: Browser=Edge, OS=Android
missing: Browser=Chrome, Locale=de-DE
... 31 more (--missing all lists every one)
exit=1
```

Tell the user about the row that cannot run (here Edge on Linux): fix it or drop it. covarr
refuses seed rows that break a constraint, naming the line:

```console
$ proofkit covarr gen checkout.model --seeds existing.tsv --quiet; echo "exit=$?"
covarr: existing.tsv: line 9: seed row breaks checkout.model line 10: IF [Browser] = "Edge" THEN [OS] <> "Linux";
exit=2
```

Then extend. The seed rows come first, unchanged, and only new rows follow:

```console
$ sed '9d' existing.tsv > kept.tsv
$ proofkit covarr gen checkout.model --seeds kept.tsv --quiet > extended.tsv
$ tail -n +11 extended.tsv
Edge	macOS	ar-SA	Card
Chrome	Linux	ar-SA	PayPal
Safari	macOS	de-DE	ApplePay
Edge	Android	en-US	Card
Firefox	macOS	ko-KR	PayPal
Safari	iOS	ar-SA	ApplePay
Chrome	Linux	ko-KR	PayPal
Safari	iOS	en-US	Card
Firefox	Android	ar-SA	PayPal
Edge	Windows	ko-KR	PayPal
Chrome	Android	de-DE	PayPal
Firefox	Linux	en-US	PayPal
Safari	iOS	de-DE	PayPal
$ proofkit covarr check checkout.model extended.tsv
22 rows: 0 violate constraints, 0 incomplete; 0 of 83 required 2-way tuples missing (lower bound 20 rows)
```

(`tail -n +11`: the header and the 9 kept rows are lines 1-10.) Add only those 13 cases to the
test file. Seed rows may leave cells empty; covarr fills them.

The same move keeps a test suite stable when the model changes: after adding a value or a
parameter, run `gen --seeds` with the current table, so existing tests stay and only the new
combinations become new tests.

Too many tests instead of too few: `shrink` keeps the fewest existing rows that still cover
everything those rows covered. [fixtures/every-combination.tsv](fixtures/every-combination.tsv)
lists all 120 valid checkout combinations:

```console
$ proofkit covarr shrink checkout.model every-combination.tsv --subset --quiet > kept.tsv
$ proofkit covarr check checkout.model kept.tsv
23 rows: 0 violate constraints, 0 incomplete; 0 of 83 required 2-way tuples missing (lower bound 20 rows)
```

With `--subset` every kept row is printed exactly as it was (extra columns such as test ids
or expected results included), so the kept tests keep their expected results. Without it,
cells may change and the table gets closer to the lower bound (22 rows here), but every
expected result must then be written again. Rows must be complete and valid; without
`--subset` the table must already cover everything (`gen --seeds` completes it first).

### 6. Put the rows into the tests

Commit the model and the generated table next to the test and have the test read the table,
or paste the rows into the test's table. Patterns for pytest, Go, Jest/Vitest and JUnit, the
JSON and CSV output, and a CI step that re-checks the table against the model:
[reference/table-driven.md](reference/table-driven.md). Each row still needs its expected
result: covarr picks the inputs, not the oracle.

### 7. Report

Give the parameters and values you chose and why (classes, boundaries, invalid values), the
constraints, the strength and any sub-model, the row count against the full product and the
lower bound, the `covarr check` line as evidence, and every warning. For an existing table:
the rows that break constraints, how many combinations were missing (with examples), and the
rows added.

## Traps, each shown by running it

### "Every value appears" is not pairwise

[fixtures/existing.tsv](fixtures/existing.tsv) uses all 4 browsers, 5 operating systems,
4 locales and 3 payment methods, and still misses 37 pairs (step 5). Check any table someone
calls complete, including one you wrote or another tool generated.

### A constraint can silently remove a value

A constraint that names a value the parameter does not have parses fine. Here a rule meant
for a browser that is not in the model removes Arabic from the whole table:

```console
$ cp checkout.model typo.model
$ echo 'IF [Locale] = "ar-SA" THEN [Browser] = "Opera";' >> typo.model
$ proofkit covarr gen typo.model --quiet | grep -c ar-SA
covarr: warning: typo.model line 13: "Opera" is not a value of [Browser]
covarr: warning: typo.model: no row that satisfies the constraints can have Locale=ar-SA, so it is never tested
0
```

Treat every warning as a bug in the model until the user confirms the value really cannot
occur. The second kind also catches constraints that contradict each other.

### Comments go on their own line

```console
$ printf 'Size: 10, 100  # bytes\nMode: fast, safe\nIF [Size] = 100 THEN [Mode] = "safe";\n' > inline.model
$ proofkit covarr gen inline.model --quiet
covarr: warning: inline.model line 1: value "100  # bytes" of [Size] contains `#`: a comment must be on a line of its own
covarr: warning: inline.model line 3: "100" is not a value of [Size]
covarr: warning: inline.model line 3: the constraint holds for every row, so it excludes nothing (is a value in its condition misspelled?)
Size	Mode
100  # bytes	fast
100  # bytes	safe
10	fast
10	safe
```

A value runs up to the next comma, `# bytes` included, so the rule about `100` matches
nothing and the table pairs 100 with `fast`, which the rule was meant to forbid. Put comments
on lines that start with `#`.

### Invalid values: one per row

```console
$ proofkit covarr gen signup.model --quiet
Email	Password	Country	Plan
plain	~11-chars	DE	pro
plus-tag	~no-digit	KR	pro
~no-at	64-chars	DE	free
~no-at	12-chars	US	pro
~too-long	12-chars	KR	free
plain	~no-digit	US	free
~too-long	64-chars	US	pro
plus-tag	~11-chars	US	free
plain	64-chars	KR	pro
plus-tag	12-chars	DE	pro
plus-tag	~11-chars	KR	free
plain	~no-digit	DE	free
~no-at	12-chars	KR	pro
~too-long	12-chars	DE	pro
plain	12-chars	DE	free
plus-tag	64-chars	DE	pro
```

No row has two `~` values, so when `~no-at` is rejected the test knows why; a row with a bad
email and a bad password would pass even if the email check were missing. Every invalid value
still meets every valid value of the other parameters. The `~` is printed: strip it in the
test and expect the rejection.

### Pairwise is not a proof

A pairwise table finds faults triggered by one or two parameters together. A fault that needs
three specific values only shows up if a row happens to contain them: raise the strength for
those parameters (step 3). Single-parameter edge cases (each boundary of a length check) still
belong in their own focused tests.
