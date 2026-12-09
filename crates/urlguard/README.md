# urlguard

A WHATWG URL parser with zero dependencies, and a detector for URLs whose
host is read one way by the WHATWG parser (browsers, `fetch`, undici,
headless Chrome) and another way by the backend parsers SSRF filters are
built on (Go `net/url`, Python `urllib.parse`, urllib3 `parse_url`), or by
the place Python `requests` actually connects to.

A filter that checks `urlsplit(url).hostname` and a client that connects to
`new URL(url).hostname` are checking and fetching two different things:

```
$ urlguard diff 'http://127.0.0.1:80\@evil.com/' 'http://2130706433/'
http://127.0.0.1:80\@evil.com/  DIVERGENT
  whatwg (browser/fetch)  127.0.0.1 port 80
  go net/url              error: net/url: invalid userinfo
  python urllib           evil.com port 80 (userinfo)
  - go net/url rejects it, WHATWG accepts it
  ! HOST MISMATCH: python urllib sees host evil.com, WHATWG (browser/fetch) connects to 127.0.0.1
http://2130706433/  DIVERGENT
  whatwg (browser/fetch)  127.0.0.1 port 80
  go net/url              2130706433 port 80
  python urllib           2130706433 port 80
  ! HOST MISMATCH: go net/url sees host 2130706433, WHATWG (browser/fetch) connects to 127.0.0.1
  ! HOST MISMATCH: python urllib sees host 2130706433, WHATWG (browser/fetch) connects to 127.0.0.1
```

On 10,079 recorded http(s) URLs that WHATWG accepts, Go sees a different
host on 1,409 and Python on 1,978. [FINDINGS.md](FINDINGS.md) has the seven
mechanisms and 28 reproducers, each checked against the real libraries, and
the filter × client matrix (a filter on one parser, a fetch with WHATWG or
`requests`).

- WHATWG URL Standard parser: **979/979** WPT `urltestdata` entries (every
  component), **2,762/2,762** WPT IDNA tests, **6,394/6,394** UTS #46
  `IdnaTestV2` cases. Unicode 18.0.0 tables (IDNA mapping, NFC, Bidi,
  joining types) generated into the crate.
- Bit-exact models of Go 1.24.7 `net/url`, CPython 3.13.18
  `urllib.parse` and urllib3 2.8.0 `parse_url` host extraction (urllib3
  including its IDNA 2008 encoding by idna 3.20), and of the host and port
  requests 2.34.2 hands to `getaddrinfo`: identical to the real libraries
  on all 30,785 recorded inputs, plus 18,475 IDNA-focused inputs for
  urllib3/requests (and on fresh random ones in `make verify-full`).
- `check()`: reject-if-ambiguous. Accepts a URL only if all five readings
  agree on host and port; 76.9 million enumerated URLs and 5 million
  random ones without a disagreement.
- `no_std` + `alloc`, zero dependencies, `#![forbid(unsafe_code)]`, builds
  for `wasm32-unknown-unknown`.

## Use

As a filter in front of any parser: accept only URLs with one reading.

```rust
match urlguard::check(user_url, urlguard::HTTP_SCHEMES) {
    Ok(c) => fetch_if_allowed(&c.url.href(), &c.host, c.port), // every parser agrees
    Err(rule) => reject(rule.code()),                           // "U07 userinfo", ...
}
```

To see who reads what:

```rust
let a = urlguard::analyze("http://evil.com\\@127.0.0.1/");
for f in a.findings() {
    println!("{f}"); // HOST MISMATCH: python urllib sees host 127.0.0.1, WHATWG ... evil.com
}
```

As a WHATWG parser:

```rust
let u = urlguard::Url::parse("https://ＥＸＡＭＰＬＥ。com:443/a/../b?q#f")?;
assert_eq!(u.href(), "https://example.com/b?q#f");
let r = urlguard::Url::parse_with_base("../x", "http://h/a/b")?; // http://h/x
```

`Url` has the getters of the JavaScript `URL` object (`href`, `protocol`,
`username`, `password`, `host_str`, `hostname`, `port_str`, `pathname`,
`search`, `hash`, `origin`) plus typed ones (`host()`, `port()`,
`port_or_default()`). `urlguard::idna::to_ascii` is UTS #46 ToASCII with the
URL Standard's options. The models are public too:
`urlguard::models::go::parse`, `urlguard::models::python::urlsplit`,
`urlguard::models::urllib3::parse_url`,
`urlguard::models::requests::destination`.

CLI (feature `std`, on by default):

```
urlguard diff  [--json] [URL...]                         # exit 1 if any URL is DIVERGENT
urlguard check [--json] [--schemes http,https] [URL...]  # exit 1 if any URL is rejected
urlguard parse [--json] [--base URL] [URL...]            # WHATWG components
```

URLs come from the arguments or, one per line, from standard input.

### What `check` accepts

