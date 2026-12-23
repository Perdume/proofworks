# csvguard

Read CSV without losing a byte, and know how every popular reader will read it.

The same CSV file is routinely read as different tables by different programs, without an
error on either side: Go deletes the CR of a CRLF inside quotes (in RFC 4180's own
example), pandas silently drops a line of spaces, papaparse splits `a;b;c,d` on semicolons,
PHP lets a Windows path ending in `\` swallow the closing quote, five readers keep a BOM in
the first header. [FINDINGS.md](FINDINGS.md) lists what was found.

csvguard is a zero-dependency Rust library and command-line tool built on executable
models of eight readers, each checked against the real one:

| id | reader (as modelled) |
|---|---|
| `python` | CPython 3.13 `csv.reader(open(path, newline=''))` |
| `pandas` | pandas 3.1 `read_csv(path, header=None, dtype=str, na_filter=False)`, C engine |
| `go` | Go 1.24 `encoding/csv` `NewReader(f).Read()` |
| `rust` | Rust `csv` 1.3 `ReaderBuilder::new().has_headers(false)` `.records()` |
| `papaparse` | papaparse 5.7 `Papa.parse(text)` |
| `csv-parse` | csv-parse 6.1 `parse(text)` (`csv-parse/sync`) |
| `ruby` | Ruby 3.3 `csv` 3.2 `CSV.new(text).each` |
| `php` | PHP 8.3 `fgetcsv($stream)` |

## Use

```
$ csvguard check data.csv            # where the file leaves the portable profile
data.csv:3:13: C01 carriage return outside a CRLF line break (go, ruby, php)
data.csv:5:16: X01 backslash before a quote inside a quoted field (php)

$ csvguard lint data.csv             # what each reader makes of it
data.csv: 2 problems
  3:13: C01 carriage return outside a CRLF line break (go, ruby, php)
  5:16: X01 backslash before a quote inside a quoted field (php)
RFC 4180: 4 rows, up to 3 fields each
  python, pandas, rust, papaparse, csv-parse, ruby read it as RFC 4180 does
  go         row 3 field 3: "line1\nline2" instead of "line1\r\nline2"
  php        row 4 field 3: "C:\\temp\\\"\r\n" instead of "C:\\temp\\"

$ csvguard fmt --lf-values data.csv > clean.csv   # rewrite it so all eight agree
$ csvguard read --reader php data.csv              # rows as a reader returns them (JSON lines)
$ csvguard explain C01                             # a rule, its examples, its readers
```

`check` and `lint` exit with 1 when they find a problem, so either works as a CI step.
`--strict` also removes the default profile's three allowances (Ruby's nil for an empty
unquoted field, papaparse's extra row after a final line break, papaparse's
`UndetectableDelimiter` on one-column files).

As a library:

```rust
use csvguard::{parse, check, lint, lint_summary, format, Profile, FormatOptions, Dialect};

let doc = parse(bytes);                 // never fails, never rewrites a byte
assert_eq!(doc.to_bytes(), bytes);      // spans tile the input
let table = doc.rows();                 // values as RFC 4180 reads them
let problems = check(bytes, Profile::default());
let report = lint(bytes, Profile { strict: true });   // per-reader readings and differences
let brief = lint_summary(bytes, Profile::default());  // the differences alone, one reading in memory at a time
let out = format(&table, FormatOptions::default())?;   // portable bytes, or why not
let php = Dialect::Php.read(text);       // what PHP's fgetcsv returns, error included
```

`lint` keeps all eight readings and the RFC 4180 table as strings, about 150 bytes per input
byte on a file of one-character fields. `lint_summary`, which the `lint` command uses, reads
the table from the parsed document and drops each reading once compared: about 33 bytes per
input byte on the same file (the `lint` command on a 4 MB file peaks at about 210 MB of RSS
instead of 1.2 GB).

The library is `#![no_std]` (with `alloc`), `#![forbid(unsafe_code)]`, has no
dependencies and builds for `wasm32-unknown-unknown`; the binary needs `std`.

## What is guaranteed, and how it is checked

* **Verbatim reading.** `parse` keeps every byte: every input of up to 8 bytes over
  `a , " CR LF 0xFF` prints back to itself, and the writer's output for random tables reads
  back exactly.
* **Faithful models.** Each model returns the same rows, fields, nulls and error kind as
  its real reader on 320,066 generated documents (`tests/corpus.rs`, digests recorded from
  the real readers by `research/csvguard/record.py`).
* **Portable means portable.** A document that passes `check` is read as its RFC 4180
  table by all eight: checked on the models for every document of up to 6 characters over
  12 symbols (3,257,437 documents), all corpus documents and 128 random tables with blanks
  and U+FEFF where pandas starts on its next 262,144 bytes, and on the real readers for the
  460,557 portable short documents, 10,000 `fmt` outputs and 64 such tables.
  [SPEC.md](SPEC.md) states the profile and the argument.
* **fmt is safe.** Its output passes `check` (it is checked before it is returned), is read
  back as the input table by all eight models, and is canonical.
* **Linear time.** `parse`, `check`, the eight models and `lint_summary` take time in
  proportion to the input, on a file of one line too. `tests/robust.rs` holds eight times
  the input to under 24 times the time on rows of quoted fields, and twice the input to
  under three times the time on three shapes of one line (2 MiB, and 16 MiB for `parse`).
  The models keep their readers' answers and not their cost: the papaparse model does not
  repeat the searches that made papaparse before 5.7.1 take the square of the size
  (CVE-2026-127056).

## Conformance suite

[conformance/cases.jsonl](conformance/cases.jsonl): 43 named inputs (RFC 4180 section 2,
each finding and rule that a short input shows) with what each real reader returned, the
RFC 4180 table and the rules `check` reports. `research/csvguard/conformance.py`
regenerates it from the real readers; `tests/conformance.rs` holds the models to it.
Another CSV implementation can use it to see which reader it behaves like.

## Gate

`make verify` (about 35 s): no_std/unsafe hygiene, wasm32 build, and the tests above.
`make verify-full` adds the real readers: it builds them (`research/csvguard/oracles`),
re-records the corpus and compares the digests (drift), re-runs the conformance cases,
runs the portable documents and `fmt` outputs through them, and runs the exhaustive tests
one symbol deeper.

## Limits

* Comma-separated files only; a `;`- or TAB-separated file reads as one column.
* The models take text: decoding (U01) is described, not modelled.
* Readers are modelled with the default options of the call shown above; other options
  (pandas' `skip_blank_lines=False`, csv-parse's `relax_quotes`, ...) are other readers.
* pandas 3.1 may read a local file of 5 MB or more, named by its path, in several threads
  at once (`_read_csv_parallel`). The model is of the serial reader, which pandas uses for
  a buffer, for a smaller file and wherever the parallel read gives up. Rule S02 is about
  that reader too: the threads do not read in chunks.
