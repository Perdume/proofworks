# cspguard

A Content Security Policy (CSP Level 3) engine that makes the decisions
Chromium makes: does this policy let the page load this script, run this
inline handler, `eval` this string, be framed by that site? Zero
dependencies, `no_std` + `alloc`, `#![forbid(unsafe_code)]`, builds for
`wasm32-unknown-unknown`.

Policies are easy to write and hard to read. Which directive applies to a
worker when there is no `worker-src`? Does `'unsafe-inline'` still count next
to a nonce? Does `https://cdn.example` still allow anything once
`'strict-dynamic'` is there? cspguard answers from the same rules Chromium
uses, and names the directive that decided and why:

```
$ cspguard check --page https://shop.example/ \
    -p "default-src 'self'; script-src 'nonce-r4nd0m' 'strict-dynamic' https://cdn.example" \
    script https://cdn.example/app.js
BLOCKED: script https://cdn.example/app.js
  policy 1 (header enforce) blocks: script-src (for script-src-elem): matches https://cdn.example, but 'strict-dynamic' turns host-sources, 'self' and * off here

$ cspguard check --page https://shop.example/ -p "script-src 'self'; style-src 'self'" \
    -r "default-src 'none'" worker /w.js
allowed: worker https://shop.example/w.js
  policy 1 (header enforce) allows: script-src (for worker-src): matches 'self'
  policy 2 (header report) reports: default-src (for worker-src): matches no source expression
```

## Checked against Chromium

`tests/data/cases.jsonl` holds 6,750 generated cases: a page URL, its
policies (headers, report-only headers, `<meta>`) and one thing to try.
`research/cspguard/oracle.js` ran every case in the headless shell of Chromium
158.0.8127.88 (no server: Playwright answers every request) and recorded
what the browser did in `tests/data/chromium.jsonl`. `make verify` requires,
on every case:

- the same `securitypolicyviolation` events (disposition, effective
  directive, policy), 5,279 in all;
- the same operative directive as Chromium's violation console message (the
  directive of the policy that decided, after fallback);
- the same outcome where the page can see it: the request was made (after
  `upgrade-insecure-requests`, to the same URL), the inline code ran or the
  style applied, `<base>` took effect, the frame rendered;
- the same parse warnings: every console warning Chromium printed about the
  policies and no other, generated from the engine's diagnostics in
  Chromium's wording.

| group | cases | what varies |
|---|---|---|
| match | 2,600 | source expressions (scheme, host wildcard, port, path, percent-encoding, case) against URLs, every fetch directive and its fallback chain |
| self | 400 | `'self'` from http/https pages on default and other ports, upgrades, ws/wss |
| inline | 900 | inline script/style, handlers, style attributes, `javascript:` URLs; nonces, hashes (base64 and base64url, with and without padding), `'unsafe-inline'`, `'unsafe-hashes'`, `'strict-dynamic'`, dangling-markup nonce guard |
| external | 400 | external scripts with nonce, `integrity`, `'strict-dynamic'`, parser-inserted or not |
| eval | 160 | `eval` and WebAssembly, `'unsafe-eval'`, `'wasm-unsafe-eval'`, Trusted Types |
| multi | 400 | several policies: comma-joined headers, header + `<meta>`, report-only |
| parse | 700 | policy text quirks: duplicates, invalid names and characters, `'none'` with others, paths with `?`/`#`, ports, IP literals, `<meta>`/report-only restrictions |
| upgrade | 120 | `upgrade-insecure-requests` (and where it does not apply) |
| misc | 390 | workers, WebSockets, `base-uri`, `form-action`, redirects (paths ignored after one), `frame-ancestors`, `about:` and `data:` frames and objects |
| extra | 200 | stylesheet nonces, nonce whitespace and case, attribute hashes, `blob:`/`data:` workers and scripts |
| steps | 400 | which URL each policy sees: report-only policies before `upgrade-insecure-requests`, `fetch()`/`sendBeacon()` before and after it, `XMLHttpRequest`/`EventSource`/WebSocket, `<object>`/`<embed>` documents (`object-src`, then `frame-src`), redirects |
| media | 80 | `<video>` loads, checked like `fetch()`: before and after `upgrade-insecure-requests`, redirects |

`make verify-full` (or `make oracle-drift.cspguard` at the root) regenerates
the cases and re-runs them in the pinned Chromium, and fails on any byte
difference. The URL parser the engine uses is checked against urlguard's
WHATWG parser on 52,331 URLs and 16,872 relative references.

Where Chromium and the CSP3 text differ, the engine follows Chromium and
[SPEC.md](SPEC.md) lists the difference.

## Command line

