# Findings: where ten server stacks read the same `Cookie` header differently

Observed with Go 1.24.7 `net/http`, Python 3.13.18 `http.cookies.SimpleCookie`, Django
6.1.4, Werkzeug 3.1.9 (Flask), npm `cookie` 0.7.2 (Express through cookie-parser) and 2.0.2
on Node 22.23.5, Rack 3.2.9 on Ruby 3.3.6 (Rails, Sinatra), Tomcat 11.0.30 on Java 21
(Spring Boot), PHP 8.3.6 (`$_COOKIE`, through a real request to the built-in server) and the
Rust `cookie` crate 0.18.1 (`Cookie::split_parse`; actix-web, axum-extra and Rocket build on
it). Every reproducer is a line of
[research/cookieguard/findings/cases.txt](../../research/cookieguard/findings/cases.txt);
`make verify-full` runs the real parsers on all of them and checks that the models agree,
and `cookieguard desync -x '<header>'` prints the same tables from the models. Bytes are
written as escaped strings; `|` separates the cookies a stack exposes, in its order.

"Browser" is what the header means when a browser sent it (RFC 6265bis §5.8.3: cookies
joined with `"; "`, a cookie without a name sent as its bare value). Most of these headers
can be sent by a browser, because browsers store names and values that the server grammar
(§4.1.1) does not allow: spaces, quotes, commas, `$`, non-ASCII bytes. A cookie can be
planted by any page on a sibling subdomain or by script on the site, so these are inputs an
attacker can usually produce.

Several of these behaviours are long known. What is new here is the systematic part:
executable models of ten stacks that match the real parsers on 673,811 headers, and an audit
that flags every header on which any two of them disagree (see the README).

## Cookies that disappear

| # | header | what happens | stacks |
|---|---|---|---|
| F1 | `a=b; ; c=d` | Python stops at the empty piece: `a=b` only, `c` is hidden | everyone else: `a=b \| c=d` |
| F2 | `sid=1; a=x y` | Python drops **every** cookie (one value with a space makes the whole parse fail silently); Werkzeug and Tomcat drop `a` | Go, Django, Node, Rack, PHP, Rust keep `a=x y` |
| F2b | `sid=1; c=\xc3\xa9` (UTF-8 `é`) | Go and Python drop `c` | the others keep it |
| F6 | `a=\xff; sid=1` | the Rust crate takes `&str`, so a header that is not UTF-8 never reaches it: no cookies at all, `sid` included; Python drops everything; Tomcat replaces the byte with U+FFFD | Go drops `a`; the others keep the byte |
| F9 | `sid=1; path=/x; b=2` | Python takes `path` (and `domain`, `expires`, `max-age`, `secure`, `httponly`, `version`, `comment`, `samesite`, in any case) as an attribute of the cookie before it: `path` is hidden | everyone else sees `path=/x` |
| F12 | `a; sid=1` (a nameless cookie, as browsers send it) | Node and Rust drop it; Go, Werkzeug, Tomcat and PHP read it as the name `a` with an empty value, Rack as the name `a` with no value (`nil`), Django as the value `a` with an empty name; Python drops every cookie | browser: a cookie with no name and value `a` |

## Quoted values

| # | header | stacks |
|---|---|---|
| F10 | `a="\101\"q"` | Python, Django and Werkzeug unescape: `A"q`. Go and Tomcat drop the cookie. Node `cookie` 0.7 strips the outer quotes only. The others keep the bytes |

A browser keeps quotes as part of the value and splits only at `;`.

## Same name, different cookie

| # | header | stacks |
|---|---|---|
| F5 | `sid=from-longest-path; sid=from-shorter-path` | first wins: Go (`Request.Cookie`), Werkzeug (`MultiDict` lookup), Node 0.7 and 2, Rack, Tomcat (first match), PHP. Last wins: Python, Django, the Rust crate's `CookieJar` |

Browsers send the cookie with the longest path first (§5.8.3 step 4), so whether the
application gets the cookie set for `/` or one an attacker set for a longer path, or from a
sibling subdomain, depends on the stack. Two services behind one proxy can act on different
session ids from one request.

## Values that change on the way

| # | header | stacks |
|---|---|---|
| F7 | `a=x+y%41` | Rack: `x yA` (form decoding, `+` is a space). Node 0.7 and 2, PHP: `x+yA`. Go, Python, Django, Werkzeug, Tomcat, Rust: `x+y%41` |
| F8 | `a.b=1; a b=2; a[x]=3; __Host.x=4` | PHP renames `.` and space to `_` (`a_b=1` wins over `a b=2`, first wins), turns `a[x]` into an array, and renames `__Host.x` to `__Host_x` (the CVE-2022-31629 fix only blocks names that become `__Host-` or `__Secure-`). Python drops everything (the space). Go and Tomcat drop `a b` and `a[x]`; Werkzeug drops `a b` |
| F11 | `$Version=1; a=1, b=2` | Python splits at the comma (`a=1,` and `b=2`) and drops `$Version`; Werkzeug and Tomcat keep only `$Version=1`; the others keep `a=1, b=2` as one value |

## Numbers

On the model-check corpus (`tests/common/corpus.rs`, 87,381 headers built to hit these
corners), 85,564 headers are read differently by at least one stack, 59,544 of them headers a
browser can send, and Go and Python alone split 26,772. On the deep corpus of `make
verify-full` (586,430 headers) the numbers are 575,201, 393,161 and 174,007. Every one of them
has at least one audit finding. Conversely, 40,000 random browser-like headers without
findings (`tests/desync.rs`) are read identically by all ten stacks.

## Status upstream

These behaviours are reported here as observed in the pinned versions; this project has not
filed them upstream. Several are long-standing and documented or discussed by their projects
(Python's all-or-nothing `SimpleCookie.load`, PHP's name mangling, first-versus-last
resolution).
