# multiguard

A `multipart/form-data` verifier that accepts a request body only when eleven
widely used form parsers all read it as the same list of fields and files, and
otherwise names the rule that makes it ambiguous. It also checks and sanitizes
upload filenames.

Form parsers disagree on the corners of RFC 7578 and RFC 2046: where a part
ends, which of two headers counts, how a quoted parameter is unescaped, what a
filename means. Each disagreement lets a front end (a WAF, an upload scanner, a
gateway in another language) check one set of fields while the application
acts on another. [FINDINGS.md](FINDINGS.md) has 18 reproducers on the current
releases, among them smuggled fields in Django and PHP and three formidable bugs
that lose or reorder uploads. Put multiguard in front of the parser your
application uses, and the two see the same form.

- `no_std` + `alloc`, zero dependencies, `#![forbid(unsafe_code)]`, builds for
  `wasm32-unknown-unknown`.
- One pass over the body, linear time (about 350 MB/s on adversarial data).
- Parts are byte ranges into your buffer; nothing is copied but names.

## Use

```rust
let form = multiguard::verify(content_type, &body)?;   // strict policy
for p in &form.parts {
    let data: &[u8] = form.data(&body, p);
    match &p.filename {
        Some(f) => println!("file {} {f} {:?} {} bytes", p.name, p.content_type, data.len()),
        None => println!("field {} = {:?}", p.name, core::str::from_utf8(data)),
    }
}
```

A rejection carries the rule, the byte offset and the part:

```rust
let err = multiguard::verify(ct, body).unwrap_err();
println!("{err}");   // B04 boundary-in-part: `--` + boundary inside a part's headers or data (part 0, byte 50)
```

- `verify_with(ct, body, &Policy::targets(Targets::of(Target::Django)))` checks
  only against the parsers you actually run. Framing rules always apply;
  semantic rules apply when they protect one of your targets.
- `Policy::AMBIGUITY_ONLY` leaves out the policy rule P01 (unsafe filenames).
- `diagnose(ct, body)` returns the parsed form or the framing error, plus every
  semantic finding, without stopping at the first.
- `filename::check`, `filename::sanitize`, `filename::basename`: is a name
  safe as one path component on Linux, macOS and Windows, and its safe form.

CLI:

```
multiguard verify [-c CT | -b BOUNDARY | --http] [-t TARGETS] [--policy strict|ambiguity] [--json] [-q] FILE...
multiguard list   [-c CT | -b BOUNDARY | --http] FILE
multiguard explain [RULE]
multiguard targets
multiguard filename NAME...
```

`--http` reads a raw HTTP request and takes the Content-Type from its headers
(and refuses duplicate Content-Type, Transfer-Encoding, or a Content-Length that
does not match). Exit status 0 means accepted, 1 rejected, 2 a usage or I/O
error.

## What is guaranteed

If multiguard accepts a body under `Policy::targets(T)`, each parser in `T`
hands the application exactly the parts multiguard lists, without an error:
the same names, filenames (or their absence), content types of files (as a
lowercased essence) and bytes. The order is the body order for the parsers
that return a list (Go's `multipart.Reader`, Starlette, busboy, undici,
multer); for the ones that return maps (Go's `ParseMultipartForm`, Werkzeug,
Django, formidable, Rack, PHP) it is the order of each name's values.

The parsers, as pinned in `research/multiguard/oracles`:

| Target | Parser | What the oracle reads |
|---|---|---|
| go-reader | Go 1.24.7 `mime/multipart` | `Reader.NextPart` |
| go-form | Go 1.24.7 `mime/multipart` | `Request.ParseMultipartForm` |
| starlette | Starlette 1.10.0 + python-multipart 0.0.34 | `await request.form()` (FastAPI) |
| werkzeug | Werkzeug 3.1.9 | `parse_form_data`, Flask's defaults |
| django | Django 6.1.4 | `request.POST`, `request.FILES` |
| busboy | busboy 1.6.0 | events (Express, multer.js) |
| formidable | formidable 3.5.4 | `form.parse` |
| undici | Node 22.23.5 (undici 6.29.1) | `await new Response(body).formData()` |
| multer | multer 3.1.0 (Rust) | `next_field` (axum, actix) |
| rack | Rack 3.2.9 | `Rack::Request#POST` (Rails, Sinatra) |
| php | PHP 8.3.6 | `$_POST`, `$_FILES` |

