# corsguard

Find out why a cross-origin `fetch()` fails, and which response headers fix it,
from the request and the response headers alone, without opening a browser.

corsguard runs the Fetch standard's CORS protocol the way Chromium 158 runs it
and answers four questions:

1. does the request need a **preflight**, and what does the `OPTIONS` request
   carry (`Origin`, `Access-Control-Request-Method`, `Access-Control-Request-Headers`);
2. does the **preflight response** pass (CORS check, 2xx status, no redirect,
   `Access-Control-Allow-Methods` / `-Headers` parse and cover the request);
3. does every **redirect** and the **final response** pass the CORS check
   (with the `null` origin after a cross-origin redirect, credentials,
   Local Network Access);
4. which **response headers** JavaScript can read (`Access-Control-Expose-Headers`,
   the seven safelisted names, `*`).

A blocked request comes back with the failing step, Chromium's error name, the
exact console message Chromium prints, and every header of the failing response
that has to change. It is checked against Chromium itself: 3,441 committed cases
and 20,000 fresh random ones per `make verify-full` run agree on the requests
sent, the header values the server receives, the outcome, the readable headers
and the console message byte for byte. Applying the printed fixes makes the
request readable in Chromium (5,160 of 5,160 fixed cases).

Zero dependencies, `no_std` + `alloc`, builds for `wasm32-unknown-unknown`,
`#![forbid(unsafe_code)]`.

## Use

```console
$ corsguard --origin https://app.example --url https://api.example/v1 -X PUT \
    -H 'Content-Type: application/json' --credentials include \
    -P 'Access-Control-Allow-Origin: *' -P 'Access-Control-Allow-Methods: PUT' \
    -R 'Access-Control-Allow-Origin: https://app.example'
BLOCKED   PUT https://api.example/v1  from https://app.example
  failed at      preflight (hop 0): PreflightWildcardOriginNotAllowed
  chromium says  Access to fetch at 'https://api.example/v1' from origin 'https://app.example' has been blocked by CORS policy: Response to preflight request doesn't pass access control check: The value of the 'Access-Control-Allow-Origin' header in the response must not be the wildcard '*' when the request's credentials mode is 'include'.

  request        PUT, credentials include, cross-origin
  preflight      needed: method PUT (not GET, HEAD or POST); content-type (safelisted name, but this value is not allowed)
  sends          OPTIONS https://api.example/v1
                   Origin: https://app.example
                   Access-Control-Request-Method: PUT
                   Access-Control-Request-Headers: content-type
  steps
    FAIL [0] preflight: CORS check                PreflightWildcardOriginNotAllowed
  fix (preflight response)
    Access-Control-Allow-Origin: https://app.example `*` is refused when credentials are included: echo the exact origin
    Access-Control-Allow-Credentials: true           credentials mode is 'include': exactly `true`, lower case
    Vary: Origin                                     the value depends on the request's Origin; keeps caches from serving it to other origins
    Access-Control-Allow-Headers: content-type       every request header that is not CORS-safelisted, comma-separated
  notes
    - credentials 'include': cookies are sent only if the cookie's SameSite and third-party cookie rules allow it
```

Without any response option corsguard prints what the browser will send and what
the server must answer (`--requirements`):

```console
$ corsguard --origin https://app.example --url https://api.example/v1 -X PATCH -H 'X-Request-Id: 1'
REQUIRES  PATCH https://api.example/v1  from https://app.example

  request        PATCH, credentials same-origin, cross-origin
  preflight      needed: method PATCH (not GET, HEAD or POST); x-request-id (not a CORS-safelisted header)
  sends          OPTIONS https://api.example/v1
                   Origin: https://app.example
                   Access-Control-Request-Method: PATCH
                   Access-Control-Request-Headers: x-request-id
  fix (preflight response)
    (status) 204                                     any 2xx, without redirecting
    Access-Control-Allow-Origin: https://app.example the exact origin
    Access-Control-Allow-Methods: PATCH              case-sensitive
    Access-Control-Allow-Headers: x-request-id       every non-safelisted request header
    Access-Control-Max-Age: 600                      optional: cache the preflight (Chromium caps at 7200 s)
    Vary: Origin                                     when the value is echoed per origin
  fix (response)
    Access-Control-Allow-Origin: https://app.example the exact origin (or `*` without credentials)
    Vary: Origin                                     when the value is echoed per origin
```

