# Kinds, reader rows and hostile variants

For each `proofkit check` kind: the calls in code that read that kind of value, the reader
row in proofkit's output that stands for each call, and variants worth running. Replace
`example.com` with the host the code allows and `127.0.0.1` with the target an attacker
wants, then keep the rows of the two readers your code uses (SKILL.md, step 2).

A call that is not in a table is **not listed**: proofkit says nothing about it. Name it in
the report as unverified and test it directly with the same variants.

## Contents

- [url](#url): SSRF allow-lists, link previews, webhooks, redirects
- [ip](#ip): IP deny-lists, "is this address internal"
- [domain](#domain): domain allow-lists, IDNA
- [query](#query): a proxy, cache or WAF in front of the application
- [cookie](#cookie): a gateway and a backend, CSRF and session checks
- [content-type](#content-type): charset and type checks on responses and uploads
- [json](#json): signed bodies, webhooks, amounts and IDs
- [base64, hex, percent](#base64-hex-percent): tokens, keys, signatures, encoded paths
- [int, float](#int-float): limits, amounts, ports
- [data-url, image, version](#data-url-image-version)
- [email](#email): sign-up checks, domain allow-lists, invitations

## url

| Call in code | Reader row |
|---|---|
| browsers following a link or a `Location`, `fetch`, Node `new URL()`, `URL.canParse()` | `WHATWG (browsers, fetch, Node)` |
| Go `url.Parse`, `http.Get`, `http.NewRequest` | `Go net/url` |
| Python `urllib.parse.urlsplit`, `urlparse` | `Python urllib.parse` |
| Python `urllib3.util.parse_url`, `urllib3.request` | `Python urllib3` |
| Python `requests.get/post/...`, `Session.request` | `Python requests connects to` |

Not listed: Node's legacy `url.parse()`, Java `URI`/`URL`, PHP `parse_url`, `httpx`,
`aiohttp`, regular expressions. `check url` takes absolute URLs only.

```console
$ proofkit check url \
    'http://127.0.0.1:80\@example.com/' \
    'http://example.com\@127.0.0.1/' \
    'http://127.0.0.1 @example.com/' \
    'https:/\127.0.0.1/' \
    'http:127.0.0.1/' \
    ' http://127.0.0.1/' \
    'http://ex%61mple.com/' \
    'http://example.com%00.127.0.0.1/' \
    'http://0177.0.0.1/' \
    'http://①②⑦.0.0.1/' \
    'http://127.0.0.1#@example.com/' \
    'http://127.0.0.1%2f@example.com/' \
    'http://example.com:80@127.0.0.1/' \
    'http://[::ffff:127.0.0.1]/' \
    | grep -E '^(OK|DIVERGENT|REJECTED) '
DIVERGENT  url  http://127.0.0.1:80\@example.com/
DIVERGENT  url  http://example.com\@127.0.0.1/
DIVERGENT  url  http://127.0.0.1 @example.com/
DIVERGENT  url  https:/\127.0.0.1/
DIVERGENT  url  http:127.0.0.1/
DIVERGENT  url   http://127.0.0.1/
DIVERGENT  url  http://ex%61mple.com/
DIVERGENT  url  http://example.com%00.127.0.0.1/
DIVERGENT  url  http://0177.0.0.1/
DIVERGENT  url  http://①②⑦.0.0.1/
OK  url  http://127.0.0.1#@example.com/
OK  url  http://127.0.0.1%2f@example.com/
OK  url  http://example.com:80@127.0.0.1/
OK  url  http://[::ffff:127.0.0.1]/
```

Then read the direction for your pair. A check in Go and a fetch in Python, for example:

```console
$ proofkit check url 'http://ex%61mple.com/' 'http://127.0.0.1:80\@example.com/' | grep -E '^(OK|DIVERGENT|REJECTED) |^    (Go net/url|Python requests) '
DIVERGENT  url  http://ex%61mple.com/
    Go net/url                       rejects (invalid URL escape)
    Python requests connects to      example.com port 80
DIVERGENT  url  http://127.0.0.1:80\@example.com/
    Go net/url                       rejects (net/url: invalid userinfo)
    Python requests connects to      127.0.0.1 port 80
```

Neither is a bypass of a Go allow-list that treats a parse error as a refusal. Both bypass a
Go deny-list that refuses only when the parse succeeds and the host is denied: `requests`
then fetches `example.com` in the first case and `127.0.0.1` in the second.

The `OK` lines still matter for logic: `http://[::ffff:127.0.0.1]/` is loopback to every
reader, so a deny-list that compares strings with `127.` misses it, and
`http://example.com:80@127.0.0.1/` defeats a check written as `startswith("http://example.com")`.

## ip

| Call in code | Reader row |
|---|---|
| Python `ipaddress.ip_address`, Go `netip.ParseAddr`, `net.ParseIP` | `Python ipaddress, Go netip (strict)` |
| browsers and Node reading the host of a URL | `WHATWG URL parser (browsers, Node)` |
| `getaddrinfo`, so `connect()`, curl, Python `socket`/`requests`, on glibc | `glibc getaddrinfo (connect, curl)` |
| the same in Alpine images | `musl getaddrinfo (Alpine)`, `musl getaddrinfo, 32-bit` |
| C `inet_aton`, `inet_addr` | `glibc inet_aton, inet_addr` |

```console
$ proofkit check ip 0177.0.0.1 2130706433 127.1 0x7f.1 127.000.000.001 0 '127.0.0.1 x' '①②⑦.0.0.1' 127.0.0.1. ::ffff:127.0.0.1 0.0.0.0 | grep -E '^(OK|DIVERGENT|REJECTED) |^    (high|medium|low) '
DIVERGENT  ip  0177.0.0.1
    high    ip/legacy-form
    low     ip/not-public
DIVERGENT  ip  2130706433
    high    ip/legacy-form
    low     ip/not-public
DIVERGENT  ip  127.1
    high    ip/legacy-form
    low     ip/not-public
DIVERGENT  ip  0x7f.1
    high    ip/legacy-form
    low     ip/not-public
DIVERGENT  ip  127.000.000.001
    high    ip/legacy-form
    low     ip/not-public
DIVERGENT  ip  0
    high    ip/legacy-form
    low     ip/not-public
DIVERGENT  ip  127.0.0.1 x
    high    ip/inet-aton-prefix
DIVERGENT  ip  ①②⑦.0.0.1
    high    ip/url-parser-address
DIVERGENT  ip  127.0.0.1.
    high    ip/url-parser-address
OK  ip  ::ffff:127.0.0.1
    low     ip/not-public
OK  ip  0.0.0.0
    low     ip/not-public
```

On a deny-list, a low `ip/not-public` note on an `OK` verdict is exactly what the list has
to refuse: every reader agrees the address is internal. A host name gets `OK` because every
reader asks DNS for it; what DNS answers is not a parser question (SKILL.md, step 4).

## domain

| Call in code | Reader row |
|---|---|
| browsers, WHATWG URL, Node `new URL()` | `browsers, WHATWG URL, Node new URL()` |
| older clients using UTS #46 transitional processing | `legacy UTS #46 transitional clients` |
| libidn2 (curl, wget), Python `idna.encode(..., uts46=True)` | `libidn2 (curl, wget), Python idna uts46=True` |
| Python `idna.encode()`, registries | `Python idna.encode(), registries` |
| Python `str.encode('idna')`, Java `IDN`, libidn 1.x | `Python str.encode('idna'), Java IDN, libidn 1.x` |

Use it for allow-lists of domains, cookie and CORS origins, e-mail domains, and for the
entries of the allow-list itself (`proofkit check domain --lines < allowed-domains.txt`).

```console
$ proofkit check domain 'faß.de' 'ς.example' 'ⓔxample.com' | grep -E '^(OK|DIVERGENT|REJECTED) |^    (high|medium) |^    [A-Za-z].*  (xn--|fass)'
DIVERGENT  domain  faß.de
    browsers, WHATWG URL, Node new URL()              xn--fa-hia.de
    legacy UTS #46 transitional clients               fass.de
    libidn2 (curl, wget), Python idna uts46=True      xn--fa-hia.de
    Python idna.encode(), registries                  xn--fa-hia.de
    Python str.encode('idna'), Java IDN, libidn 1.x   fass.de
    high    domain/different-ascii
DIVERGENT  domain  ς.example
    browsers, WHATWG URL, Node new URL()              xn--3xa.example
    legacy UTS #46 transitional clients               xn--4xa.example
    libidn2 (curl, wget), Python idna uts46=True      xn--3xa.example
    Python idna.encode(), registries                  xn--3xa.example
    Python str.encode('idna'), Java IDN, libidn 1.x   xn--4xa.example
    high    domain/different-ascii
OK  domain  ⓔxample.com
```

## query

| Call in code | Reader row |
|---|---|
| Go `r.URL.Query()`, `url.ParseQuery` | `Go net/url` |
| Python `urllib.parse.parse_qs`, `parse_qsl` | `Python parse_qs` |
| Node and browsers `URLSearchParams` | `Node URLSearchParams` |

Not listed: Express (`qs`), Django `QueryDict`, Werkzeug/Flask `request.args`, PHP
`$_GET`, Rails. These are often one side of the pair; test them directly.

```console
$ proofkit check query 'a=1;b=2&c' 'role=user&role=admin' 'role=user%26role%3Dadmin' | grep -E '^(OK|DIVERGENT|REJECTED) |^    (Go|Python|Node) |^    (high|medium) '
DIVERGENT  query  a=1;b=2&c
    Go net/url             c=  + error: invalid semicolon separator
    Python parse_qs        a=1;b=2
    Node URLSearchParams   a=1;b=2  c=
    high    query/semicolon-separator
    medium  query/blank-drop
OK  query  role=user&role=admin
    Go net/url             role=user  role=admin
    Python parse_qs        role=user  role=admin
    Node URLSearchParams   role=user  role=admin
OK  query  role=user%26role%3Dadmin
    Go net/url             role=user&role=admin
    Python parse_qs        role=user&role=admin
    Node URLSearchParams   role=user&role=admin
```

A repeated parameter is read the same by these three parsers; the split comes after, when
one side takes the first value (`get`) and the other the last or all of them (`getlist`,
an array). Read the accessor on both sides. The third value shows why decoding twice is a
second reader: one decode gives one `role`, a second decode in a later layer gives two.

## cookie

Reader rows are server stacks: `go` (`r.Cookie`), `python` (`http.cookies.SimpleCookie`),
`django`, `werkzeug` (Flask), `node-cookie-0.7` and `node-cookie-2` (npm `cookie`, used by
Express's `cookie-parser`), `rack`, `tomcat`, `php`, `rust-cookie`. A CDN or WAF in front is
usually not listed.

```console
$ proofkit check cookie 'session=abc; session=evil' 'sid="a;b"; x=1' 'a=1, b=2' '$Version=1; sid=x' 'sid=x;; csrf=y' 'SID=x; sid=y' | grep -E '^(OK|DIVERGENT|REJECTED) |^    (high|medium|low) '
DIVERGENT  cookie  session=abc; session=evil
    high    cookie/resolution
DIVERGENT  cookie  sid="a;b"; x=1
    high    cookie/hidden
    high    cookie/hidden
    high    cookie/value
    high    cookie/phantom
DIVERGENT  cookie  a=1, b=2
    high    cookie/value
    high    cookie/phantom
    high    cookie/hidden
DIVERGENT  cookie  $Version=1; sid=x
    high    cookie/hidden
DIVERGENT  cookie  sid=x;; csrf=y
    high    cookie/hidden
OK  cookie  SID=x; sid=y
```

Run one value without the `grep` to see which stacks read what.

## content-type

| Call in code | Reader row |
|---|---|
| the browser rendering a response | `Browsers (WHATWG MIME Sniffing)` |
| Go `mime.ParseMediaType` | `Go mime.ParseMediaType` |
| Python `email.message.Message` (`get_content_type`, `get_content_charset`) | `Python email.message` |

The pair is usually a backend that decides "this is safe text" from its reading of the
header and a browser that decodes with another charset or type.

```console
$ proofkit check content-type 'text/html;test;charset=gbk' 'text/html; charset="utf-8"; charset=gbk' 'image/png, text/html' 'text/html; charset=utf-8' | grep -E '^(OK|DIVERGENT|REJECTED) |^    (high|medium) '
DIVERGENT  content-type  text/html;test;charset=gbk
    high    content-type/charset-hidden
    medium  content-type/rejects-what-browser-accepts
DIVERGENT  content-type  text/html; charset="utf-8"; charset=gbk
    high    content-type/charset-hidden
    medium  content-type/rejects-what-browser-accepts
DIVERGENT  content-type  image/png, text/html
    high    content-type/essence-differs
    medium  content-type/browser-list
    medium  content-type/rejects-what-browser-accepts
OK  content-type  text/html; charset=utf-8
```

## json

`check json` reports differences between Go `encoding/json` (into `interface{}` or
`float64`), Python `json` and JavaScript `JSON.parse` as findings; it does not print a
per-reader table. Duplicate keys are not a finding there (all three keep the last); see
SKILL.md.

```console
$ proofkit check json '{"id": 9007199254740993}' '{"amount": 1e400}' '{"n": NaN}' '{"s": "\ud800"}' '{"x": -0}' | grep -E '^(OK|DIVERGENT|REJECTED) |^    (high|medium|low) '
DIVERGENT  json  {"id": 9007199254740993}
    high    json/unsafe-integer
DIVERGENT  json  {"amount": 1e400}
    medium  json/overflow
DIVERGENT  json  {"n": NaN}
    medium  json/nan-infinity-literal
DIVERGENT  json  {"s": "\ud800"}
    high    json/lone-surrogate
...
```

For signed documents, sign and verify the bytes that are then parsed, or sign the canonical
form (`proofkit canon json`, RFC 8785) and parse only that.

## base64, hex, percent

`check base64` runs 25 decoder calls (Python, Go, Node, browsers' `atob`, Java, Ruby, PHP,
Perl) and groups them by result. `hex` and `percent` report findings for Go, Python and
Node/JavaScript.

```console
$ proofkit check base64 'aGk=aGk=' 'aGj=' 'aG k=' 'aGk==' | grep -E '^(OK|DIVERGENT|REJECTED) |^    (high|medium) '
DIVERGENT  base64  aGk=aGk=
    high    base64/differential
DIVERGENT  base64  aGj=
    medium  base64/non-canonical
DIVERGENT  base64  aG k=
    medium  base64/non-canonical
DIVERGENT  base64  aGk==
    medium  base64/non-canonical
$ proofkit check hex 'dead beef' | grep -A3 'what it means'
  what it means  (hex/whitespace)
    Python's bytes.fromhex skips it, Go's hex.DecodeString rejects the string, and
    Node's Buffer.from(s, 'hex') stops at it and returns the bytes before it.
$ proofkit check percent 'a+b%ff' | grep -E '^    (high|medium) '
    high    percent/invalid-utf8
    high    percent/plus-char
```

`non-canonical` matters wherever the text is the identity (a cache key, a replay or
de-duplication check, a token compared as a string): two spellings decode to the same
bytes. Decode with `proofkit decode` semantics (canonical only) or compare the decoded bytes.

## int, float

```console
$ proofkit check int 010 0x10 1_000 ' 10' '１０' 99999999999999999999 | grep -E '^(OK|DIVERGENT|REJECTED) |^    (high|medium) '
DIVERGENT  int  010
    high    int/leading-zero-octal
DIVERGENT  int  0x10
    high    int/radix-prefix
DIVERGENT  int  1_000
    high    int/underscore
DIVERGENT  int   10
    medium  int/whitespace
DIVERGENT  int  １０
    medium  int/non-ascii-digit
DIVERGENT  int  99999999999999999999
    high    int/overflow
$ proofkit check float NaN 1e999 0x1p4 | grep -E '^(OK|DIVERGENT|REJECTED) |^    (high|medium) '
DIVERGENT  float  NaN
    medium  float/inf-nan
DIVERGENT  float  1e999
    medium  float/overflow
DIVERGENT  float  0x1p4
    medium  float/hex-float
```

Typical pair: a limit checked in one language (`int(x) <= 100` in Python) and the value used
in another (C `strtol`, a database cast, JavaScript `parseInt`).

## data-url, image, version

- `data-url`: a `data:` URL a backend inspects (type allow-list, size limit, content scan)
  and a browser or HTTP client loads. Readers: browsers (WHATWG Fetch), Python `urllib`, PHP,
  axios, node-fetch, Rust `data-url`.
- `image`: an admission controller or allow-list that checks an image reference, and the
  runtime that pulls it. Readers: distribution, containerd, go-containerregistry.
- `version`: a "fixed in version X" check in one ecosystem and an installer in another.
  Readers: SemVer (node-semver), PEP 440, Go modules.

```console
$ proofkit check data-url 'data:text/html; BASE64,PGI+' | grep -E '^(OK|DIVERGENT|REJECTED) |^    (Browsers|Python urllib) '
DIVERGENT  data-url  data:text/html; BASE64,PGI+
    Browsers (WHATWG Fetch)   text/html  "<b>"
    Python urllib             text/html  "PGI+"
$ proofkit check image MyRegistry/app:1.0 'app:1.0@sha256:0000000000000000000000000000000000000000000000000000000000000000' | grep -E '^(OK|DIVERGENT|REJECTED) |^    (high|medium) '
DIVERGENT  image  MyRegistry/app:1.0
    medium  image/uppercase-registry
DIVERGENT  image  app:1.0@sha256:0000000000000000000000000000000000000000000000000000000000000000
    medium  image/tag-and-digest
$ proofkit check version 1.2.3-1 | grep -E '^(OK|DIVERGENT|REJECTED) |^    (high|medium) '
DIVERGENT  version  1.2.3-1
    high    version/pep440-post-not-pre
```

## email

```console
$ proofkit check email 'alice@example.org)<bob@example.org>' 'collab%psres.net(@example.com' '"Fred Bloggs"@example.com' 'INFO@example.com' 'user@example.com' | grep -E '^(OK|DIVERGENT|REJECTED) |^    (high|medium) '
DIVERGENT  email  alice@example.org)<bob@example.org>
    medium  email/acceptance-diverges
    medium  email/comment
    medium  email/angle-bracket
DIVERGENT  email  collab%psres.net(@example.com
    high    email/percent-hack
    medium  email/acceptance-diverges
    medium  email/comment
DIVERGENT  email  "Fred Bloggs"@example.com
    medium  email/unstable-reparse
    medium  email/acceptance-diverges
DIVERGENT  email  INFO@example.com
    high    email/local-split
OK  email  user@example.com
```

Typical pair: a sign-up check, a domain allow-list ("only addresses at our company may
register") or a single sign-on rule in one library, and the mailer or identity provider
that acts on the address with another. The full report names the mailbox each of twelve
library calls reads: Python `email.utils` (before and after the fix of CVE-2023-27043) and
`email-validator`, Django, Go `net/mail`, validator.js, PHP `filter_var`, Jakarta Mail, Ruby
`URI::MailTo`, Chromium `<input type=email>`; and what RFC 5321, RFC 5322 and the HTML
Standard say. The first two strings are published cases (CVE-2023-27043, and PortSwigger's
"Splitting the email atom"). An address longer than 1,024 bytes is `NOT CHECKED`.

To store or compare addresses, pass on the form all twelve read alike. `proofkit canon
email` gives it (the domain in lowercase, the local part as written) and refuses, with the
reason, an address they part ways on:

```console
$ proofkit canon email 'User.Name+tag@Example.COM'
User.Name+tag@example.com
$ proofkit canon email INFO@example.com
proofkit: email: libraries read different mailboxes of the same domain in this address (email/local-split)
```