This is a tested claim, not a proof. It rests on the differential runs below,
on the pinned versions, and on the rules being conservative where the runs
found no split. multiguard rejects 2,701 recorded bodies on which all eleven
parsers agreed; that is the price of rules simple enough to explain.

## Rules

24 framing rules (where the body's structure itself is in doubt, they apply
whatever the targets), 23 semantic rules (each protects the parsers that read
an otherwise well-formed body differently) and one policy rule.
`multiguard explain RULE` shows the split behind each, and
[corpus/ambiguous/INDEX.tsv](corpus/ambiguous/INDEX.tsv) has a minimal
recorded witness for every rule.

| Rule | Rejects | Applies |
|---|---|---|
| C01 `not-form-data` | the media type is not exactly `multipart/form-data` | always |
| C02 `boundary-missing` | no `boundary` parameter, or more than one | always |
| C03 `boundary-syntax` | a boundary that is empty, longer than 70 bytes, all dashes, or has a byte outside `0-9 A-Z a-z ' + - . _` | always |
| C04 `content-type-params` | Content-Type parameters other than one `boundary` and an optional `charset=utf-8`, or spacing other than `; ` | always |
| C05 `boundary-keyword` | a boundary containing `json`, `octet-stream` or `urlencoded`, in any case | formidable |
| B01 `preamble` | bytes before the first boundary line | always |
| B02 `delimiter-suffix` | a boundary line with bytes after the boundary (transport padding, or a longer string that starts with the boundary) | always |
| B03 `bare-line-break` | a line break other than CRLF in a boundary line or part header | always |
| B04 `boundary-in-part` | `--` + boundary inside a part's headers or data | always |
| B05 `truncated` | no closing boundary, or a part without the blank line that ends its headers | always |
| B06 `epilogue` | anything after the closing boundary but one CRLF | always |
| B07 `empty-form` | a body with no parts | rack |
| B08 `boundary-in-data` | the boundary string (without the leading dashes) inside a part's data | undici |
| H01 `header-syntax` | a part header line without `:`, with an empty or non-token name, or with space before the colon | always |
| H02 `obs-fold` | a folded (continued) part header line | always |
| H03 `duplicate-header` | Content-Disposition or Content-Type twice in one part | always |
| H04 `transfer-encoding` | a Content-Transfer-Encoding part header | always |
| H05 `header-control` | a control byte (or DEL) in a part header | always |
| H06 `no-disposition` | a part without Content-Disposition | always |
| D01 `disposition-type` | a disposition type other than `form-data` | always |
| D02 `param-syntax` | Content-Disposition parameters not of the form `; name=value` (unterminated quotes, space around `=`, a stray `;`) | always |
| D03 `duplicate-param` | a Content-Disposition parameter given twice | always |
| D04 `param-name-case` | a parameter name not spelled `name` / `filename` | multer, rack |
| D05 `extended-param` | an RFC 5987 / 2231 parameter (`filename*=`, `name*=`) | always |
| D06 `backslash` | a backslash in a quoted parameter value | always |
| D07 `unquoted-value` | an unquoted parameter value (`name=f`, `name='f'`) | php |
| D08 `name-missing` | no `name` parameter | always |
| D09 `disposition-layout` | Content-Disposition not exactly `form-data; name="N"` with an optional `; filename="F"` | formidable, undici |
| T01 `part-content-type` | a part Content-Type that is not `type/subtype` with optional parameters | busboy, formidable, multer |
| N01 `name-not-utf8` | a field name that is not UTF-8 | always |
| N02 `empty-name` | an empty field name (`name=""`) | go-form, django, busboy, rack, php |
| N03 `php-rack-name` | a field name with `[`, `]`, `.` or space | rack, php |
| N04 `name-space` | a field name with leading or trailing whitespace | django |
| N05 `name-non-ascii` | a non-ASCII field name | busboy |
| N06 `name-percent` | `%XX` in a field name | werkzeug, undici |
| N07 `duplicate-name` | two parts with the same name | formidable, rack, php |
| F01 `empty-filename` | `filename=""` (an unfilled file input) | go-form, django, busboy, rack, php |
| F02 `path-separator` | a `/` or `\` in a filename (path traversal) | go-reader, go-form, django, busboy, rack, php |
| F03 `dot-filename` | a filename that is `.` or `..` | django, busboy |
| F04 `html-entity` | an HTML character reference (`&amp;`, `&#47;`) in a filename | django |
| F05 `filename-unprintable` | a control or non-printable character in a filename | django |
| F06 `filename-non-ascii` | a non-ASCII filename | busboy |
| F07 `filename-percent` | `%XX` in a filename | werkzeug, formidable, undici, rack |
| F08 `filename-not-utf8` | a filename that is not UTF-8 | always |
| F09 `field-file-split` | a file part without Content-Type, or a field part with one | busboy, formidable, rack |
| V01 `value-not-utf8` | a field value (no filename) that is not UTF-8 | starlette, werkzeug, django, busboy, formidable, undici |
| V02 `value-bom` | a field value that starts with a UTF-8 byte order mark | undici |
| P01 `unsafe-filename` | a filename that is not safe as one path component on Linux, macOS and Windows (see `filename::check`) | `STRICT` only |