`--read NAME` checks that the page can read a response header (exit 1 and an
`Access-Control-Expose-Headers` fix if not). `--page-space public --target-space
local` (or a private IP in `--url`) adds Chrome's Local Network Access check;
`--local-network granted` is the user's permission.

Redirect chains and several requests that share the preflight cache are
written as JSON scenarios (`--scenario FILE`, `-` for standard input; one object,
an array, or one object per line; `--session` shares the preflight cache across
them). `--json` prints one line per scenario in the shape every proofworks tool
uses ([CLI.md](../../CLI.md)): `input` (the URL, or `FILE#N`), `ok`, `findings`
(`corsguard/<error-name>` with the console message, `hop`, `stage` and `fix`;
`corsguard/header-not-exposed` for a `--read` header JavaScript cannot see;
`corsguard/invalid-request`, `corsguard/network-error`), then the verdict:
`verdict`, the requests sent (`network`), `steps`, `fixes`, `notes` and more.

```json
{"origin": "https://app.example", "url": "https://a.example/x", "method": "PUT",
 "headers": [["Content-Type", "application/json"]], "credentials": "include",
 "body": "text", "read": ["X-Total"],
 "hops": [
   {"preflight": {"status": 204, "headers": {"Access-Control-Allow-Origin": "https://app.example"}},
    "response": {"status": 307, "headers": [["Location", "https://b.example/y"]]}},
   {"response": {"status": 200, "headers": {"Access-Control-Allow-Origin": "null"}}}],
 "page_space": "public", "spaces": {"https://b.example": "local"}, "local_network": "granted"}
```

| key | meaning |
|---|---|
| `origin`, `url` | the page's origin (`null` for a sandboxed page) and the `fetch()` URL |
| `method`, `headers`, `credentials`, `body` | the `fetch()` init: headers as `[[name, value], ...]` or `{name: value}`; credentials `omit`, `same-origin` (default), `include`; body `none`, `text`, `urlencoded`, `formdata`, `arraybuffer`, `blob:TYPE` |
| `hops` | per request in the redirect chain, the `preflight` and `response` the server sends (`status`, `headers`); `preflight` / `response` at the top level are hop 0 |
| `read` | response headers the page wants to read |
| `page_space`, `spaces`, `local_network` | Local Network Access: the page's address space, the space of other origins (`public`, `local`, `loopback`; IP literals and `localhost` are classified like Chromium does), the permission (`prompt`, `granted`, `denied`) |

A hop the scenario does not answer ends the verdict as `PENDING` (what is
needed next). Exit status: 0 readable (and every `--read` header too),
requirements, or pending; 1 blocked, invalid request (`fetch()` throws), network
error, or a `--read` header hidden; 2 usage error.

As a library: `evaluate(&Scenario) -> Verdict`, `Session::fetch` for requests
that share the preflight cache, `requirements(&Scenario)` for what a server must
send. `Verdict::to_json` is the CLI's `--json` line; `Scenario::from_json` reads
the scenario format above.

## What Chromium does that the Fetch standard does not

Each of these is in the oracle corpus and shows in the verdict as a note.

