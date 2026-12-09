# From rows to table-driven tests

Keep the model and the generated table in the repository, next to the test that uses them
(`tests/checkout.model`, `tests/checkout.tsv`). The test reads the table, or the rows are
pasted into the test; either way the table is regenerated from the model, never edited by
hand, and CI re-checks it.

## Output formats

`gen` writes TSV by default (a header of parameter names, then one row per test), and also
JSON and CSV:

```console
$ proofkit covarr gen checkout.model --quiet --format json | head -3
[
  {"Browser": "Safari", "OS": "iOS", "Locale": "en-US", "Payment": "ApplePay"},
  {"Browser": "Chrome", "OS": "Android", "Locale": "ar-SA", "Payment": "PayPal"},
$ proofkit covarr gen checkout.model --quiet --format csv | head -3
Browser,OS,Locale,Payment
Safari,iOS,en-US,ApplePay
Chrome,Android,ar-SA,PayPal
```

Every value is a string, invalid values keep their `~` (`"~no-at"`): strip it in the test and
expect the input to be rejected. `-o FILE` writes the file instead of stdout.

## pytest

Reading the committed table (regenerating it changes no code):

```python
import csv
import pathlib

import pytest

CASES = list(csv.DictReader(
    pathlib.Path(__file__).with_name("checkout.tsv").open(encoding="utf-8"),
    delimiter="\t",
))


@pytest.mark.parametrize("case", CASES, ids=lambda c: "-".join(c.values()))
def test_checkout(case):
    page = open_checkout(browser=case["Browser"], os=case["OS"], locale=case["Locale"])
    assert page.pay(case["Payment"]).ok
```

Pasted rows, from the TSV or JSON output:

```python
@pytest.mark.parametrize("browser, os_name, locale, payment", [
    ("Safari", "iOS", "en-US", "ApplePay"),
    ("Chrome", "Android", "ar-SA", "PayPal"),
    # ... one tuple per generated row
])
def test_checkout(browser, os_name, locale, payment):
    ...
```

For invalid values, split on the `~`:

```python
@pytest.mark.parametrize("case", CASES)
def test_signup(case):
    bad = [k for k, v in case.items() if v.startswith("~")]
    form = {k: v.lstrip("~") for k, v in case.items()}
    result = signup(**form)
    if bad:
        assert result.error_field == bad[0]   # at most one per row
    else:
        assert result.ok
```

## Go

```go
func TestCheckout(t *testing.T) {
	f, err := os.Open("testdata/checkout.tsv")
	if err != nil {
		t.Fatal(err)
	}
	defer f.Close()
	r := csv.NewReader(f)
	r.Comma = '\t'
	rows, err := r.ReadAll()
	if err != nil {
		t.Fatal(err)
	}
	for _, row := range rows[1:] { // rows[0] is the header
		browser, osName, locale, payment := row[0], row[1], row[2], row[3]
		t.Run(strings.Join(row, "/"), func(t *testing.T) {
			// ... exercise the checkout with these four values
			_, _, _, _ = browser, osName, locale, payment
		})
	}
}
```

Or a literal table (`[]struct{ browser, os, locale, payment string }{ {"Safari", "iOS",
"en-US", "ApplePay"}, ... }`) with one entry per generated row. Put the files under
`testdata/`, which the go tool ignores.

## Jest / Vitest

```js
// checkout.cases.json: covarr gen checkout.model --quiet --format json -o checkout.cases.json
import cases from "./checkout.cases.json";

test.each(cases)("$Browser on $OS, $Locale, $Payment", ({ Browser, OS, Locale, Payment }) => {
  // ...
});
```

## JUnit 5

`@CsvFileSource` reads the TSV directly:

```java
@ParameterizedTest(name = "{0} on {1}, {2}, {3}")
@CsvFileSource(resources = "/checkout.tsv", delimiter = '\t', numLinesToSkip = 1)
void checkout(String browser, String os, String locale, String payment) {
    // ...
}
```

## Keep it honest in CI

Re-check the committed table against the model, so that editing one without the other fails
the build (exit status 1 when anything is missing or a row breaks a constraint):

```yaml
- run: cargo install --git https://github.com/Perdume/proofworks covarr
- run: covarr check tests/checkout.model tests/checkout.tsv
```

When the model changes, extend the old table instead of replacing it, so existing tests keep
their names and history. Adding a fifth locale to the checkout model:

```console
$ proofkit covarr gen checkout.model --quiet > checkout.tsv
$ sed 's/ar-SA$/ar-SA, ja-JP/' checkout.model > v2.model
$ proofkit covarr check v2.model checkout.tsv; echo "exit=$?"
22 rows: 0 violate constraints, 0 incomplete; 12 of 95 required 2-way tuples missing (lower bound 25 rows)
e.g. missing: Browser=Chrome, Locale=ja-JP
exit=1
$ proofkit covarr gen v2.model --seeds checkout.tsv --quiet > v2.tsv
$ tail -n +24 v2.tsv
Chrome	Windows	ja-JP	Card
Firefox	Linux	ja-JP	PayPal
Safari	iOS	ja-JP	ApplePay
Edge	Android	ja-JP	Card
Firefox	macOS	ja-JP	PayPal
$ proofkit covarr check v2.model v2.tsv
27 rows: 0 violate constraints, 0 incomplete; 0 of 95 required 2-way tuples missing (lower bound 25 rows)
```

Five new tests, the 22 old ones untouched. A table generated from scratch would be a little
smaller (the lower bound is 25) but would replace most existing rows; offer that only when
the user prefers the smaller suite.
