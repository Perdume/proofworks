# proofkit

**Find input that different programs read differently.** One binary, no third-party code.

Two programs that read the same text do not always read the same thing:

- a browser sends `http://127.0.0.1:80\@example.com/` to `127.0.0.1`, while Python's `urllib` says the host is `example.com`;
- PHP and Node decode the base64 text `aGk=aGk=` to different bytes, and most other decoders reject it;
- `010` is ten for Go and Python and eight for C's `strtol`;
- `①②⑦.0.0.1` is not an IP address for Python or Go, and it is `127.0.0.1` for Node and for any browser that follows the URL Standard.

Each of these is how an allow-list, a signature check or a limit gets bypassed: one layer validates what it read, and the next layer acts on what *it* read. For a given value, proofkit shows **who reads what**, explains why it matters, and gives the one spelling every reader agrees on.

> 한국어 요약: 같은 입력을 프로그램마다 다르게 읽는 지점(URL, IP, 도메인, 쿠키, Content-Type, base64, 숫자, JSON, 쿼리 문자열, 컨테이너 이미지, 버전)을 찾아 주는 단일 바이너리입니다. 값 하나를 넣으면 어떤 파서가 무엇으로 읽는지, 왜 위험한지, 모두가 똑같이 읽는 표기는 무엇인지 알려 줍니다. 외부 의존성은 없습니다.

## See it

```console
$ proofkit check url 'http://127.0.0.1:80\@example.com/'
DIVERGENT  url  http://127.0.0.1:80\@example.com/
Parsers do not agree on where this URL points.

  who reads what
    WHATWG (browsers, fetch, Node)   127.0.0.1 port 80
    Go net/url                       rejects (net/url: invalid userinfo)
    Python urllib.parse              example.com port 80 (userinfo)
    Python urllib3                   127.0.0.1 port 80
    Python requests connects to      127.0.0.1 port 80

  findings
    high    url/host-mismatch
            python urllib sees host example.com, WHATWG (browser/fetch) connects to
            127.0.0.1
    medium  url/backend-rejects
            go net/url rejects it, WHATWG accepts it

  what it means  (url/host-mismatch)
    A service that validates a URL with one parser and fetches it with another ends up
    checking one host and connecting to a different one. This is the mechanism behind
    many SSRF and open-redirect bypasses: the allow-list check passes, the request goes
    elsewhere. Validate and fetch with the same parser, or accept only URLs that every
    parser reads the same way.

  more: proofkit explain <rule>
```

```console
$ proofkit check base64 'aGk=aGk='
DIVERGENT  base64  aGk=aGk=
Decoders accept this string and return 2 different byte strings.

  who reads what
    "hi"  (5 of 25)
        node, node-base64url, ruby, perl, perl-url
    hex 68691a1a  (1 of 25)
        php
    rejects  (19 of 25)
        python, python-validate, python-urlsafe, go-std, go-std-strict, go-rawstd,
        go-rawstd-strict, go-url, go-url-strict, go-rawurl, go-rawurl-strict, node-atob,
        whatwg, java, java-url, java-mime, ruby-strict, ruby-urlsafe, php-strict

  findings
    high    base64/differential
            5 of 25 decoders read "hi"; 1 of 25 decoders read hex 68691a1a
    low     base64/padding-in-middle
            '=' at offset 3 is followed by more data
    low     base64/non-zero-unused-bits
            unused bits set in the symbol at offset 6 (non-canonical, RFC 4648 §3.5)

  what it means  (base64/differential)
    Two components that both decode this string successfully hold different data
    afterwards. A signature, token or checksum verified by one decoder does not cover
    what the other one uses.

  more: proofkit explain <rule>
```

The same question for the address a host string leads to, and for the cookies a server hands to the application:

```console
$ proofkit check ip 0177.0.0.1
DIVERGENT  ip  0177.0.0.1
Readers do not take the same address from this host string.

  who reads what
    Python ipaddress, Go netip (strict)   not an IP address
    WHATWG URL parser (browsers, Node)    reads 127.0.0.1
    glibc getaddrinfo (connect, curl)     dials 127.0.0.1
    musl getaddrinfo (Alpine)             dials 127.0.0.1
    musl getaddrinfo, 32-bit              dials 127.0.0.1
    glibc inet_aton, inet_addr            reads 127.0.0.1

  findings
    high    ip/legacy-form
            the C library dials 127.0.0.1; strict parsers say this is not an IP address
    low     ip/not-public
            127.0.0.1 is loopback, not a public address

  what it means  (ip/legacy-form)
    Octal or hexadecimal parts, fewer than four parts, or leading zeros: 0177.0.0.1,
    0x7f.1, 2130706433 and 127.1 are all 127.0.0.1 for getaddrinfo, and so for
    connect(), curl and requests. Python's ipaddress, Go's net.ParseIP and Rust's IpAddr
    parser reject these spellings, so a filter built on them concludes "not an IP
    address, so a host name, so allowed" and the connection goes to the address anyway.
    Canonicalize or reject legacy forms before any allow-list decision.

  more: proofkit explain <rule>

$ proofkit check ip '①②⑦.0.0.1'
DIVERGENT  ip  ①②⑦.0.0.1
Readers do not take the same address from this host string.

  who reads what
    Python ipaddress, Go netip (strict)   not an IP address
    WHATWG URL parser (browsers, Node)    reads 127.0.0.1
    glibc getaddrinfo (connect, curl)     asks DNS for the name
    musl getaddrinfo (Alpine)             asks DNS for the name
    musl getaddrinfo, 32-bit              asks DNS for the name
    glibc inet_aton, inet_addr            rejects

  findings
    high    ip/url-parser-address
            a WHATWG URL parser reads 127.0.0.1; the C library asks DNS for the name

  what it means  (ip/url-parser-address)
    Before it looks for an address, a parser that follows the WHATWG URL Standard
    (browsers, Node) percent-decodes the host, applies IDNA mapping (fullwidth and
    circled digits become ASCII digits) and drops one trailing dot. 127.0.0.1.,
    ①②⑦.0.0.1 and %31%32%37.0.0.1 are all 127.0.0.1 there. Code that reads the raw
    string with a strict IP parser, or hands it to getaddrinfo, sees a host name. A
    filter on one side and a fetch on the other then disagree about where the request
    goes. Decide on the host the URL parser returns, not on the text it was given.

$ proofkit check cookie 'sid="a;b"; x=1'
DIVERGENT  cookie  sid="a;b"; x=1
Server stacks do not hand the same cookies to the application.

  who reads what
    sid="a | x=1  (4 of 10)
        node-cookie-0.7, node-cookie-2, tomcat, rust-cookie
    sid=a;b | x=1  (2 of 10)
        python, werkzeug
    x=1  (1 of 10)
        go
    =b" | sid="a | x=1  (1 of 10)
        django
    b" (no value) | sid="a | x=1  (1 of 10)
        rack
    b"= | sid="a | x=1  (1 of 10)
        php

  findings
    high    cookie/hidden
            sid: cookie hidden from the application (go)
    high    cookie/hidden
            cookie hidden from the application (go, python, werkzeug, node-cookie-0.7,
            node-cookie-2, rack, tomcat, php, rust-cookie)
    high    cookie/value
            sid: application sees another value (python, werkzeug)
    high    cookie/phantom
            b": application sees a cookie the header does not carry (rack, php)

  what it means  (cookie/hidden)
    One layer sees the cookie and another does not: a WAF that never sees the payload,
    or a CSRF or session check that never sees the token. A request usually crosses
    several parsers (CDN or WAF, proxy, framework, a second service), and they have to
    agree for a check in one of them to mean anything.

  more: proofkit explain <rule>
```

Structured data and plain numbers have the same problem:

```console
$ echo '{"id": 9007199254740993}' | proofkit check json
DIVERGENT  json  {"id": 9007199254740993}
Go, Python and JavaScript do not read the same value from this document.

  findings
    high    json/unsafe-integer
            An integer beyond the exact range of a 64-bit float

  what it means  (json/unsafe-integer)
    Python keeps every digit; JavaScript and Go (when decoding into float64 or
    interface{}) round to the nearest representable number. Identifiers and amounts
    above 2^53 change value between services.

$ proofkit check int 010
DIVERGENT  int  010
Go, Python, JavaScript and C do not read this the same way.

  findings
    high    int/leading-zero-octal
            A leading zero before other digits

  what it means  (int/leading-zero-octal)
    C's strtol with base 0 and other base-detecting parsers read "010" as octal 8; Go's
    Atoi and Python's int() read decimal 10. The same text is two different numbers.

$ proofkit check version 1.2.3-1
DIVERGENT  version  1.2.3-1
Package ecosystems do not agree on what this version string means.

  who reads what
    SemVer 2.0.0 (node-semver)                     valid
    PEP 440 (Python packaging)                     valid
    Go modules (x/mod/semver, with its v prefix)   valid

  findings
    high    version/pep440-post-not-pre
            A pre-release in SemVer, a post-release in PEP 440

  what it means  (version/pep440-post-not-pre)
    For a version like 1.2.3-1, SemVer sorts it before 1.2.3 and PEP 440 sorts it after.
    "Is this newer than the fixed version?" has opposite answers in the two ecosystems.
```

