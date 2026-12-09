# mimeguard

A `Content-Type` parser that reads values exactly as browsers do, and a
guard for values that browsers and backend parsers read differently.

A browser decides how to render a response (its MIME type) and how to decode
it (its charset) with the WHATWG algorithms: Fetch "extract a MIME type" over
MIME Sniffing "parse a MIME type". The code that checks the response before
it gets there (upload filters, sanitizers, proxies, frameworks) usually
parses `Content-Type` with something else, most often Go's
`mime.ParseMediaType` or Python's `email.message`. When the two disagree, the
check validates one type or charset and the browser uses another:

| `Content-Type` value | browser | Go `mime.ParseMediaType` | Python `email.message` |
|---|---|---|---|
| `text/html;test;charset=gbk` | text/html, decodes as GBK | error (no charset seen) | text/html, gbk |
| `text/plain, text/html` | **text/html** | error | text/plain |
| `text/html;charset =gbk` | text/html, no charset | charset=gbk | charset=gbk |
| `bogus` | no type: the body is sniffed | `bogus` | text/plain |
| `text/html;charset=utf-8;charset*=utf-8''utf-7` | decodes as UTF-8 | **charset=utf-7** | utf-8 |
| `charset=utf-7` | no type | error | text/plain, **utf-7** |
| `text/html;charset=gbk;charset=utf-8` | GBK | error (duplicate) | gbk |
| `text/plain;charset*=a%00b''x` | text/plain | text/plain | `get_content_charset()` **raises ValueError** |

Every cell above is the output of the real runtimes (Go 1.24.7, CPython
3.13.18), which the models in this crate reproduce on all 10,309 values of
the oracle record.

What the crate gives you:

- `parse` / `parse_bytes`: WHATWG "parse a MIME type", serialization,
  essence and `charset`; 958/958 web-platform-tests cases.
- `fetch::extract_mime_type`: Fetch "extract a MIME type" over one or more
  `Content-Type` headers (comma lists, `*/*` skipping, charset carry-over);
  20/20 WPT header lists. `fetch::legacy_extract_encoding` and
  `encoding::from_label` (all 228 Encoding Standard labels) name the decoder
  the browser picks.
- `guard::analyze`: what the browser, Go and Python each see, and every
  disagreement: acceptance, essence, charset (hidden, phantom, different),
  comma lists, Python raising.
- `guard::strict`: accepts only a small grammar on which the browser, Go
  and Python provably agree on the essence and every parameter, and returns
  the canonical form; refuses everything else with a reason and byte offset.
- `guard::repair`: the browser's reading of the headers, re-serialized into
  that grammar (parameters it cannot carry are dropped and listed), for a
  proxy that rewrites instead of refusing.
- `groups`: MIME type groups (JavaScript, JSON, XML, HTML, scriptable, ...)
  and "minimize a supported MIME type".

`no_std` + `alloc`, zero dependencies, `#![forbid(unsafe_code)]`, builds for
`wasm32-unknown-unknown`. About 160 ns to parse a typical value and 1 µs for
a full three-parser analysis (`examples/bench.rs`, one 2.3 GHz Xeon core).

## Use

```text
mimeguard check 'text/html;test;charset=gbk'       # exit 1: parsers disagree
mimeguard check --json < values.txt                # one value per line
mimeguard headers 'text/plain;charset=gbk' 'text/html'   # several headers of one response
mimeguard canon 'Text/HTML; Charset="utf-8"'        # text/html;charset=utf-8, or REFUSED
mimeguard repair 'text/plain, text/html'            # text/html
mimeguard parse --escaped 'text/html;charset=gbk\x0b'
```

```text
$ mimeguard check 'text/html;test;charset=gbk'
value:   text/html;test;charset=gbk
browser: text/html;charset=gbk  (decodes as GBK)
go:      error "mime: invalid media parameter" (media type text/html)
python:  text/html  charset=gbk
FLAG    go:rejects-what-browser-accepts go:charset-hidden
```

Exit status: 0 consistent / accepted, 1 a disagreement or refusal, 2 usage
error. `--escaped` reads `\xHH`, `\t`, `\r`, `\n` and `\\` in values.

Library:

```rust
let m = mimeguard::parse_bytes(b"text/html;charset=gbk").unwrap();
assert_eq!((m.essence().as_str(), m.charset()), ("text/html", Some("gbk")));

// Several Content-Type headers, as a browser combines them.
let headers: [&[u8]; 2] = [b"text/plain;charset=gbk", b"text/html"];
let m = mimeguard::fetch::extract_mime_type(&headers).unwrap();
assert_eq!(m.to_string(), "text/html");

// Refuse anything a backend could read differently; store the canonical form.
let canonical = mimeguard::guard::canonicalize(b"Text/HTML; Charset=\"utf-8\"").unwrap();
assert_eq!(canonical, b"text/html;charset=utf-8");
assert!(mimeguard::guard::strict(b"text/html;charset =gbk").is_err());

let report = mimeguard::guard::analyze(b"text/plain, text/html");
assert!(!report.is_consistent());
```

## The strict grammar

```text
value  = OWS type "/" subtype *( OWS ";" OWS param ) OWS
OWS    = *( SP / HTAB )
type   = 1*tchar          subtype = 1*tchar      ; essence is not */*
param  = name "=" ( 1*tchar / DQUOTE *qdtext DQUOTE )
name   = 1*( tchar except "*" )                   ; no RFC 2231 names
qdtext = HTAB / SP / %x21 / %x23-3A / %x3C-5B / %x5D-7E
                                                  ; no " \ ; and no bytes >= 0x80
```

