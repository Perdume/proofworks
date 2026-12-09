# dataurlguard

Decode a `data:` URL exactly the way browsers do, and find the `data:` URLs
that backend parsers decode to different bytes or a different type.

A sanitizer, scanner or upload filter that checks a `data:` URL with its own
parser is only as good as the agreement between that parser and the browser
that will load the URL. They often disagree. Python's `urllib` does not see the
`; base64` marker (with a space) and hands the scanner the raw base64 text,
while the browser decodes and renders it. PHP turns `+` into a space. axios,
node-fetch, PHP and Python keep the `#fragment` in the body. The Rust
`data-url` crate skips URL path normalisation, so `data:/,AAA/../,BBB` is
`AAA/../,BBB` to it and `BBB` to a browser. Chromium itself departs from the
standard: it keeps tabs and newlines the standard removes, and renders
`data://text/html,...` as `text/html` where the standard says `text/plain`.

- `dataurlguard::parse` is the WHATWG Fetch "data: URL processor", including
  the part of the URL Standard parser a `data:` URL goes through (authority,
  IPv6, dot segments, opaque paths, query, fragment) and the MIME Sniffing
  type parser. It equals the WHATWG reference implementation (jsdom's
  `data-urls`) on every input tried: 2,687 corpus inputs and 24,957 fresh
  ones.
- `dataurlguard::check` also decodes the URL with executable models of
  CPython `urllib`, PHP's `data:` stream wrapper, axios, node-fetch and the
  Rust `data-url` crate (each equal to the real implementation on every one
  of those inputs) and reports every disagreement, plus the features on
  which Chromium leaves the standard.
- `dataurlguard::canonical` re-encodes a `data:` URL so that all of them read
  it alike: on 2,131 canonical forms of the corpus (and 13,115 of fresh
  inputs) all nine implementations below load the same type/subtype and the
  same bytes, and all but Bun the same charset. Parse with the browser's
  rules, store or forward the canonical form, and every parser downstream
  sees what you checked.

`no_std` + `alloc`, zero dependencies, `#![forbid(unsafe_code)]`, builds for
`wasm32-unknown-unknown`.

## What each implementation reads

Recorded results (`tests/data/oracle-record.json`); bold marks a difference
from browsers. "browsers (WHATWG)" is what `dataurlguard::parse` returns and
what jsdom and Node's `fetch` return.

<!-- examples:start -->
| data: URL | browsers (WHATWG) | Chromium | Python urllib | PHP | axios | node-fetch | Rust data-url | Bun |
|---|---|---|---|---|---|---|---|---|
| `data:text/html; base64,PGI+` | `<b>` text/html | `<b>` text/html | **`PGI+`** text/html | rejects | rejects | **`PGI+`** text/html | `<b>` text/html | **`PGI+`** text/html |
| `data:; base64,WA` | `X` text/plain | `X` text/plain | **`WA`** text/plain | rejects | rejects | **`WA`** text/plain | `X` text/plain | **`WA`** **(no type)** |
| `data:,X#X` | `X` text/plain | `X` text/plain | **`X#X`** text/plain | **`X#X`** **(no type)** | **`X#X`** **(no type)** | **`X#X`** text/plain | `X` text/plain | **`X#X`** **(no type)** |
| `data:,a+b` | `a+b` text/plain | `a+b` text/plain | `a+b` text/plain | **`a b`** **(no type)** | `a+b` **(no type)** | `a+b` text/plain | `a+b` text/plain | `a+b` **(no type)** |
| `data:/,AAA/../,BBB` | `BBB` text/plain | `BBB` text/plain | **`AAA/../,BBB`** **/** | **`AAA/../,BBB`** **/** | rejects | `BBB` **/** | **`AAA/../,BBB`** text/plain | **`AAA/../,BBB`** **application/octet-stream** |
| `data://text/html,x` | `x` text/plain | `x` **text/html** | `x` text/plain | `x` **text/html** | rejects | `x` **//text/html** | `x` text/plain | `x` **application/octet-stream** |
| `data:,a\tb` | `ab` text/plain | **`a\tb`** text/plain | **`a\tb`** text/plain | **`a\tb`** **(no type)** | **`a\tb`** **(no type)** | `ab` text/plain | `ab` text/plain | **`a\tb`** **(no type)** |
| `data:text/html;base64,PGI-` | rejects | rejects | rejects | rejects | **`<b>`** **text/html** | **`<b>`** **text/html** | rejects | **`<b>`** **text/html** |
<!-- examples:end -->