And when everybody agrees, it says so and exits 0:

```console
$ proofkit check url 'HTTPS://Example.COM:443/a'
OK  url  HTTPS://Example.COM:443/a
Browsers and the server-side parsers extract the same host and port.

  who reads what
    WHATWG (browsers, fetch, Node)   example.com port 443
    Go net/url                       Example.COM port 443
    Python urllib.parse              example.com port 443
    Python urllib3                   example.com port 443
    Python requests connects to      example.com port 443

  canonical form
    https://example.com/a
```

## Install

```sh
cargo install --git https://github.com/Perdume/proofworks proofkit
```

Rust 1.85 or newer. The build downloads nothing from crates.io: every dependency is a crate of this repository.

## What it checks

`proofkit check <kind> [VALUE...]`. `proofkit check --help` lists the readers behind each kind and an input to try.

| kind | the question | readers |
|---|---|---|
| `url` | which host and port does each parser extract? | WHATWG (browsers, `fetch`, Node), Go `net/url`, Python `urllib.parse`, urllib3, and where Python `requests` connects |
| `ip` | which address does a host string lead to? | Python `ipaddress` and Go `netip` (strict); the WHATWG URL host parser (browsers, Node); `getaddrinfo` and `inet_aton` of glibc and musl |
| `domain` | which ASCII domain does each IDNA standard produce? | UTS #46 (browsers), IDNA2008 (libidn2, curl, Python `idna`), IDNA2003 (Python's codec, Java) |
| `query` | which parameters does each parser see? | Go `net/url`, Python `parse_qs`, Node `URLSearchParams` |
| `cookie` | which cookies does each server stack hand to the application? | Go, Python, Django, Flask, Express, Rack, Tomcat, PHP, Rust `cookie` |
| `content-type` | which type and charset does each parser read? | browsers (WHATWG MIME Sniffing), Go `mime`, Python `email.message` |
| `data-url` | which type and body does each client decode? | browsers (WHATWG Fetch), Python `urllib`, PHP, axios, node-fetch, Rust `data-url` |
| `base64` | which bytes does each decoder return? | 25 decoder calls across Python, Go, Node, browsers, Java, Ruby, PHP and Perl |
| `hex` | which bytes does each decoder return? | Go `encoding/hex`, Python `bytes.fromhex`, Node `Buffer` |
| `percent` | what does each percent-decoder return? | Python `unquote`, JavaScript `decodeURIComponent`, Go `QueryUnescape` |
| `int` | which integer does each parser read? | Go `strconv`, Python `int()`, JavaScript `parseInt`/`Number`, C `strtol` |
| `float` | which number does each parser read? | Go `strconv.ParseFloat`, Python `float()`, JavaScript `Number`/`parseFloat`, C `strtod` |
| `json` | do parsers agree on the document's value? | Go `encoding/json`, Python `json`, JavaScript `JSON.parse` |
| `image` | how do container tools resolve the reference? | distribution, containerd, go-containerregistry |
| `version` | do package ecosystems agree on the version? | SemVer 2.0.0 (node-semver), PEP 440 (packaging), Go modules (a leading `v` is how Go writes versions, not a difference) |

A check ends in one of three verdicts:

| verdict | meaning | exit status |
|---|---|---|
| `OK` | every reader accepts the value and reads the same thing | 0 |
| `DIVERGENT` | readers disagree: different values, or some accept what others reject | 1 |
| `REJECTED` | not valid input of this kind; there is nothing to disagree about | 1 |

Every finding has a stable rule id, and `proofkit explain <rule>` describes it:

```console
$ proofkit explain query/semicolon-separator
query/semicolon-separator  (high)
A ';' in the query string

  Go's net/url rejects the pair or the whole query; Python's parse_qs and Node's
  URLSearchParams keep ';' as part of a value. A proxy, cache or WAF in front and the
  application behind it then see different parameters (web-cache poisoning and
  filter-bypass class).
```

## The one spelling everybody agrees on

`proofkit canon <form> [TEXT]` prints the canonical spelling of a value, so text can be compared, signed, cached or de-duplicated safely.

```console
$ proofkit canon json '{"b": 1.0, "a": [1e2, "é"]}'
{"a":[100,"é"],"b":1}

$ proofkit canon url 'HTTP://EXAMPLE.com:80/a/../b'
http://example.com/b

$ proofkit canon ip 2001:0DB8:0:0:0:0:0:1
2001:db8::1

$ proofkit canon image nginx
docker.io/library/nginx:latest
```

| form | rule |
|---|---|
| `json` | RFC 8785 JSON Canonicalization Scheme |
| `url` | WHATWG URL serialization, as a browser's `location.href` |
| `ip` | RFC 5952 text for IPv6; strict dotted-quad IPv4 |
| `cidr` | address/prefix with the address in canonical text |
| `image` | container image reference as distribution resolves it |

## Strict codecs, checksums and shell words

Encoding matches the reference implementation byte for byte. Decoding accepts only the canonical spelling, so two different texts never decode to the same bytes; when a decoder refuses, `check` shows how the lenient ones would have read it.

```console
$ proofkit encode base64url 'hello?'
aGVsbG8_

$ proofkit decode base64url aGVsbG8_
hello?

$ proofkit decode base64 aGk
proofkit: base64: cannot decode: missing '=' padding at offset 3 (`proofkit check base64` shows how each decoder reads it)

$ proofkit hash crc32 123456789
cbf43926

$ proofkit sh quote rm -rf 'my file; reboot'
rm -rf 'my file; reboot'

$ proofkit sh split "git commit -m 'it works'"
git
commit
-m
it works
```