with no parameter name twice (case-insensitively). Everything real-world
`Content-Type` values need fits (types, `charset`, `boundary`, quoted values
with spaces, commas, `=`, `/`), and on every value of it the browser, Go and
Python read the same essence; Go reads every parameter exactly; Python reads
the same charset (lowercased). The canonical form (WHATWG serialization) is
itself strict and a fixpoint.

## What is verified (`make verify`, ~27 s on 4 vCPU)

- **WHATWG conformance** on the unmodified WPT files: 958/958
  `mime-types` + `generated-mime-types` serializations (as strings, and
  956/956 as bytes), 41 `encoding` and 77 `minimizedMIMEType` fields, 20/20
  Fetch `content-types` header lists (MIME type, encoding, document type),
  228/228 Encoding Standard labels against `encodings.json`.
- **Models against the real runtimes.** `tests/data/oracle-record.tsv` holds
  10,309 values (the WPT inputs, the Fetch header values, 4,000 structured
  values, RFC 2231 forms, codec names, 2,500 byte mutations, and every
  canonical and repaired output) with the output of Go 1.24.7
  `mime.ParseMediaType`, CPython 3.13.18 `email.message` and Node 22.23.5
  `util.MIMEType`. The Go model matches 10,309/10,309 (media type, every
  parameter, error kind); the Python model 10,169/10,169 (content type,
  charset, `ValueError`), the other 140 being RFC 2231 charsets in one of
  the 32 Python codecs that rewrite ASCII (UTF-7, UTF-16/32, EBCDIC, ...),
  which the model reports as unmodeled and the guard flags.
- **Guard completeness (G1).** On every recorded value, the disagreements
  computed from the *real* Go and Python output equal what `analyze`
  reports. On the 956 WPT inputs, Go disagrees with the browser on 397
  (378 rejects what the browser renders, 10 accepts what it rejects, 20
  hides the charset the browser decodes with, 5 sees a charset the browser
  ignores, 4 a different one) and Python on 390 (375 fail open to a type,
  9 different charset, 5 phantom, 1 hidden).
- **Strict soundness (G2, G3, G5).** All 268 recorded strict values (and
  their canonical forms) are read identically by real Go, Python and Node;
  all 9,207 recorded values with a real disagreement are refused. Over an
  exhaustive enumeration of 885,552 strict values the models agree on
  essence and every parameter.
- **Repair (G4).** 4,440 repaired values, all recorded, strict, and equal to
  the browser's MIME type minus the parameters reported as dropped.
- **Fuzz against a step-by-step reference** (an independent transliteration
  of the spec text over `Vec<char>`): parser, "get, decode, and split" and
  "extract a MIME type" agree on all 1,948,717 byte strings of length ≤ 6
  over 11 significant bytes, 300,000 structured and mutated values, 200,000
  Unicode strings and 100,000 header lists, with strict, canonical and
  repair invariants on each.

`make verify-full` also re-runs Go, Python and Node over a freshly generated
corpus and requires the record byte for byte, regenerates the encoding and
Python codec tables, and runs the fuzz at 10x (21,435,888 exhaustive values).

## Defects found in other parsers

Details and reproductions are in `research/mimeguard/README.md`.

1. **Node.js 22 `util.MIMEType` parses text after a quoted value as new
   parameters.** `text/html;x="a"zcharset=utf-7` is `text/html;x=a` in
   browsers and `text/html;x=a;charset=utf-7` in Node 22.23.5: after the
   closing quote it skips one code point instead of everything up to the
   next `;`. Node's output on all 10,309 recorded values equals the WHATWG
   reference with exactly that change; it differs from WHATWG on 95. The
   suite has no case with `=` in the junk after a quoted value, so Node 22
   passes WPT 958/958. The `v22.x` branch still has this parser; `main`,
   `v24.x` and `v26.x` have a rewritten one that does not.
2. **CPython `Message.get_content_charset()` raises `ValueError`** for an RFC
   2231 charset whose charset name contains NUL, and `%00` makes one from an
   ASCII-only header: `Content-Type: text/plain; charset*=a%00b''x`. Only
   `LookupError` and `UnicodeError` are caught there. Reproduced through
   `http.client` (a server can make a client's `get_content_charset()`
   raise); the same `except` clause is on the 3.13, 3.14 and main branches.
3. Python decodes RFC 2231 charset names with any codec the value names, so
   `charset*=utf-7''+AGc-bk` and `charset*=cp037''%87%82%92` both read as
   `gbk`; Go decodes `charset*` and lets it override a plain `charset`
   (row 5 of the table). Browsers ignore `charset*` entirely.

## Layout

- `src/whatwg.rs` parse and serialize; `src/fetch.rs` header extraction;
  `src/encoding.rs` + generated `src/encoding_table.rs`; `src/groups.rs`
- `src/go.rs`, `src/python.rs` (+ generated `src/python_codecs.rs`): the models
- `src/guard.rs`: analyze, strict, canonicalize, repair; `src/bin/mimeguard.rs`
- `tests/data/`: WPT files, `encodings.json`, `oracle-record.tsv`
- `tests/common/reference.rs`: the step-by-step reference (and the Node 22 quirk)
- `examples/corpus.rs`: the oracle corpus; `research/mimeguard/`: the Go,
  Python and Node oracle programs, `oracles.sh`, table generators