Over the whole corpus (2,687 inputs: the 72 of WPT `data-urls.json`, 217
hand-written edge cases and 2,398 grammar-generated ones):

<!-- matrix:start -->
| implementation | version | loads | browser loads, it rejects | it loads, browser rejects | other body bytes | other type/subtype | reads like the browser |
|---|---|---:|---:|---:|---:|---:|---:|
| **dataurlguard** (WHATWG) | 0.1.0 | 1925 | | | | | 2687 |
| python-urllib | CPython 3.13.18 | 1863 | 432 | 370 | 523 | 108 | 1299 |
| php-data-wrapper | PHP 8.3.6 | 637 | 1308 | 20 | 280 | 353 | 883 |
| axios | axios 1.22.0 | 592 | 1485 | 152 | 156 | 156 | 800 |
| node-fetch | node-fetch 3.3.2 (data-uri-to-buffer 4.0.1) | 2504 | 68 | 647 | 678 | 736 | 797 |
| rust-data-url | data-url 0.3.2 | 1891 | 62 | 28 | 68 | 0 | 2529 |
| node-fetch-undici | Node v22.23.5 undici 6.29.1 | 1857 | 68 | 0 | 0 | 0 | 2619 |
| bun-fetch | Bun 1.4.4 | 1978 | 325 | 378 | 921 | 995 | 620 |
| chromium-fetch | Chromium 158.0.8127.88 | 1961 | 84 | 120 | 153 | 160 | 2186 |
| jsdom-data-urls | data-urls 8.0.0 (whatwg-url 17.3.0) | 1925 | 0 | 0 | 0 | 0 | 2687 |
<!-- matrix:end -->

Notes on the table:

- **Node's fetch (undici)** and **jsdom** follow the standard. The 68 URLs
  undici (and node-fetch) reject carry credentials (`data://u:p@x/,x`), which
  the Fetch Standard's `Request` constructor rejects before the `data:` URL
  processor runs.
- **Chromium 158** differs on 513 inputs, every one of them with a tab or
  newline, a `/` right after `data:`, or a `charset` parameter that a plain
  `;`-split reads differently (`tests/quirks.rs`). `check` reports those
  three features as `chromium_quirks`. Canonical forms have none.
- **Bun 1.4.4** decodes 921 bodies differently (no fragment removal, no
  `; base64` trimming, URL-safe base64, no URL parsing) and replaces the
  charset with its own default (`data:text/html;charset=UTF-7,x` is
  `text/html;charset=utf-8` to Bun). It is recorded, not modelled.
- **Rust `data-url` 0.3.2** (81 million downloads) does not run the URL
  parser: it accepts `data://test:test/,X` (a WPT failure case it lists as a
  known failure), keeps `..` segments, and keeps a second
  `charset` when the names differ in case
  (`data:text/html;charset=utf-8;CHARSET=UTF-7,x` gives
  `text/html;charset=utf-8;charset=UTF-7`).

## Use

```text
dataurlguard 'data:text/html; base64,PGI+'          # report, exit 1 on a finding
dataurlguard --json < urls.txt                      # one JSON object per line
dataurlguard --fail-on high < urls.txt              # only fail on high severity
dataurlguard --canon 'data:text/html; base64,PGI+'  # data:text/html,%3Cb%3E
dataurlguard --base64 'data:,hi'                    # data:text/plain;charset=US-ASCII;base64,aGk=
dataurlguard --decode 'data:;base64,PGI+' > body    # the bytes a browser gets
```

```text
data:text/html; base64,PGI+
  browser: text/html "<b>" (3 bytes)
  [high] python-urllib decodes different body bytes: "PGI+"
  [high] node-fetch decodes different body bytes: "PGI+"
  [medium] php-data-wrapper rejects a URL browsers load
  [medium] axios rejects a URL browsers load
  canonical: data:text/html,%3Cb%3E
```

Severity: different body bytes, or a type difference involving an active
type (HTML, SVG, XML, JavaScript), is high; another type, a backend that
rejects what browsers load, and the Chromium tab/newline and charset quirks
are medium; a backend that reports no type, or loads what browsers reject,
is low. The Chromium `data:/`/`data://` quirk is high. Exit status: 0 when
nothing reaches `--fail-on` (default `medium`), 1 otherwise or when
`--canon`/`--decode` get a URL browsers do not load, 2 on a usage error.

