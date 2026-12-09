# httpcache

What an HTTP cache does with a response, from the request and response headers
alone, rule by rule as [RFC 9111](https://www.rfc-editor.org/rfc/rfc9111)
defines it, for a **shared** cache (CDN, reverse proxy) and a **private** cache
(browser) side by side:

1. may it be **stored** (§3: method, final and understood status, `no-store`,
   `private`, `must-understand`, `Authorization` in a shared cache, explicit
   freshness or a heuristically cacheable status);
2. its **freshness lifetime** (§4.2.1: `s-maxage` > `max-age` > `Expires` −
   `Date`, else 10 % of `Date` − `Last-Modified`, §4.2.2) and its **age**
   (§4.2.3: `Age`, `Date`, request and response times, resident time);
3. for a later request: **reuse** it, serve it **stale** (`max-stale`,
   `stale-while-revalidate`), **revalidate** it first (and the
   `If-None-Match` / `If-Modified-Since` to send), **forward** the request
   (`Vary` mismatch, `Vary: *`) or **write it through** (a method that is not
   safe), with the request directives `no-cache`, `max-age`, `min-fresh`,
   `max-stale`, `only-if-cached` and `Pragma: no-cache` (§5.2.1, §5.4);
4. after the origin answers the revalidation, the **updated** stored response
   (§4.3.3, §4.3.4: which stored response a 304 selects, §3.2: merged header
   fields, RFC 9110 §6.6.1: a 304 without `Date`).

Every decision names its clause. Besides the RFC reading, the crate models the
npm library [`http-cache-semantics`](https://www.npmjs.com/package/http-cache-semantics)
4.3.0 (the cache logic behind `got`, `cacheable-request` and npm's
`make-fetch-happen`) **exactly**: the RFC plus 30 named quirks, each tied to the
clause it departs from. It is checked three ways:

- **http-cache-semantics itself**: 6,036 committed scenarios (36 hand-written
  witnesses, 6,000 generated) and 20,000 fresh random ones per
  `make verify-full`; `storable()`, `maxAge()`, `age()`, `stale()`,
  `timeToLive()`, `evaluateRequest()` (with its `If-None-Match` /
  `If-Modified-Since`) and `revalidatedPolicy()` agree number for number. Each
  quirk is needed by at least one scenario, and each of the 3,833 scenarios
  where the library and RFC 9111 disagree is explained by named quirks
  ([tests/data/divergences.tsv](tests/data/divergences.tsv)).
- **Chromium 158** (Playwright): 59 representative cases through the
  browser's HTTP cache. 43 come out as RFC 9111 says; the other 16 are listed
  below with the clause that allows or forbids what Chromium did.
- **RFC clauses**: 78 hand-written checks (tests/rfc.rs).

Zero dependencies, `no_std` + `alloc`, builds for `wasm32-unknown-unknown`,
`#![forbid(unsafe_code)]`.

## Use

Give it a response head (`curl -sI URL` prints one) or `-R` headers. `--after`
asks about a repeat request some seconds later.

```console
$ curl -sI https://example.com/app.js | httpcache --after 600 --compare
response 200 to GET, received Thu, 01 Jan 2026 00:00:00 GMT
shared cache (CDN, proxy)
  store:     yes, storable because of public [RFC 9111 §3]
  lifetime:  3600 s: s-maxage=3600 (a shared cache uses it over max-age and Expires) [RFC 9111 §4.2.1]
  age:       600 s at +600 s: fresh for 3000 s more
  repeat:    at +600 s: served from cache (fresh)
             fresh: age 600 s < lifetime 3600 s [RFC 9111 §4.2]
  http-cache-semantics 4.3.0 differs: repeat: validate
             because of must-revalidate-while-fresh [RFC 9111 §5.2.2.2]
private cache (browser)
  store:     yes, storable because of public [RFC 9111 §3]
  lifetime:  300 s: max-age=300 [RFC 9111 §4.2.1]
  age:       600 s at +600 s: stale by 300 s
  repeat:    at +600 s: revalidated with the origin before use
             stale: age 600 s >= lifetime 300 s [RFC 9111 §4.2]
             must-revalidate forbids serving it stale [RFC 9111 §4.2.4]
             sends If-None-Match: "v7"
findings
  high   httpcache/set-cookie-shared: a shared cache may store this response with its Set-Cookie and hand that cookie to other users (RFC 9111 §7.3); add private or no-store, or drop Set-Cookie
```

(the response was `cache-control: public, max-age=300, s-maxage=3600,
must-revalidate`, an `etag` and a `set-cookie`; exit status 1 because of the
high finding).

The revalidation and what a 304 does to the stored response:

```console
$ httpcache --cache private -R 'Date: Thu, 01 Jan 2026 00:00:00 GMT' -R 'Cache-Control: max-age=60' \
    -R 'ETag: "a"' --after 90 --304-header 'ETag: "a"' --304-header 'Cache-Control: max-age=600'
response 200 to GET, received Thu, 01 Jan 2026 00:00:00 GMT
private cache (browser)
  store:     yes, storable because of max-age [RFC 9111 §3]
  lifetime:  60 s: max-age=60 [RFC 9111 §4.2.1]
  age:       90 s at +90 s: stale by 30 s
  repeat:    at +90 s: revalidated with the origin before use
             stale: age 90 s >= lifetime 60 s [RFC 9111 §4.2]
             sends If-None-Match: "a"
  after 304: stored response updated
             the 304's strong ETag matches the stored ETag [RFC 9111 §4.3.4]
             the 304 has no Date: the receipt time is recorded as Date [RFC 9110 §6.6.1]
             the stored response is updated with the 304's header fields [RFC 9111 §3.2]
             now: lifetime 600 s (max-age), age 0 s, fresh
```

Options (`httpcache --help` has them all):

| option | meaning |
|---|---|
| `FILE`, `-R 'N: V'`, `-s N` | the response head (several heads: the last), extra response headers, the status |
| `--received WHEN`, `--delay S` | receipt time (HTTP-date or Unix seconds; default its `Date`) and request-to-response delay |
| `-X`, `-H 'N: V'`, `--url` | the request that fetched it |
| `--after S`, `-N 'N: V'`, `--next-method` | the repeat request: when, its headers (default: the first request's), its method |
| `--304-header 'N: V'`, `--validation-status N` | the origin's answer to the revalidation |
| `--cache shared\|private\|both` | which caches (default both) |
| `--model rfc9111\|http-cache-semantics` | whose rules (default RFC 9111) |
| `--compare` | also say where http-cache-semantics decides differently, and which quirk causes it |
| `--expect [KIND:]stored\|not-stored\|fresh\|stale\|hit\|miss` | exit 1 unless it holds (repeatable; for CI) |
| `--scenario FILE` | JSON scenarios, one per line (`-`: standard input) |
| `--json`, `--fail-on LEVEL` | JSON Lines output; exit 1 on findings at LEVEL or above (default high) |

Exit status: 0 no finding at the `--fail-on` level and every `--expect` holds;
1 otherwise, or a scenario that cannot be read; 2 usage or input error.

### JSON

`--json` prints one line per response or scenario in the shape every
proofworks tool uses ([CLI.md](../../CLI.md)): `input` (`-`, the file, or the
scenario's `id`), `ok`, `findings`, then `expect_failed` and `verdicts`, one per
cache:

| field | meaning |
|---|---|
| `model`, `cache` | `rfc9111` or `http-cache-semantics`; `shared` or `private` |
| `storable`, `store` | the storing decision and the rules behind it (`rule`, `clause`, `text`) |
| `lifetime`, `source`, `freshness` | freshness lifetime in seconds, where it came from (`s-maxage`, `max-age`, `expires`, `heuristic`, `none`, `forced`), the rules |
| `age` | `age_value`, `apparent_age`, `corrected_age_value`, `corrected_initial_age`, `resident_time`, `current_age` (§4.2.3) |
| `fresh`, `ttl_ms` | fresh at `now`; how long the cache may still answer without the origin, stale permissions included (`timeToLive()`) |
| `reuse` | for a repeat request: `outcome` (`fresh`, `stale`, `stale-while-revalidate`, `validate`, `forward`, `write-through`, `gateway-timeout`), `served_from_cache`, `if_none_match`, `if_modified_since`, `steps` |
| `withheld` | fields the cache must leave out: `no-cache="..."` (not sent without revalidation) and, in a shared cache, `private="..."` (not stored) |
| `revalidated` | after the validation response: `selected`, `modified`, `steps`, the updated `headers`, `storable`, `lifetime`, `source`, `current_age`, `ttl_ms` |
| `quirks` | the model's quirks (empty for RFC 9111) |
| `http_cache_semantics` | with `--compare`: `differs` and the `quirks` that cause it |

A scenario (`--scenario`, the oracle corpus, and devfacts use the same form):

```json
{"id": "app-js", "cache": "shared",
 "request": {"method": "GET", "url": "https://example.com/app.js", "headers": [["Accept-Encoding", "gzip"]]},
 "response": {"status": 200, "headers": [["Cache-Control", "max-age=60"], ["ETag", "\"v1\""]]},
 "request_time": 1767225600, "response_time": 1767225601,
 "after": 30,
 "next": {"headers": [["Accept-Encoding", "gzip"]]},
 "validation": {"headers": [["ETag", "\"v1\""], ["Cache-Control", "max-age=600"]]}}
```

Headers are `[name, value]` pairs or an object; `cache` defaults to private
(the CLI's `--cache` applies to scenarios without one). Times are Unix seconds:
`request_time` defaults to 2026-01-01T00:00:00Z, `response_time` to
`request_time`, `now` to `response_time + after` (`response_age_seconds` is an
alias of `after`). `next` takes the stored request's method unless it names one;
`"next": true` repeats the stored request. `validation` (status 304 unless
given) is the origin's answer to the revalidation sent at `now`.

### Library

```rust
use httpcache::{evaluate, CacheKind, Model, Outcome, Scenario};

let mut s = Scenario::new(CacheKind::Shared);
s.response.headers.push(("Cache-Control".into(), "max-age=60, must-revalidate".into()));
s.next_after(30);
let v = evaluate(&s, Model::Rfc9111.profile());
assert_eq!(v.reuse.unwrap().outcome, Outcome::Fresh);
```

`evaluate(&Scenario, Profile) -> Verdict` (with lint findings for the RFC
profile), `evaluate_core` (without), `revalidate` for the 304 step on its own,
`scenario_from_json` / `verdict_to_json` for the formats above, `lint::lint`,
`date::parse` (RFC 9110 HTTP-date, all three forms) and `cc::Directives` (the
§5.2 directive list). A `Profile` is a set of `Quirk`s: `Profile::RFC9111` is
the empty set, `Model::HttpCacheSemantics.profile()` the library, and any other
set is a what-if (`profile.with(Quirk::...)`).

## Findings (lint)

Advice about the response headers, each tied to the clause that makes it a
mistake. With the RFC model, `ok` is false when a finding reaches `--fail-on`.

| rule | severity | when |
|---|---|---|
| `httpcache/unknown-directive` | high / low | a misspelt directive (`must-revalidte`, `max_age`, `no-cahce`: caches ignore it) / a directive that is not standard |
| `httpcache/set-cookie-shared` | high | a shared cache may store the response with its `Set-Cookie` (§7.3) |
| `httpcache/invalid-argument` | high | `max-age`, `s-maxage`, `stale-while-revalidate`, `stale-if-error` without delta-seconds (§4.2.1: stale) |
| `httpcache/invalid-cache-control` | medium | not the §5.2 grammar |
| `httpcache/directive-case`, `httpcache/duplicate-directive` | medium | upper-case names; a lifetime directive twice (§4.2.1) |
| `httpcache/no-store-wins`, `httpcache/private-and-public` | medium | contradictory directives |
| `httpcache/expires-invalid`, `httpcache/invalid-date` | medium | an `Expires` that is not an HTTP-date (already expired, §5.3); an invalid `Date` / `Last-Modified` |
| `httpcache/pragma-response` | medium | `Pragma: no-cache` in a response (no meaning, §5.4; Chromium honours it, even next to `Cache-Control`) |
| `httpcache/heuristic-freshness`, `httpcache/immutable-without-max-age` | medium | a lifetime only from the 10 % heuristic; `immutable` with no lifetime of its own |
| `httpcache/authorized-shared` | medium | a response to an `Authorization` request that a shared cache may store (§3.5) |
| `httpcache/no-cache-stores`, `httpcache/qualified-directive`, `httpcache/quoted-argument`, `httpcache/s-maxage-unused`, `httpcache/expires-ignored`, `httpcache/invalid-age`, `httpcache/no-validator`, `httpcache/stale-forbidden`, `httpcache/max-age-zero`, `httpcache/vary-star` | low | explanations of what the headers do |

## The http-cache-semantics model

Each quirk below is a departure of the library from RFC 9111 that at least one
scenario needs; `needed by` counts the corpus scenarios whose library verdict
changes without it, `changes RFC` those whose RFC verdict changes with it alone.
[FINDINGS.md](FINDINGS.md) describes them with their witnesses.

| quirk | clause | needed by | changes RFC |
|---|---|---|---|
| `age-ignores-date` | RFC 9111 §4.2.3 | 2775 | 2552 |
| `must-revalidate-while-fresh` | RFC 9111 §5.2.2.2 | 75 | 54 |
| `no-cache-is-zero-lifetime` | RFC 9111 §5.2.2.4 | 373 | 285 |
| `stale-despite-prohibition` | RFC 9111 §4.2.4 | 129 | 80 |
| `same-method-only` | RFC 9110 §9.3.2, §9.3.3 | 89 | 22 |
| `non-safe-from-cache` | RFC 9111 §4 | 63 | 8 |
| `response-pragma` | RFC 9111 §5.4 | 30 | 15 |
| `request-pragma-always` | RFC 7234 §5.4 | 9 | 9 |
| `set-cookie-zero-in-shared` | RFC 9111 §7.3 | 81 | 93 |
| `proxy-revalidate-zero` | RFC 9111 §5.2.2.8 | 49 | 61 |
| `immutable-min-ttl` | RFC 8246 §2 | 101 | 121 |
| `vary-star-zero-lifetime` | RFC 9111 §4.1 | 57 | 71 |
| `understood-statuses-only` | RFC 9111 §3 | 313 | 319 |
| `private-not-a-cacheable-mark` | RFC 9111 §3, §5.2.2.7 | 8 | 24 |
| `max-stale-exclusive` | RFC 9111 §5.2.1.2 | 7 | 2 |
| `vary-exact-bytes` | RFC 9111 §4.1 | 3 | 2 |
| `weak-validators-dropped` | RFC 9111 §4.3.1 | 125 | 74 |
| `post-without-content-location` | RFC 9110 §9.3.3 | 129 | 160 |
| `must-understand-ignored` | RFC 9111 §5.2.2.3 | 6 | 8 |
| `only-if-cached-ignored` | RFC 9111 §5.2.1.7 | 64 | 64 |
| `naive-directives` | RFC 9111 §5.2, §4.2.1 | 384 | 481 |
| `lenient-numbers` | RFC 9111 §1.2.2, §4.2.1 | 258 | 261 |
| `v8-dates` | RFC 9111 §4.2, RFC 9110 §5.6.7 | 166 | 380 |
| `empty-field-absent` | RFC 9111 §5.3 | 77 | 80 |
| `merge-only-existing-fields` | RFC 9111 §3.2 | 78 | 85 |
| `strong-matches-weak-stored` | RFC 9111 §4.3.4 | 14 | 19 |
| `no-date-added` | RFC 9110 §6.6.1 | 23 | 96 |
| `keeps-stored-age` | RFC 9111 §4.2, §4.2.3 | 77 | 74 |
| `qualified-no-cache-as-unqualified` | RFC 9111 §5.2.2.4 | 74 | 52 |
| `qualified-private-as-unqualified` | RFC 9111 §5.2.2.7 | 61 | 63 |

## Chromium

The 59 cases in [tests/data/chromium-cases.jsonl](tests/data/chromium-cases.jsonl)
(written by `research/httpcache/chromium/cases.py`) run in Chromium 158's
private HTTP cache through two `fetch()` calls each. 43 agree with the RFC
reading, including `no-cache="X-Private"`: Chromium reuses the response and
leaves the listed field out, as §5.2.2.4 asks. The 16 others:

| case | Chromium 158 | RFC 9111 |
|---|---|---|
| `Expires` with `+0000`, or in ISO 8601 | read as a date: fresh | §5.3: an invalid date MUST count as in the past |
| `max-age=abc` with `Last-Modified` | ignored; the heuristic makes it fresh | §4.2.1: invalid freshness information is encouraged to mean stale |
| `max-age="600"` | not read: revalidated | §5.2: recipients ought to accept the quoted-string form |
| 404 with `Last-Modified`; `must-revalidate` with `Last-Modified` | no heuristic lifetime | allowed: a heuristic is optional (§4.2.2) |
| bare 301, bare 410 | served from the cache without any lifetime information | allowed: any heuristic for a heuristically cacheable status (§4.2.2) |
| `Pragma: no-cache` in a response (alone or with `max-age`) | treated as `no-cache` | allowed: no meaning in responses (§5.4); caching is optional (§2) |
| `Vary` mismatch, `Vary: *` | revalidated with the stored `ETag` | allowed: §4.3.1 lets a cache validate a response it cannot select |
| request `no-cache` / `Pragma: no-cache` | forwarded without validators | allowed: request directives are advisory (§5.2.1) |
| request `max-stale` / `min-fresh` | ignored | allowed: advisory (§5.2.1) |

So the four cases that go against the RFC are about the syntax of the input: Chromium is more
lenient than §5.3 and §4.2.1 with an invalid `Expires` or `max-age`, and does
not accept the quoted `max-age="600"` that §5.2 says recipients ought to.

## Gates

```console
$ make verify.httpcache        # ~15 s, no network
httpcache: no_std, forbid(unsafe_code), no unsafe blocks
httpcache: wasm32-unknown-unknown no_std build ok
chromium: 59 cases in Chromium 158.0.8127.88: 43 as RFC 9111 says, 12 where RFC 9111 allows Chromium's answer too, 4 where Chromium deviates (...)
oracle: 6036 cases, 3972 storable, 711 answered from cache, 2882 revalidations: 0 differ from http-cache-semantics 4.3.0
divergence: 3833 of 6036 scenarios differ between RFC 9111 and http-cache-semantics; 30 quirks, each needed by at least one
rfc: 78 clause checks against RFC 9111, RFC 9110, RFC 5861 and RFC 8246
httpcache: 26 tests passed, 0 failed
```

`make -C crates/httpcache verify-full` regenerates the corpus and re-runs the
pinned library on it (byte-identical record), runs 20,000 fresh scenarios
through the library and the model, and re-runs the Chromium cases (identical
record). `make oracle-drift.httpcache` is the same check from a scratch copy.
`make -C crates/httpcache record` rewrites the committed records after a
deliberate change.

## Not covered

The cache key beyond method and `Vary` (URI normalisation, `Host`), range
requests and storing partial content (206 is not stored), invalidation of
other stored responses after an unsafe method (§4.4: the verdict says the
request is written through), `stale-if-error` beyond `ttl_ms` (no error case
is modelled), the `Age` a cache generates on its way out, and heuristics other
than the 10 % rule.