- Codecs: `base64`, `base64-nopad`, `base64url`, `base64url-pad`, `base32`, `base32hex`, `hex`, `ascii85`, `base85`, `percent`, `qp`, `uu`, `punycode`.
- Checksums: `crc32`, `crc32c`, `adler32`, `crc64-xz`, `fnv1-32`, `fnv1a-32`, `fnv1-64`, `fnv1a-64`, `fnv1-128`, `fnv1a-128`. These catch accidental corruption; none of them resists a deliberate collision.
- `sh split` and `sh quote` read and write words exactly as a POSIX shell (and Python's `shlex`) does. Use them instead of string concatenation when a command line is built from parts you do not control.

## In scripts and CI

- **Input.** The value is the argument, or standard input when the argument is missing or `-`. One trailing newline of standard input is dropped (`--raw` keeps it). `--lines` treats every line as a separate value. A value may start with a dash (`-5`); put `--` before one that starts with two.
- **Exit status.** `0` every reader agrees, `1` readers disagree or the input is rejected, `2` usage or I/O error.
- **Threshold.** `--fail-on low|medium|high` (default `medium`). Low findings on an `OK` verdict are notes and do not fail a run unless you ask for `--fail-on low`.
- **Errors.** `proofkit: <message>` on standard error; a usage error adds `Try 'proofkit --help'.`
- **JSON.** `--json` prints one object per value, one per line. Every object has `ok` (whether that value passed); input failures are objects too, with `error`.

```console
$ proofkit check int --json 010
{"input":"010","ok":false,"kind":"int","verdict":"divergent","summary":"Go, Python, JavaScript and C do not read this the same way.","findings":[{"rule":"int/leading-zero-octal","severity":"high","message":"A leading zero before other digits","detail":"C's strtol with base 0 and other base-detecting parsers read \"010\" as octal 8; Go's Atoi and Python's int() read decimal 10. The same text is two different numbers."}],"readings":[],"canonical":null}
```

Keys of a check result: `input`, `ok`, `kind`, `verdict` (`consistent`, `divergent`, `rejected`), `summary`, `findings` (each with `rule`, `severity`, `message`, and `detail` when the rule is documented), `readings` (each with `reader`, `result`) and `canonical` (or `null`).

Hostile input is never echoed raw: control characters and direction overrides are shown as escapes.

## Why trust it

proofkit adds wording, not judgement. Every check is a thin adapter over an engine crate of this repository, and each engine is tested against the real programs it describes:

| kind | engine | compared with |
|---|---|---|
| `url` | [`urlguard`](../urlguard) | models of the WHATWG URL Standard, Go 1.24 `net/url`, CPython 3.13 `urllib.parse`, urllib3 2.8 and requests 2.34 |
| `ip` | [`ipresolve`](../ipresolve), [`ipcanon`](../ipcanon), [`urlguard`](../urlguard) | `getaddrinfo` and `inet_aton` of glibc 2.39 and musl 1.2 (64- and 32-bit); CPython `ipaddress` and Go `netip`; the URL parser of Node.js 22 |
| `domain` | [`idnaguard`](../idnaguard) | the official UTS #46 test file (IdnaTestV2, Unicode 18), plus IDNA2008 and IDNA2003 engines as libidn2, Python and Java apply them |
| `cookie` | [`cookieguard`](../cookieguard) | ten server stacks: Go 1.24, Python 3.13, Django 6.1, Werkzeug 3.1, npm `cookie` 0.7 and 2.0, Rack 3.2, Tomcat 11, PHP 8.3, Rust `cookie` 0.18 |
| `content-type` | [`mimeguard`](../mimeguard) | the web-platform-tests MIME suite, Go `mime.ParseMediaType` and Python `email.message` |
| `data-url` | [`dataurlguard`](../dataurlguard) | the WHATWG `data:` URL processor, CPython 3.13 `urllib`, PHP 8.3, axios 1.22, node-fetch 3.3 and the Rust `data-url` crate 0.3 |
| `base64` | [`b64strict`](../b64strict) | 25 decoder calls in CPython 3.13, Go 1.24, Node.js 22, OpenJDK 21, Ruby 3.3, PHP 8.3 and Perl 5.38, plus the WHATWG forgiving-base64 algorithm |
| `hex`, `percent`, `json`, `query` | [`hexguard`](../hexguard), [`pctguard`](../pctguard), [`jsonguard`](../jsonguard), [`qsguard`](../qsguard) | differential tests against Go, Python and Node |
| `int`, `float` | [`numguard`](../numguard), [`floatparse`](../floatparse) | differential tests against Go, Python, Node and C |
| `image` | [`imgref`](../imgref) | distribution, containerd and go-containerregistry |
| `version` | [`verdiff`](../verdiff) | node-semver, Python `packaging` and `golang.org/x/mod/semver` |

Each engine's README says how its corpus was produced and how to regenerate it.

proofkit's own gate (`make verify.proofkit`) adds four things:

1. on tens of thousands of generated inputs, every verdict equals the judgement of the engine behind it;
2. hostile bytes never panic a check, every report is printable and valid JSON, and every canonical form it offers is itself read consistently and is its own canonical form;
3. the one row proofkit derives itself, what a URL parser makes of a host string in `check ip`, is compared with a record of Node.js 22 on 4,000 host strings ([`tests/data/whatwg-host.tsv`](tests/data/whatwg-host.tsv), written by [`research/proofkit/whatwg-host.mjs`](../../research/proofkit/whatwg-host.mjs));
4. every console example in this README is run and compared byte for byte.

The whole build is `#![forbid(unsafe_code)]` and contains no third-party code.

### What it does not claim

- The engines describe the parser versions listed above. A newer release of a runtime can change behaviour.
- The URL parser row of `check ip` follows the URL Standard and UTS #46 as of December 2026. Node.js 22 is behind that text in two corners of `xn--` label handling; the row says so where it applies, and addresses are not affected.
- `url`, `ip`, `domain`, `query`, `cookie`, `content-type`, `data-url`, `base64` and `version` run a model of each reader and print what each one returns. `hex`, `percent`, `int`, `float`, `json` and `image` report behaviours measured for the listed parsers as findings; they do not print a per-reader table yet.
- `version` compares which ecosystems accept the string and flags the reinterpretations listed under `proofkit list rules`. It does not compare the full ordering of two versions across ecosystems.
- An `OK` verdict means the listed readers agree. It says nothing about a parser that is not listed.

## Roadmap

- `proofkit scan`: check the files of a repository (Dockerfile, `.env`, TOML, CSV, git config, Terraform) and report findings with line numbers.
- `proofkit mcp`: the same checks as a Model Context Protocol server, so a coding assistant can call them.
- A browser playground built from the same library.