## Results

- **Soundness replay** (in `make verify`): 32,272 requests, recorded once
  through all eleven parsers ([tests/data/oracle-record.tsv](tests/data/oracle-record.tsv)):
  6,220 bounded-exhaustive variants of plain bodies, 20,000 random bodies,
  6,000 well-formed near misses up to 70 KB, and 52 real requests. 20,772 of
  them split the parsers. Per target, every body multiguard accepts for that
  target alone is read by it exactly as multiguard reads it: 0 violations.
  8,799 bodies are accepted for all eleven.
- **Fresh seeds** (in `make verify-full`): requests generated from seeds never
  recorded, run through the parsers and checked the same way. 26,000 at seed
  1,000,000: 0 violations. A 65,000-request run at seed 5,000,000 found one
  violation (a boundary containing `JsOn`, FINDINGS.md MG-19), which became
  rule C05; after it, that run and another 65,000 at seed 9,000,000 found 0.
- **Real producers** ([corpus/real/producers.tsv](corpus/real/producers.tsv)):
  the same five forms sent by Chromium (form submission and `fetch`), curl
  8.5, requests, httpx, urllib3, Go's `multipart.Writer`, Node's `fetch`, the
  `form-data` package 4.0.7 and Ruby's Net::HTTP. No producer's framing is
  rejected. 20 of 52 are accepted for every target; the rest carry content the
  parsers read differently (a Korean filename: busboy reads it as Latin-1; a
  `tags[]` field: PHP and Rack make it an array; a quote in a filename: Go and
  Ruby escape it with a backslash, which four parsers drop), and the rule says
  which.
- **Robustness**: 1,000,000 mutated bodies without a panic, every accepted
  one re-encoded canonically and verified again to the same form; linear time
  in parts and in near-miss data.

## Gate

```
make verify.multiguard        # from the repository root; about 15 s warm
make verify-full.multiguard   # installs the parsers, about 5 min
```

`verify`: hygiene (no_std, forbid(unsafe_code), no `unsafe`, zero
dependencies), the wasm32 build, and `cargo test --release`: the witness and
findings corpora, the real corpus, the soundness replay, robustness, linear
time and the filename sanitizer. `verify-full` adds: the FINDINGS.md
reproducers still split the parsers as recorded (and MG-17 still reproduces
against the real formidable), the record reproduces line for line
when all eleven parsers run again, and `FRESH_N` (default 20,000) fresh random
requests give 0 violations.

## Layout

```
src/lib.rs            API: verify, verify_with, diagnose, Policy, Form, Part, Rejection
src/parse.rs          the strict RFC 7578 reading and every rule check
src/rules.rs          Rule, Target, Targets; what each rule rejects and the split behind it
src/filename.rs       filename check / sanitize / basename
src/main.rs           CLI
tests/common/         the request generator (x, r and c sets) and the view format
tests/data/           the oracle record
corpus/ambiguous/     one witness per rule
corpus/findings/      FINDINGS.md reproducers
corpus/real/          requests from real producers
examples/corpus.rs    export requests for the oracles, diagnose, pick witnesses
../../research/multiguard/
  oracles/            the eleven pinned parsers and run.py
  producers/          the capture server and producer scripts
  record.py           write or check the record
  fresh.py            fresh-seed soundness
  analyze.py          per-rule and per-target analysis
  witness.py          run the parsers on the witnesses, readably
  findings/           findings.py and the two live formidable checks
```