Library:

```rust
use dataurlguard::{canonical, check, parse, Kind};

let d = parse("data:text/html; BASE64,PGI+").unwrap();
assert_eq!((d.mime_type.essence().as_str(), d.body.as_slice()), ("text/html", &b"<b>"[..]));

let r = check("data:,a+b");
assert!(r.findings.iter().any(|f| f.backend.name() == "php-data-wrapper" && f.kind == Kind::Body));

assert_eq!(canonical("data:,a+b").unwrap(), "data:text/plain;charset=US-ASCII,a%2Bb");
```

Other modules: `url` (the non-special URL parser and serializer), `mime`
(MIME type parser and serializer), `base64` (forgiving-base64 decode, RFC 4648
encode), `percent`, `models` (`Backend::decode` for each modelled parser).

### The canonical form

`data:` + `type/subtype` + `;charset=` + value (only when the charset is an
HTTP token) + either `;base64,` and padded RFC 4648 base64, or `,` and every
byte outside `A-Z a-z 0-9 - . _ ~` as `%XX`. `canonical` picks the percent
form for printable ASCII bodies and base64 otherwise; `canonicalize` takes
the encoding. Other parameters are dropped: the implementations disagree on
their order, quoting and duplicates. The percent form needs a UTF-8 body,
because axios decodes it with `decodeURIComponent`.

## How it is verified

`make verify` (no network, about 20 s):

- WPT: `data-urls.json` 72/72, `base64.json` 80/80, `mime-types.json` and
  `generated-mime-types.json` 958/958, and every case of `urltestdata.json`
  with a non-special scheme in the input, on all ten URL fields (229/229).
- The five models equal the recorded real implementations on all 2,687
  corpus inputs and all 2,131 canonical forms.
- All nine recorded implementations read every canonical form alike; every
  canonical form is a fixed point and has no finding.
- Every recorded Chromium divergence carries a quirk flag.
- forgiving-base64 equals a spec-literal reference on all 2,396,745 strings
  of length up to 7 over `A w + = SP FF - é`; `data:;base64,` bodies equal
  the reference and the `data-url` crate's streaming decoder on all 299,593
  bodies up to length 6; the `;base64` marker is decided as written in the
  Fetch Standard on 22,356 type strings; URL serialization is idempotent on
  100,000 random `data:` URLs; 100,000 random strings do not panic and their
  canonical forms are clean.
- The two tables above are recomputed from the record.

`make verify-full` (network once for `research/dataurlguard/setup.sh`) re-runs
the nine implementations on both corpora and requires the committed records
byte for byte, runs a fresh differential on 5,000 new inputs (models equal
the real backends, `parse` equals jsdom, canonical forms read alike
everywhere), and compares forgiving-base64 with Node's `atob()` on 299,593
strings. Runs with seeds 2 and 3 (4,994 and 19,963 inputs, 3,461 and 9,654
canonical forms) found 0 mismatches.

Implementations and versions: CPython 3.13.18 `urllib.request`, PHP 8.3.6
`fopen("data:...")`, axios 1.22.0 (Node http adapter), node-fetch 3.3.2 with
data-uri-to-buffer 4.0.1, Rust data-url 0.3.2, Node 22.23.5 `fetch` (undici
6.29.1), Bun 1.4.4 `fetch`, Chromium 158.0.8127.88 `fetch()` from
`about:blank`, jsdom data-urls 8.0.0 (whatwg-url 17.3.0). WPT files are from
web-platform-tests master 9886f6a3 (`tests/data/README.md`).

## Limits

- The models describe the versions above. Another version may parse
  differently; `make verify-full` reports that as drift.
- The Python model does not cover netlocs whose characters NFKC-normalise to
  `/?#@:` other than the 19 code points of Unicode 15.1 it lists, and the
  axios and node-fetch models assume Node's legacy base64 decoder for invalid
  input, with the buffer sizing of strings under 4,096 characters.
- Chromium is the only browser recorded. Firefox and Safari were not tested.
  Bun is recorded but not modelled.
- The input is a Rust `&str`; a JavaScript string with lone surrogates
  reaches browsers as U+FFFD, which is what a `&str` can hold.