```
cspguard check --page URL [POLICIES] [OPTIONS] TYPE [TARGET...]
cspguard parse [POLICIES]
cspguard lint [--fail-on low|medium|high|never] [POLICIES]
cspguard hash [--alg sha256|sha384|sha512] [TEXT...]
```

POLICIES are `-p/--policy` (a `Content-Security-Policy` value),
`-r/--report-only` and `-m/--meta`, each repeatable; `parse` and `lint` also
read header lines from standard input. TYPE is a request (`script style img
font connect media object frame fencedframe worker manifest base form`, the
TARGET a URL relative to the page), inline code (`inline-script inline-style
script-attr style-attr javascript-url speculationrules`, the TARGET the
code), `eval`, `wasm`, `trusted-eval`, or `framed` (the TARGETs are the
ancestors). `--nonce`, `--integrity`, `--dynamic` (inserted by script) and
`--redirected` describe the element; `--document` says an `object` shows a
document (HTML, SVG, text), which is checked against `object-src` and then,
as a nested frame, `frame-src`. `connect` is `XMLHttpRequest`, `EventSource`
or WebSocket; `fetch` and `beacon` are `fetch()` and `sendBeacon()`, which
Chromium checks before and after `upgrade-insecure-requests`. `-h`, `-V`, usage errors and standard
input follow the repository's [command-line rules](../../CLI.md).

Exit status: 0 when every target is allowed, every policy parses without
dropping anything, or lint has nothing at the `--fail-on` level (default
`medium`: warnings); 1 when a target is blocked or not a URL, `parse` drops
a directive or source, or lint finds something at that level; 2 for a usage
error. Report-only violations never block, so they leave the exit status 0.

`--json` writes JSON Lines in the repository's shape: one line per target
(`check`), per policy (`parse`, `lint`) or per text (`hash`), each with
`input`, `ok` and `findings` (rule `cspguard/<reason>`; a violation of an
enforced policy is `high`, of a report-only policy `low`; lint warnings are
`medium`, notes `low`), then the command's own fields. `check` adds `type`,
`target`, `allowed`, `upgraded` and `policies`, one entry per check with
the 1-based `policy` number of the text output, the `effective` directive
type, the `directive` that decided, `upgraded` (the check was on the upgraded
URL, not the URL as written), `violation`, `reason` and `detail`.

```
$ cspguard lint -p "script-src 'self' 'unsafe-inline' 'nonce-abc'; img-src *;; imgsrc x"
policy 1: warning[unknown-directive]: unrecognized directive 'imgsrc'; ignored; did you mean 'img-src'?
policy 1: warning[unsafe-inline-ignored]: script-src: 'unsafe-inline' is ignored because a nonce or hash is present (keep it only as a fallback for CSP1 browsers)
policy 1: info[short-nonce]: nonce 'abc' is short; CSP asks for at least 128 random bits (22 base64 characters), new for every response
...
$ cspguard hash 'alert(1)'
'sha256-bhHHL3z2vDgxUt0W3dWQOrprscmda2Y5pLsLg4GF+pI='
```

## Library

```rust
use cspguard::{Destination, Inline, InlineKind, Page, Request, Url};

let page = Page::new(Url::parse("https://shop.example/").unwrap())
    .header("script-src 'nonce-r4nd0m' 'strict-dynamic'; style-src 'self'")
    .report_only("default-src 'self'");

let url = Url::parse("https://cdn.example/app.js").unwrap();
let mut req = Request::new(Destination::Script, &url);
req.parser_inserted = false; // inserted by an allowed script
let v = page.check_request(&req);
assert!(v.allowed);
for p in &v.policies {
    println!("{:?} {:?} {:?}", p.disposition, p.directive, p.reason);
}

let v = page.check_inline(&Inline::new(InlineKind::Style, "p { color: red }"));
assert!(!v.allowed);
```

- `policy::parse_header`, `parse_meta`: policies with Chromium's parse
  diagnostics.
- `Page::check_request`, `check_fetch` (`fetch()`, `sendBeacon()`),
  `check_object_document` (`<object>`/`<embed>` showing a document),
  `check_inline`, `check_eval`, `check_frame_ancestors`: the decision for
  each policy, the effective and operative directive, the reason (`Reason`),
  `upgrade-insecure-requests`, and which URL each decision is about (Chromium
  checks report-only policies before the upgrade, see [SPEC.md](SPEC.md)).
- `lint::lint`: findings with stable codes.
- `hash::source_expression`: `'sha256-...'` for inline content.

What is not modelled: the sandbox flags themselves, Trusted Types policies
(only whether `require-trusted-types-for 'script'` is in force), plugin types,
navigations of the top-level document (`navigate-to` is gone from Chromium),
and the network fetch itself (mixed content, CORS, SRI checks after the load).