| behaviour | Chromium 158 | Fetch standard (and Firefox) |
|---|---|---|
| `Access-Control-Allow-Headers: *` and `Authorization` | covered (`CorsNonWildcardRequestHeadersSupport` is off; Chromium only counts its use) | not covered; `Authorization` must be listed |
| a preflight cached from `Allow-Headers: *` | does **not** cover `Authorization`: the next request with it preflights again | (same as above) |
| CORS-safelisted request headers | also `DPR`, `Width`, `Viewport-Width`, `Device-Memory`, `RTT`, `Downlink`, `ECT`, `Save-Data` with valid values: no preflight | not safelisted: preflight |
| those client hints on a redirect | dropped (except `Save-Data`) when the next URL is not the page's origin (permissions policy `self`), so the next hop may need no preflight | kept |
| `User-Agent` set by the page | silently dropped (forbidden) | allowed since 2015; needs a preflight |
| preflight failing both the CORS check and the status | reports the `Access-Control-Allow-Origin` error | one network error, no order between the two |
| `Access-Control-Max-Age` | absent or unparsable: 5 s; negative: 0; capped at 7200 s | 5 s default; cap is the browser's (Firefox: 86400 s) |
| public page to a local or loopback address | Local Network Access: needs the user's permission; refused outright from a non-secure page | not part of Fetch |

Standard behaviour that surprises people, also modelled: methods other than
`DELETE`, `GET`, `HEAD`, `OPTIONS`, `POST`, `PUT` are sent as written (`patch`
stays lower case) and `Access-Control-Allow-Methods` compares case-sensitively;
`*` is a literal name in every `Allow-*`/`Expose-*` header when credentials are
included; after a redirect from one origin to another the request's origin is
`null`; `Authorization` is removed on a cross-origin redirect; a 301/302 POST or
303 becomes a GET without body headers; values of repeated request headers are
combined before the forbidden-header check, so `X-Method-Override: trace2` plus
`X-Method-Override: GET, track` drops the header entirely.

## How it is verified

`research/corsguard/oracle/` holds the oracle. `gen.py` writes the corpus
(3,441 cases: request headers and bodies 363, preflight responses 598, final
responses 370, redirects 399, opaque `null` origin 44, Local Network Access 31,
preflight cache 36, random chains 1,600). `run.mjs` serves each case from five
local raw-TCP servers on different ports (the page's origin, two cross-origin
targets, a page Chromium is told is public, and the same under a host name so it
is not a secure context) and runs it through Chromium 158.0.8127.88 (Chrome for
Testing, pinned in `scripts/oracle-pins.env`, driven by Playwright). It records every
request the servers saw (method, `Origin`, `Access-Control-Request-*`), the
values of the case's headers as received, the `fetch()` result with the readable
header names, and Chromium's console message.

- `make verify` (17 s): no_std / wasm32 build, unit and CLI tests, and
  `tests/oracle.rs`: corsguard equals the committed record on all 3,441 cases.
  `tests/fixes.rs`: a server that sends exactly what `requirements()` lists
  makes every valid cross-origin request of the corpus readable (3,062), and
  applying the printed fixes to every blocked case, round after round, ends
  readable (2,098 of 2,136; the other 38 are a non-secure public page reaching
  loopback, which no header fixes).
- `make verify-full` (about a minute): Chromium re-runs the corpus and must
  produce the committed record byte for byte; 20,000 fresh random cases
  (`SEED=2`) through Chromium must agree with corsguard; the 5,160 fixed end
  states of `tests/fixes.rs` are run through Chromium and must all be readable
  there. Runs with seeds 7 and 11 also agreed on all 20,000 cases each.
- `make oracle-drift.corsguard` (weekly CI) re-derives corpus and record in a
  scratch directory with the pinned Playwright and Chromium and compares bytes.

## Limits

- Chromium only. Firefox and Safari differ where the table above says so;
  corsguard names those places but does not model those browsers.
- Requests made by `fetch()` from a document. `XMLHttpRequest`, `<img
  crossorigin>`, service workers and `mode: 'no-cors'` are not modelled.
- Cookies: corsguard says when credentials are sent, not whether a given cookie
  is (SameSite, third-party cookie settings).
- The preflight cache is modelled per session without time passing: an entry
  with `Max-Age` of 1 s or more is fresh. Chromium also keys it by network
  isolation (top-level site), which a single page does not vary.
- When several request headers are missing from `Access-Control-Allow-Headers`,
  Chromium names one of them in its message; corsguard names the first in
  alphabetical order and lists all of them in `disallowed_headers`.
- Local Network Access follows Chrome's current rules (permission prompt);
  the older Private Network Access preflight headers are not modelled.
