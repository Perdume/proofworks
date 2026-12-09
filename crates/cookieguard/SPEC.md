# cookieguard: what is implemented, and the server-side reading of RFC 6265bis

Reference: RFC 6265bis, draft-ietf-httpbis-rfc6265bis-22 (the version approved in December
2025). Section numbers below are from that draft.

## 1. Browser algorithms

| module | sections | notes |
|---|---|---|
| `date` | §5.1.1 | the cookie-date algorithm exactly: delimiters, the time / day / month / year order, two-digit years, validity including the length of the month |
| `set_cookie` | §5.6, §5.6.1 to §5.6.7 | CTL check (step 1), name-value-pair, WSP trimming, the 4096-octet and 1024-octet limits; unknown attributes and attribute values that fail to parse are kept in `skipped` with the reason |
| `jar` | §5.7, §5.8 | storage model steps 2 to 24 (domain matching, host-only, public suffixes through `Policy`, Secure from insecure origins, HttpOnly from non-HTTP APIs, SameSite and the "secure cookie shadowing" rule, prefixes, replacement, the 400-day age limit) and retrieval (§5.8.3: matching, ordering by path length then creation time, serialization) |
| `prefix` | §4.1.3, §5.4, §5.7 steps 20 to 22 | case-insensitive, as browsers apply them |
| `build`, `lint` | §4.1.1 | the server grammar for writing `Set-Cookie` |

Transport: a `Set-Cookie` field value cannot hold CR or LF in HTTP. The WPT tests that
assign such strings through `document.cookie` are run in the three ways browsers transport
them (rejected, replaced by SP, cut at the line break) and pass when one of them matches.

One WPT expectation is not followed. "Cookie with %x9 after Secure attribute" sets
`test9secure2=t; Secure<HTAB>;` from an `http://` page and expects the cookie to be stored.
§5.6 trims WSP (including HTAB) from attribute names, so the attribute is `Secure`, and §5.7
step 13 ignores a Secure cookie from an insecure origin. Chrome, Firefox and Safari all fail
that test too (`tests/wpt.rs` checks that they still do).

## 2. Reading the `Cookie` header on the server

The RFC gives servers a grammar (§4.2.1) and no algorithm. But what a conforming browser
sends is fully determined: each cookie of the retrieval becomes `name=value`, or `value` when
its name is empty, joined with `"; "` (§5.8.3 step 6). Because of §5.6 and §5.7:

- names and values hold no `;` and no CTL other than HTAB, and never start or end with SP or
  HTAB;
- a name holds no `=`;
- a nameless cookie's value never starts with `__Secure-` or `__Host-` (any case, step 22);
- name and value are at most 4096 octets together.

`request::audit` inverts that serialization. It splits at `;`, and for each piece decides
which cookies could have produced it (`Origin`):

- `Named`: only `name=value` (for example `__Host-sid=x`, which no nameless cookie can be);
- `Nameless`: only a nameless cookie (no `=`, or whitespace next to the `=`, which a named
  cookie never has);
- `Either`: both. The serialization is not injective: `Set-Cookie: =a=b` stores a nameless
  cookie with value `a=b`, sent as `a=b`, the same bytes as the cookie `a` with value `b`.
  The named reading is returned; `Piece::maybe_nameless` says when the other one exists;
- `Impossible`: no conforming browser sends the piece.

Structural findings (`Separator`, `EmptyPiece`, `Control`, `Impossible`) mean no browser sent
the header. The other findings mark pieces a browser can send but other stacks read
differently: `Nameless`, `Duplicate`, `PrefixCase`, `UnicodeSpace`, `Legacy` (`$` names),
`Quoted`, `Comma`, `Percent` (`%XX` and `+`), `NameSyntax` (not a token), `ValueSyntax`
(outside cookie-octet), `Attribute` (a name Python reserves), `Dot` (PHP renames it),
`ObjectKey` (`constructor`, `__proto__`, ...), `NotUtf8`.

