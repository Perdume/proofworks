# Host-extraction differences found by urlguard

Where the WHATWG URL parser (browsers, `fetch`, undici, headless Chrome)
and the backend parsers SSRF filters are built on (Go 1.24.7 `net/url`,
CPython 3.13.18 `urllib.parse`, urllib3 2.8.0 `parse_url`), or Python
requests 2.34.2, extract **different hosts from the same string**. Every row below is asserted by `tests/findings.rs` twice: against
urlguard's models and against the readings of the real libraries stored in
`tests/data/oracle-record.tsv` (which `make verify-full` re-records).

**Novelty and disclosure.** These are instances of a known class (URL
parser confusion; e.g. Orange Tsai, "A New Era of SSRF", 2017, and the
Claroty/Snyk URL-confusion study, 2022). CPython documents that
`urllib.parse` follows RFC 3986 rather than WHATWG. What is new here is the
measurement: exact, version-pinned models and a gate that finds every such
input instead of a list of tricks. The node 22 deviations (classes D and E
at the end) have not been checked against node's upstream or reported.

## How to check

```sh
make -C crates/urlguard verify        # models + recorded real parsers agree with every row below
make -C crates/urlguard verify-full   # re-run node 22, go1.24.7, CPython 3.13.18, urllib3, requests (byte-identical records)
cargo run --release -p urlguard --example findings_table -- \
  crates/urlguard/tests/data/oracle-record.tsv research/urlguard/payloads.txt   # all numbers and the full payload table
```

## How often

Host comparison is by value: IP addresses as numbers, names
case-insensitively, so `EXAMPLE.com` and `example.com` agree and
`2130706433` and `127.0.0.1` do not.

| inputs | count | WHATWG http(s) ok | Go host ≠ WHATWG | Python host ≠ WHATWG |
|---|---|---|---|---|
| SSRF payloads (`research/urlguard/payloads.txt`) | 156 | 106 | 48 | 56 |
| WPT absolute inputs | 632 | 161 | 30 | 36 |
| canonical URLs | 4,997 | 4,997 | 0 | 0 |
| one-edit near misses of those | 5,000 | 3,202 | 521 | 665 |
| random authority mutations | 20,000 | 1,613 | 810 | 1,221 |
| **all** | **30,785** | **10,079** | **1,409** | **1,978** |

One edit to a clean URL is enough: a fifth of the near misses that WHATWG
still accepts are read as a different host by Python. Every input where Go
disagrees, Python disagrees too. No input had the same host but a
different port.

## Filter × client

The same record, read as pairs: a filter that checks the host with one
parser, a client that fetches with WHATWG (`fetch`, a headless browser) or
with Python `requests`. For `requests` the client reading is where it
really connects: the host and port it passes to `getaddrinfo`, numeric
hosts read the way glibc reads them (`127.1` is 127.0.0.1). A cell counts
the recorded inputs both sides accept and read differently.

| filter ↓ / client → | WHATWG fetch | requests 2.34.2 |
|---|---|---|
| WHATWG | — | 74 host + 2 port of 8,197 |
| Go net/url | 1,409 host of 8,862 | 252 host + 2 port of 7,820 |
| Python urllib.parse | 1,978 host + 13 port of 9,983 | 471 host + 16 port of 8,467 |
| urllib3 parse_url | 1,513 host of 9,602 | 142 host + 2 port of 8,479 |

```sh
cargo run --release -p urlguard --example pair_matrix -- crates/urlguard/tests/data/oracle-record.tsv
```

What drives the `requests` column:

- **urllib.parse as the filter.** urllib3, which requests parses with, ends
  the authority at `\` like WHATWG, so F1 holds against requests as well;
  and requests' resolver turns the numeric spellings of F2 into addresses
  that `urllib.parse` reports as names.
- **urllib3 `parse_url` as the filter.** Nearly the same reading as the
  client. What remains: characters `requote_uri` percent-encodes in the
  host (names that then do not resolve), IPv6 zone IDs that are quoted
  again, and port 0, which requests replaces with the scheme's default
  port. `check` now rejects port 0 (U13) for this reason.
- **WHATWG as the filter.** UTS #46 (WHATWG) and IDNA 2008 after
  `str.lower()` (urllib3 with idna 3.20) give different A-labels for some
  labels, e.g. Greek final sigma, so the two sides look up different DNS
  names; and a few IPv4 spellings WHATWG accepts (an empty `0x` part, a
  trailing dot) are not numeric to glibc.
- requests refuses host labels longer than 63 octets before connecting
  (the `idna` codec check), which WHATWG and the other parsers accept;
  `check` rejects them (U16).

## The attack shape

A service validates a user-supplied URL with Go or Python (allowlist,
"not an internal address") and hands it to something WHATWG-based to fetch:
a Node service using `fetch`, a headless browser that renders previews,
screenshots or PDFs, a webhook relay. The validator and the fetcher read
different hosts. Both directions exist:

- **block bypass**: the validator sees an internal address and blocks, or
  sees a harmless string; the fetcher goes elsewhere (F2–F6);
- **allow into internal**: the validator sees an allowed host, the fetcher
  goes to 127.0.0.1 (F1, second row).

## F1 — backslash in the authority (Python)

WHATWG treats `\` as `/` in special URLs, so the authority ends there.
Python keeps it in `netloc` and splits userinfo at the last `@`. Go rejects
`\` in userinfo.

| input | WHATWG | Go | Python |
|---|---|---|---|
| `http://evil.com\@127.0.0.1/` | `evil.com` | error | `127.0.0.1` |
| `http://127.0.0.1:80\@evil.com/` | `127.0.0.1` | error | `evil.com` |
| `wss://evil.com\@127.0.0.1/` | `evil.com` | error | `127.0.0.1` |

The second row is the dangerous direction: a Python allowlist for
`evil.com` passes it, and the fetcher connects to 127.0.0.1:80.

## F2 — IPv4 addresses written other ways

WHATWG's IPv4 parser accepts decimal, octal, hex, 1–4 parts and a trailing
dot. Go and Python return the text; `ipaddress.ip_address` and
`net.ParseIP` reject it, so a filter falls back to treating it as a name.

| input | WHATWG | Go | Python |
|---|---|---|---|
| `http://2130706433/` | `127.0.0.1` | `2130706433` | `2130706433` |
| `http://0x7f.1/` | `127.0.0.1` | `0x7f.1` | `0x7f.1` |
| `http://0177.0.0.1/` | `127.0.0.1` | `0177.0.0.1` | `0177.0.0.1` |
| `http://127.1/` | `127.0.0.1` | `127.1` | `127.1` |
| `http://0/` | `0.0.0.0` | `0` | `0` |
| `http://127.0.0.1./` | `127.0.0.1` | `127.0.0.1.` | `127.0.0.1.` |
| `http://2852039166/` | `169.254.169.254` | `2852039166` | `2852039166` |
| `http://0251.0376.0251.0376/` | `169.254.169.254` | `0251.0376.0251.0376` | `0251.0376.0251.0376` |

## F3 — Unicode that IDNA folds to ASCII names and addresses

UTS #46 maps full-width letters, circled digits and the ideographic full
stop to ASCII before the IPv4 check, so they become `localhost` or an IP
address. Go and Python keep the Unicode text.

| input | WHATWG | Go | Python |
|---|---|---|---|
| `http://ｌｏｃａｌｈｏｓｔ/` | `localhost` | `ｌｏｃａｌｈｏｓｔ` | `ｌｏｃａｌｈｏｓｔ` |
| `http://ⓛⓞⓒⓐⓛⓗⓞⓢⓣ/` | `localhost` | `ⓛⓞⓒⓐⓛⓗⓞⓢⓣ` | `ⓛⓞⓒⓐⓛⓗⓞⓢⓣ` |
| `http://①②⑦.⓪.⓪.①/` | `127.0.0.1` | `①②⑦.⓪.⓪.①` | `①②⑦.⓪.⓪.①` |
| `http://127。0。0。1/` | `127.0.0.1` | `127。0。0。1` | `127。0。0。1` |
| `http://⑯⑨.②⑤④.⑯⑨.②⑤④/` | `169.254.169.254` | `⑯⑨.②⑤④.⑯⑨.②⑤④` | `⑯⑨.②⑤④.⑯⑨.②⑤④` |
| `http://０Ｘｃ０．０２５０．０１/` | `192.168.0.1` | `０Ｘｃ０．０２５０．０１` | `０ｘｃ０．０２５０．０１` |

