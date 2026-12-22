# The portable CSV profile

A CSV document is *portable* when Python `csv`, pandas, Go `encoding/csv`, Rust `csv`,
papaparse, csv-parse, Ruby `CSV` and PHP `fgetcsv` (the versions and calls in
[FINDINGS.md](FINDINGS.md)) all read it as the same table: the one RFC 4180 says it holds.
This file defines the profile; `csvguard check` decides it and `csvguard fmt` writes it.

## 1. The RFC 4180 reading

`csvguard::parse` reads RFC 4180 section 2 with three relaxations, each recorded in the
returned document:

* a record may end in LF as well as CRLF (`Record::line_break`);
* a field may hold any byte but `,` `"` CR LF;
* a UTF-8 byte order mark before the first record is set apart (`Document::bom`).

It never fails and keeps every byte: the BOM, each field's span (quotes included), the
commas and each record's line break tile the input, so `Document::to_bytes` returns it
unchanged (checked on every byte string of up to 8 bytes over `a , " CR LF 0xFF`). Where
the input breaks RFC 4180 it records an issue and reads on as Python does: a quote in an
unquoted field is data (R01), text after a closing quote is appended (R02), an
unterminated quoted field runs to the end (R03), and a lone CR ends a record (C01).

The *table* of a document is its records' field values. A value is the field's bytes,
or for a quoted field the bytes between its quotes with `""` read as `"`; line breaks
inside quotes are part of the value exactly as written.

## 2. Rules

A document is in the default profile when none of these holds (`csvguard explain CODE`
shows each rule's examples and what each reader does):

| rule | the document has | readers it trips |
|---|---|---|
| U01 | bytes that are not UTF-8 | python, pandas, rust, papaparse, csv-parse, ruby |
| B01 | a byte order mark | python, go, csv-parse, ruby, php |
| E01 | no records | pandas |
| R01 | a quote inside an unquoted field | go, csv-parse, ruby |
| R02 | text after a closing quote | go, papaparse, csv-parse, ruby |
| R03 | an unterminated quoted field | pandas, go, papaparse, csv-parse, ruby |
| C01 | a CR that is not part of a CRLF ending a record (inside quotes too) | go, ruby, php |
| L01 | records ending in both LF and CRLF | papaparse, csv-parse, ruby |
| L02 | CRLF records, and the first LF of the file is not preceded by CR | ruby |
| K01 | a record that is one empty unquoted field (a blank line) | python, pandas, go, rust, ruby, php |
| K02 | a record that is one unquoted field of only spaces and tabs | pandas |
| F01 | a record with another number of fields than the first | pandas, go, rust, csv-parse |
| X01 | `\"` inside a quoted field (after the opening quote, closing quote included) | php |
| P01 | papaparse's delimiter guess is not `,` | papaparse |
| S01 | a value of more than 131,072 characters | python |
| S02 | a multiple of 262,144 bytes inside or right after the spaces and tabs that start a record (other than K02), or right before a U+FEFF in the first record | pandas |

N01 (a NUL inside a record) was retired when the pandas model moved to pandas 3.1, which
keeps a NUL in the value as the other seven readers do; pandas up to 3.0 cut the value
there. The code is not reused.

The *strict* profile also requires:

| rule | the document has | readers it trips |
|---|---|---|
| Z01 | an empty unquoted field in a record of two or more fields | ruby (nil) |
| T01 | a line break after the last record | papaparse (extra row `[""]`) |
| P02 | papaparse finds no delimiter (one field per row, or too few rows) | papaparse (`UndetectableDelimiter`) |

## 3. The guarantee

For a document that passes the default profile, every reader returns the table with no
error, except that Ruby may return `nil` for an empty value, papaparse may add one row
`[""]` after a final line break, and papaparse may report `UndetectableDelimiter` (it then
splits on commas anyway). For a document that passes the strict profile there are no
exceptions: every reader returns exactly the table, as strings, and no error.

The rules are a sufficient condition, and close to a necessary one. Each rule's examples
break only that rule and are misread by exactly the readers the rule names. Of the 23,587
documents of up to 5 characters over `a , " LF CR space \ ; NUL` that break exactly one
rule, every one is misread by some reader except 1,645 that break only C01 (such as `a\r`,
a file ending in a lone CR) and 10 that break only X01 (such as `"\\"`).

## 4. How the guarantee is established

1. **Models.** Each reader is modelled in Rust from its source code (`src/dialect/`), down
   to pandas' data chunks of 262,144 bytes, papaparse's line-ending and delimiter
   guesses, Ruby's row-separator detection and PHP's `fgetcsv` loop. Every model reproduces
   its real reader on 320,066 generated documents (every document of up to 6 characters
   over two alphabets, random and mutated tables, long tables, and documents at the size
   limits); `tests/corpus.rs` replays the recorded digests on every `make verify`.
2. **Exhaustive check on the models.** Every document of up to 6 characters over
   `a , " LF CR space TAB \ ; NUL é U+FEFF` (3,257,437 documents) and every corpus document
   that passes either profile is read as its table by all eight models
   (`tests/portable.rs`). `make verify-full` goes to 7 characters: 39,089,245 documents,
   4,285,579 of them portable, all read alike. The chunks of pandas are out of reach of
   short documents: 128 random tables of 256 KiB and more have blanks, U+FEFF and quoted
   line breaks where a chunk starts (2,048 in `make verify-full`). The ones that pass are
   read alike too, and the ones that break S02 alone are misread by pandas alone.
3. **Check on the real readers.** `make verify-full` runs the real readers on all
   portable documents of step 2 (460,557 default, 110,998 strict), 15,000 outputs of
   `csvguard fmt` and 64 tables with a chunk boundary, and on each rule's examples:
   0 disagreements, and each rule's examples are misread by exactly the readers it names.

## 5. Canonical form

`csvguard fmt` (`csvguard::format`) writes a table in the profile, or explains why it
cannot:

* fields are separated by `,`, records end in LF (CRLF with `--crlf`), and the last record
  ends in a line break (none under `--strict`);
* a value is quoted when it holds `,` `"` LF, when it is the only field of its record and
  empty or only spaces and tabs, when it starts the file with U+FEFF, when pandas would
  lose its leading blanks or a U+FEFF of it (S02), and under `--strict` when it is empty;
  `"` is doubled;
* if papaparse would still guess another delimiter, or S02 still holds, values holding
  `TAB | ; U+001E U+001F` are quoted, then every value that can be;
* a value with a CR, a value over 131,072 characters, a value that must be quoted
  but contains `\"` or ends in `\` (PHP), a ragged table (without `--pad`) and an empty
  table are refused;
* the output is run through `check` before it is returned.

Formatting the table read from a formatted document gives the same bytes.
