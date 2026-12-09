# cookieguard

Cookies exactly as RFC 6265bis defines them, for servers: what a browser stores from a
`Set-Cookie` header and what it sends back, a `Cookie` header reader that inverts the
browser's serialization, `__Host-` and `__Secure-` prefix enforcement, and a detector for
`Cookie` headers that server stacks read differently.

The `Cookie` header has a grammar for servers (§4.1.1) but no parsing algorithm, and server
stacks read it in incompatible ways. The same header can hide a cookie from one stack
(Python's `http.cookies` stops at `a=b; ; c=d` and drops every cookie when one value holds a
space), swallow cookies into a quoted value (Python, Werkzeug), hand the application a
`__Host-` cookie the browser never checked (the Rust `cookie` crate trims Unicode white
space), or pick another cookie of the same name (first wins in Go, Express, Rack, PHP; last
in Python, Django). [FINDINGS.md](FINDINGS.md) has the reproducers, run against the real
parsers. When a request crosses a WAF, a proxy and an application, or two services, those
differences decide which cookie each layer acts on.

`cookieguard` gives the server one reading that is provably the browser's, and says when a
header is one that other stacks may read differently:

- **audit** a `Cookie` header: the cookies, whether a conforming browser could have sent it,
  and findings for everything another stack may read differently. A header without
  findings is read identically by all ten modeled stacks.
- **desync**: run ten models of real server parsers (Go, Python, Django, Werkzeug/Flask,
  Express's `cookie` 0.7 and `cookie` 2, Rack, Tomcat, PHP, the Rust `cookie` crate) on a
  header and show which cookies each one sees. Each model matches its real parser byte for
  byte on 673,811 headers.
- **check** a `Set-Cookie` header from a URL: the cookie a browser stores, or the exact
  section of RFC 6265bis under which it drops it (prefix rules, Secure from an insecure
  origin, domain mismatch, SameSite=None without Secure, ...).
- **lint** and **build** `Set-Cookie` headers in the server grammar, refusing prefixed
  cookies a browser would reject.

The library is `no_std` + `alloc`, has zero dependencies, `#![forbid(unsafe_code)]`, and
builds for `wasm32-unknown-unknown`.

## Use

```
cookieguard audit 'sid=abc; theme=dark'                 # pieces and findings; exit 1 on findings
cookieguard desync 'a=b; ; c=d'                         # what each of 10 stacks sees
cookieguard desync -x '__Host-sid=real; \xe2\x80\x80__Host-sid=evil'
cookieguard check https://example.com/app '__Host-sid=1; Secure; Path=/app'
cookieguard lint 'sid=1; Path=/; Secure; HttpOnly; SameSite=Lax'
```

With no header arguments each command reads one per line from standard input; `-x` reads
`\xHH` escapes. Exit status: 0 clean, 1 findings, 2 usage error.

```
$ cookieguard desync 'a=b; ; c=d'
header: a=b; ; c=d
  browser          a=b | c=d
  go               a=b | c=d
* python           a=b
  django           a=b | c=d
  ...
  difference: python on c: cookie hidden from the application

$ cookieguard check https://example.com/app/x '__Host-sid=1; Secure; Path=/app'
set-cookie: __Host-sid=1; Secure; Path=/app
  prefix: __Host- cookies need Path=/
  rejected (§5.7 step 21): a __Host- cookie requires Secure, Path=/ and no Domain attribute
```

Library:

```rust
use cookieguard::request;

let a = request::audit(header);                // pieces (name, value, origin) + findings
if !a.findings.is_empty() { /* log or reject: some stack may read this differently */ }
let sid = a.get_prefixed(b"__Host-sid");       // only a prefixed cookie the browser checked
let theme = a.get_unique(b"theme");            // Err(n) when the name occurs n > 1 times

let report = cookieguard::desync::analyze(header);   // every stack's view and differences
let mut jar = cookieguard::Jar::new();               // the RFC 6265bis storage model
let h = cookieguard::build::SetCookieBuilder::new("__Host-sid", "abc").secure().path("/").build()?;
```

## What is guaranteed, and how it is checked

| claim | how | size |
|---|---|---|
| the Set-Cookie and storage algorithms are RFC 6265bis | WPT cookie tests, extracted statically from the test files (no test code is run) | 885 of 886 pass; the other is a WPT bug that Chrome 158, Firefox 161 and Safari 27.2 also fail. On the same tests Chrome passes 865, Firefox 858, Safari 767 |
| | the §3.1 and §4.1.3 examples | all |
| | an independent literal reading of §5.6 and §5.1.1 in Python on Set-Cookie lines built around OWS, control characters, Max-Age and Expires boundaries and the length limits (`make verify-full`) | 660,708 lines, 0 differences |
| `audit` inverts what browsers send | cookie-strings of random jars (prefixed, nameless, quoted, Unicode values, several origins) read back exactly, and judged sendable by a browser | 434,475 headers from 200,000 jars |
| the prefix guarantee | every stored cookie whose name starts with `__Secure-` or `__Host-` (any case) has the flags they promise; every value `get_prefixed` returns comes from such a cookie | same jars |
| the models are the real parsers | each model reproduces its real parser's cookies, values, order and errors (per-4096-header digests in `tests/data`) | 87,381 headers, 0 mismatches; 586,430 more in `verify-full` |
| no findings ⇒ all stacks agree | every header that any model reads differently from the browser has an audit finding; random browser-like headers without findings are read identically | 87,381 + 40,000 headers (586,430 more in `verify-full`) |

The models cover the pinned versions listed in [SPEC.md](SPEC.md). For another version,
rebuild the oracles and run `make verify-full`.

## Scope

The Rust `cookie` crate already parses and builds cookies for servers, with signed and
private jars; cookieguard does not sign or encrypt. What it adds is the browser's exact
algorithms (storage model, prefix rules, retrieval and serialization), a `Cookie` reader
proven to be their inverse, and the cross-stack audit. It does not bundle a public suffix
list (`jar::Policy::is_public_suffix` takes one) and does not implement CHIPS
(`Partitioned`) or the draft `__Http-` prefixes.

## Gate

`make verify` (about 10 s once built): hygiene, wasm32 build, and the tests above.
`make verify-full`: the Set-Cookie reference comparison, then rebuild the ten real parsers,
re-run them on the corpus and require the recorded digests, run them on the FINDINGS
reproducers, and compare them with the models on the deep corpus (about 4 minutes, most of it
PHP). Oracle sources and scripts are in
[research/cookieguard/](../../research/cookieguard/).