## F4 — percent-encoded hosts

WHATWG percent-decodes the host before IDNA and the IPv4 check. Go rejects
`%XX` below 0x80 in a host and decodes the rest; Python leaves the text
alone (and does not lowercase anything after the first `%`, which it takes
for an IPv6 zone).

| input | WHATWG | Go | Python |
|---|---|---|---|
| `http://%6c%6f%63%61%6c%68%6f%73%74/` | `localhost` | error | `%6c%6f%63%61%6c%68%6f%73%74` |
| `http://127%2e0%2e0%2e1/` | `127.0.0.1` | error | `127%2e0%2e0%2e1` |
| `http://localhost%E3%80%82evil.com/` | `localhost.evil.com` | `localhost。evil.com` | `localhost%E3%80%82evil.com` |

The last row gives three parsers three different hosts.

## F5 — missing or extra slashes

For special schemes WHATWG skips any run of `/` and `\` after the scheme,
so it always finds a host. Go and Python see an empty authority or none at
all, and the host is in the path. A filter that only checks `hostname`
when it is present lets these through.

| input | WHATWG | Go | Python |
|---|---|---|---|
| `http:/127.0.0.1/` | `127.0.0.1` | (none) | (none) |
| `http:///127.0.0.1/` | `127.0.0.1` | (none) | (none) |
| `http:127.0.0.1` | `127.0.0.1` | (none) | (none) |
| `http:\\127.0.0.1\` | `127.0.0.1` | (none) | (none) |

## F6 — code points IDNA ignores

UTS #46 deletes soft hyphen, zero-width space and similar code points.
Go and Python keep them, so `example.com` on a blocklist does not match.

| input | WHATWG | Go | Python |
|---|---|---|---|
| `http://exa\u{200b}mple.com/` | `example.com` | `exa\u{200b}mple.com` | `exa\u{200b}mple.com` |
| `http://example.com\u{ad}/` | `example.com` | `example.com\u{ad}` | `example.com\u{ad}` |

## F7 — Python's `str.lower()` is not IDNA mapping

`.hostname` lowercases with full Unicode case mapping (including the
Final_Sigma rule), which differs from UTS #46.

| input | WHATWG | Go | Python |
|---|---|---|---|
| `http://İ.com/` | `xn--i-9bb.com` | `İ.com` | `i̇.com` |
| `http://ΑΣ.com/` | `xn--mxa0b.com` | `ΑΣ.com` | `ασ.com` |

## Node 22 versus the current URL Standard

node v22.23.5 is a WHATWG parser too, but an older one. urlguard follows
the standard text of December 2026 and the current WPT suite. All 126
differences on the record (132 on a fresh seed) fall into five classes, and
`tests/models.rs` fails on anything else:

| class | example | standard (urlguard) | node 22 | kind |
|---|---|---|---|---|
| A | `http://a.b.c.xn--pokxncvks` | `a.b.c.xn--pokxncvks` | error | 2026 domain-parser change: ASCII domains are only lowercased |
| B | `non-special:opaque  ?hi` | `non-special:opaque %20?hi` | `non-special:opaque  ?hi` | opaque path: a space before `?`/`#` becomes `%20` |
| C | `foo://host/^` | `foo://host/%5E` | `foo://host/^` | `^` joined the path percent-encode set |
| D | `foo://h/..` | `foo://h/` | `foo://h` | node: "/usr/.. → /" is not applied to non-special URLs |
| E | `file:///u:x/..` | `file:///` | `file:///u:x/` | node: a first segment that only *starts* with a drive letter is kept |

A and B–C matter for `check`: it rejects `xn--` labels that are not valid
IDNA, so a URL it accepts reads the same in old and new WHATWG parsers.