Printable ASCII only, RFC 3986 characters only, no `\`, every `%` starts a
`%XX`; `scheme://` with an allowed scheme; no userinfo; the host is a
canonical RFC 5952 IPv6 literal, a canonical dotted quad, or a name of
non-empty `A-Z a-z 0-9 - _` labels whose last label is not a number; an
`xn--` label must be valid IDNA; labels are at most 63 octets; the port, if
written, is 1 to 65535 in 1 to 5 digits without a leading zero (requests
turns port 0 into the default port). Rules `U01`..`U16` in
[`src/check.rs`](src/check.rs). requests only fetches http and https; for
`ws`, `wss` and `ftp` the guarantee covers the other four readings.

## How it is verified

`make verify` (about 25 s cold on 4 vCPU, no network):

| gate | what |
|---|---|
| conformance | WPT `urltestdata.json` + `urltestdata-javascript-only.json` (979 entries, all eleven components), WPT `IdnaTestV2.json` + `toascii.json` through the URL parser (2,762), Unicode `IdnaTestV2.txt` ToASCII with the URL Standard's options (6,394) |
| models | the Go, Python, urllib3 and requests models give byte-identical hosts and ports to the recorded real libraries on 30,785 inputs: every absolute WPT input, 156 SSRF payloads, 20,000 random authority mutations, 4,997 canonical URLs and 5,000 one-edit near misses; urllib3 + idna and requests also on 18,475 IDNA inputs (every WPT and Unicode IDNA test string as a host, 12,000 random hosts aimed at each IDNA 2008 rule); the numeric-host model (glibc `inet_aton`/`inet_pton`) agrees with the real `getaddrinfo(AI_NUMERICHOST)` on all 13,531 recorded requests destinations |
| node | every difference between urlguard and node 22's `URL` falls into one of five documented classes (three standard changes newer than node 22, two node deviations); anything else fails |
| soundness | `check` never accepts a URL the parsers disagree on: every authority of up to 5 characters over 17 symbols (4.5 million URLs), 300,000 random URLs, and the 6,716 accepted recorded inputs against the *real* node, Go, Python, urllib3 and requests readings |
| findings | the 28 FINDINGS.md reproducers, in the models and in the recorded real parsers |
| robustness | 1,000,000 hostile inputs without a panic, `href` re-parses to itself, 64 KiB inputs (Punycode, NFC, dot segments, IPv6) under 0.5 s |

`make verify-full` adds: regenerate the Unicode tables, the IDNA 2008
tables, the conformance corpora and the differential inputs from the pinned
sources and compare byte for byte; re-run node, Go, Python, urllib3 and
requests over both records (drift check); 20,000 fresh random URLs and
20,000 fresh IDNA hosts through the real libraries; and every authority of
up to 6 characters (76.9 million URLs).

The pinned oracles are node v22.23.5 (ICU 78.3), go1.24.7, CPython
3.13.18, urllib3 2.8.0, requests 2.34.2 and idna 3.20 (glibc 2.39 for the
numeric-host check). The requests oracle replaces `socket.getaddrinfo` with
a stub that records its arguments and raises, so nothing is sent. A
different release can parse differently; the models say which version they
reproduce, and `make verify-full` fails if the installed libraries drift
from the record.

## Limits

- Parsing only: no setters (`url.pathname = ...`), no
  `URLSearchParams`, UTF-8 query encoding only (the standard's legacy
  encodings for `<form>` submission are out of scope).
- The URL Standard keeps changing. This crate follows the text of
  December 2026, including the 2026 "domain parser" rule that ASCII
  domains are only lowercased. Older WHATWG parsers (node 22, older
  browsers) still run UTS #46 on `xn--` labels; `check` rejects such
  labels unless they are valid IDNA, so it is safe across both.
- About 1 µs per URL (node's ada: about 0.5 µs on the same canonical URLs).
  Punycode and NFC are O(n log n), so long hostile inputs stay cheap.
- Filter readings are compared as text: whether `2130706433` reaches
  127.0.0.1 also depends on the resolver your filter calls (glibc's
  `getaddrinfo` accepts it, Go's pure resolver does not). The requests
  reading is a client's, so its numeric hosts are read the way glibc's
  `getaddrinfo` reads them (`key_of_resolved`); names are not resolved.

## Layout

```
src/url.rs        basic URL parser and serializer (state machine)
src/host.rs       host parser, IPv4/IPv6, domain parser
src/idna.rs       UTS #46 ToASCII, ContextJ, Bidi rule
src/punycode.rs   RFC 3492, O(n log n)
src/unicode.rs    table lookups, NFC
src/tables.rs     generated: Unicode 18.0.0 (research/urlguard/gen_tables.py)
src/models/       Go net/url, Python urllib.parse, urllib3 (+ idna 3.20) and requests
                  models (+ generated CPython and IDNA 2008 tables)
src/confusion.rs  analyze(): readings, findings, verdict
src/check.rs      check(): the reject-if-ambiguous subset
tests/data/       WPT and Unicode derived corpora, the oracle records
```

Generators, oracle runners and payloads live in
[`research/urlguard/`](../../research/urlguard/).
