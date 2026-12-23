# Findings: where eight CSV readers read the same file differently

Observed with CPython 3.13.18 `csv`, pandas 3.1.2 (C engine), Go 1.24.7 `encoding/csv`,
Rust `csv` 1.3.1, papaparse 5.7.1, csv-parse 6.1.0, Ruby 3.3.6 `csv` 3.2.8 and PHP 8.3.6
`fgetcsv`, each called the way most programs call it (see `csvguard readers`). Every
reproducer below is a case in [conformance/cases.jsonl](conformance/cases.jsonl) or a
document of the generated corpus, and `make verify-full` re-runs the real readers on all
of them. Rows marked "pandas up to 3.0" were observed with pandas 3.0.5 and say what 3.1
does. Inputs are written as escaped strings. "Silent" means the reader reports no error.

None of the eight is wrong by its own documentation in every case below; several follow a
documented choice (Go's CR removal, PHP's escape character, papaparse's delimiter guess).
The point is that a CSV file written by one program is routinely read as another table by
the next, with no error on either side.

## Silent data changes

| # | reader | input | what happens | RFC 4180 / most readers |
|---|---|---|---|---|
| 1 | Go | `"\"aaa\",\"b\r\nbb\",\"ccc\"\r\n"` (RFC 4180's own section 2.6 example) | the CR of a CRLF inside quotes is deleted: `b\nbb` | `b\r\nbb` |
| 2 | pandas up to 3.0 | `",\n\r a"` (5 bytes) | **262,145 rows** of `["", ""]`, no error (3.1: 2 rows) | 3 rows (Python); the eight readers give eight different results |
| 3 | pandas up to 3.0 | 64 columns, a 65-field row at line 8,193 | the extra field is dropped silently; the same row at line 101 raises "Expected 64 fields in line 101, saw 65" (3.1 raises at both) | error or ragged row |
| 4 | pandas up to 3.0 | 64 columns, a 60-field row at line 8,193 | raises "Expected 60 fields in line 8194, saw 64", blaming the good rows; the same row at line 101 is padded silently (3.1 pads both) | |
| 5 | pandas | `"x" * 262144 + "\ufeffy\n"` | the U+FEFF in the middle of the value is deleted (it sits where pandas' second 262,144-byte chunk starts); at character 1,000 it is kept | value kept |
| 6 | pandas up to 3.0 | `"a,b\0c\n"` | the value is cut at the NUL: `b` (3.1 keeps it) | `b\0c` |
| 7 | pandas | `"a\n \nc\n"` | a line of spaces is skipped: the row `[" "]` is lost | `[" "]` |
| 8 | papaparse | `"a;b;c,d\ne;f;g,h\n"` | the delimiter guess picks `;`: rows `["a","b","c,d"]`, no error | `["a;b;c","d"]` |
| 9 | papaparse | `"a\tb\tc,d\ne\tf\tg,h\n"` | same with TAB | |
| 10 | papaparse | `"a,b,c\n"` (any file ending in a line break) | one more row, `[""]` | no extra row |
| 11 | papaparse | `"a,b\r\nc,d\ne,f\n"` | the line break is guessed once (CRLF): `d\ne` and `f\n` become values of row 2 | 3 rows |
| 12 | PHP | `"\"C:\\temp\\\",x\n"` | the escape character `\` swallows the closing quote: one field `C:\temp\",x\n` | `["C:\temp\", "x"]` |
| 13 | PHP | `"a, \"b\"\n"` | the space before the quote is skipped: `b` | ` "b"` (Python, pandas, Rust), error (Go, csv-parse, Ruby) |
| 14 | Go, PHP | `"a,b\rc,d"` (classic Mac line breaks) | one record `["a","b\rc","d"]` | two records |
| 15 | Ruby | `"a,,c\n"` | the empty field is `nil` | `""` |
| 16 | five readers | `"\ufeffid,name\n1,x\n"` | Python, Go, csv-parse, Ruby and PHP keep the BOM: the first header is `\ufeffid`, so a lookup of `id` fails | pandas, Rust csv, papaparse drop it |
| 17 | csv-parse | `"\"a\"\0b,c\n"` | text after a closing quote is accepted when it starts with NUL (`"a"xb` is an error) | |
| 18 | pandas | `"   a,b\n" * 40000` | row 37,450 loses a blank: `"  a"`. The blank is the last byte of a 262,144-byte chunk, and to read a line that starts with blanks pandas goes back no further than the start of the next chunk | `"   a"` |

## The same file, many readings

| input | readings |
|---|---|
| `"\"b\\\"c\",d\n"` (backslash-escaped quote, as MySQL and PHP write it) | `b\c"` (Python, pandas, Rust), `b\"c` (papaparse, PHP), error (Go, csv-parse, Ruby) |
| `"a,b\n\nc,d\n"` (blank line) | `[]` (Python, Ruby), `[null]` (PHP), `[""]` (papaparse), skipped (pandas, Go, Rust), whole file rejected (csv-parse) |
| `"\n"` | six different results, including pandas' `EmptyDataError` |
| `"a,\"b\n"` (unterminated quote) | read to the end (Python, Rust, PHP, papaparse with an error entry), error (pandas, Go, csv-parse, Ruby) |
| `"a,b\nc\n"` (short row) | ragged (Python, Ruby, PHP, papaparse), padded (pandas), error (Go, Rust, csv-parse) |
| `"a,b\nc,d,e\n"` (long row) | ragged (Python, Ruby, PHP, papaparse with no error), error (pandas, Go, Rust, csv-parse) |

## Reader errors on ordinary-looking files

| reader | input | error |
|---|---|---|
| Ruby | `"a,\"x\r\ny\"\nb,c\n"` | `Any value after quoted field isn't allowed`: the row separator is guessed from the first line break in the file, inside quotes or not, here CRLF |
| Ruby | `"\"x\ny\",b\r\nc,d\r\n"` | `Unquoted fields do not allow new line <"\r\n">`: the LF inside quotes is taken as the row separator |
| pandas up to 3.0 | `"x\ny\r  a"` | `Buffer overflow caught - possible malformed input file` (3.1 reads 3 rows) |
| csv-parse | `"a,b\n\nc,d\n"` | `CSV_RECORD_INCONSISTENT_FIELDS_LENGTH`: a blank line is a record of one field |
| Python | a field of 131,073 characters | `field larger than field limit (131072)` |
| pandas | `""` | `EmptyDataError` (the others return no rows) |

## What a portable CSV file must avoid

`csvguard check` turns the findings into 19 rules (`csvguard explain` lists them with the
readers each one trips). A file that passes is read as its RFC 4180 table by all eight
readers. This was checked on the models for every document of up to 6 characters over
`a , " LF CR space TAB \ ; NUL é U+FEFF` (3,257,437 documents, 460,557 of them portable) and
on the 320,066 corpus documents and 128 random tables with a chunk boundary of pandas, and
on the **real readers** for all 460,557 portable short documents, 10,000 formatter outputs
and 64 such tables: 0 disagreements. Each rule's examples are misread by exactly the readers
the rule names, on the real readers too.

## Numbers

* 8 reader models, each reproducing its real reader on 320,066 generated documents (rows,
  fields, nulls and error kinds; 64-bit digest per 1,024 documents).
* The models include pandas' tokenizer down to its data chunks of 262,144 bytes
  (findings 5 and 18 come from them), papaparse's line-ending and delimiter guesses, Ruby's
  row-separator detection and PHP's `fgetcsv` state machine.

## Status upstream

Not reported by this project. Related reports exist for some behaviours of pandas up to 3.0
(for example [pandas-dev/pandas#47566](https://github.com/pandas-dev/pandas/issues/47566) on
inconsistent field-count checks, and several "Buffer overflow caught" reports such as
[#11166](https://github.com/pandas-dev/pandas/issues/11166)); the minimal reproducers here
have not been matched against them one by one. Go documents finding 1 ("Carriage returns
before newline characters are silently removed") and PHP documents its escape character.