The **prefix guarantee** follows: a piece whose name starts with `__Secure-` or `__Host-` can
only come from a named cookie with that name, and the browser stored that cookie only if it
met the prefix rules. `Audit::get_prefixed` adds the conditions a server needs to rely on
it: the exact spelling (a server cannot tell `__HOST-sid` from a look-alike), and exactly one
cookie of that name.

## 3. Server stacks

`models` contains one model per stack, each a port of the real parsing code to bytes:

| id | real parser | pinned |
|---|---|---|
| `go` | `net/http` `readCookies` (`Request.Cookies`) | Go 1.24.7 |
| `python` | `http.cookies.SimpleCookie.load` (regex emulated with its backtracking) | CPython 3.13.18 |
| `django` | `django.http.cookie.parse_cookie` | Django 6.1.4 |
| `werkzeug` | `werkzeug.sansio.http.parse_cookie` (Flask) | Werkzeug 3.1.9 |
| `node-cookie-0.7` | npm `cookie` `parse` (Express through cookie-parser) | 0.7.2, Node 22.23.5 |
| `node-cookie-2` | npm `cookie` `parseCookie` | 2.0.2, Node 22.23.5 |
| `rack` | `Rack::Utils.parse_cookies_header` (Rails, Sinatra) | Rack 3.2.9, Ruby 3.3.6 |
| `tomcat` | `Rfc6265CookieProcessor` and `Request.convertCookies` (Spring Boot) | Tomcat 11.0.30, Java 21 |
| `php` | `$_COOKIE` through a real request (`php -S`), flattened | PHP 8.3.6 |
| `rust-cookie` | `cookie::Cookie::split_parse`, successful items (actix-web, axum-extra, Rocket) | cookie 0.18.1 |

Text-based stacks are mapped back to bytes the way they decoded the header: Python, Node and
PHP read it as Latin-1 (a code point up to U+00FF is one byte; code points above, which only
decoding steps produce, are written in UTF-8); Tomcat decodes values as UTF-8.

`Model::get` is what `cookies[name]` returns: the last value for Python, Django and the Rust
crate's `CookieJar`, the first for the others. `desync::analyze` compares, for every name,
what each stack returns with the audit's reading, and reports `Hidden`, `Phantom`, `Value`,
`Resolution` (a later cookie of a repeated name) or `Rejected` (the whole header).

## 4. How the claims are established

- **Models = real parsers.** The harnesses in `research/cookieguard/oracles/` run each real
  parser on every header of `tests/common/corpus.rs` (every header of up to 4 bytes over
  ``a=; "\t,$%``, 60,000 random token sequences with Unicode spaces, prefixes, quotes,
  escapes, dates and non-ASCII bytes, and 20,000 near-valid headers): 87,381 headers. The
  FNV-1a digests of the results, per 4096 headers, are in `tests/data/oracle-record.tsv`;
  `tests/models.rs` requires the models to produce the same digests. `make verify-full`
  re-runs the real parsers (to catch drift) and compares them with the models on 586,430 more
  headers from another seed.
- **Soundness of the audit.** For every corpus header, if any model's view differs from the
  audit's reading, the audit has a finding (`tests/desync.rs`). This is checked on the
  standard and the deep corpus, and the converse on 40,000 random browser-like headers: no
  finding, so all ten stacks read the same cookies. The finding classes were added until no
  difference was left unflagged.
- **Inverse.** `tests/inverse.rs` builds 200,000 random jars from `Set-Cookie` lines (named,
  nameless and `=value` cookies; prefixed names in several cases; values with `=`, quotes,
  spaces, Unicode spaces and prefixes; Secure, Path, Domain, Max-Age, SameSite; secure and
  insecure origins, sibling hosts; HTTP and script APIs) and reads every cookie-string back.

## 5. Not covered

CHIPS (`Partitioned`) and the `__Http-` / `__Host-Http-` prefixes of
draft-ietf-httpbis-layered-cookies are not implemented (the builder can emit `Partitioned`).
No public suffix list is bundled. The models cover the cookie parsers, not what each
framework does before calling them (for example, Rust frameworks obtain the `&str` from the
header in their own way).
