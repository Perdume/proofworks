# Findings: where http-cache-semantics 4.3.0 and Chromium 158 depart from RFC 9111

Observed with npm `http-cache-semantics` 4.3.0 on Node 22.23.5 (pinned in
[research/httpcache/oracle](../../research/httpcache/oracle)) and Chromium
158.0.8127.88 through Playwright 1.63.0
([research/httpcache/chromium](../../research/httpcache/chromium)).

Every library row below is a quirk of the exact model: removing it from the
model breaks agreement with the library on at least one committed scenario, and
each of the 3,833 scenarios (of 6,036) where the library and RFC 9111 disagree
is explained by these quirks. The example is the quirk's witness, a line of
[tests/data/corpus.jsonl](tests/data/corpus.jsonl) with the id shown;
`httpcache --compare` names the quirk for any response. "Scenarios" counts the
committed scenarios whose RFC verdict changes when the quirk alone is added to
it ([tests/data/divergences.tsv](tests/data/divergences.tsv)).

Behaviours that are more conservative than the RFC (the library revalidates
or does not store where RFC 9111 would reuse or store) cost requests, not
correctness. They are marked *conservative*.

## http-cache-semantics 4.3.0

### Freshness lifetime and age

| quirk | what the library does | RFC | example | scenarios |
|---|---|---|---|---|
| `age-ignores-date` | age is `Age` plus the time since receipt; `Date` and the request-to-response delay are not used | §4.2.3: the larger of the apparent age (`response_time - Date`) and the corrected `Age` | `w-age-ignores-date`: `Date` an hour before receipt with `max-age=60` counts as fresh | 2552 |
| `immutable-min-ttl` | `immutable` raises any lifetime from `Expires`, the heuristic, or nothing to at least 86,400,000 s (1000 days); the 24 h default is in milliseconds and is compared with seconds | RFC 8246 §2: `immutable` does not change freshness | `w-immutable-min-ttl`: `public, immutable` with no lifetime | 121 |
| `v8-dates` | dates read with V8 `Date.parse`: any zone name or offset, ISO 8601, `0` is the year 2000, 31 Feb rolls over | §4.2, RFC 9110 §5.6.7: the three HTTP-date forms, GMT only; §5.3: an invalid `Expires` is in the past | `w-v8-dates-last-modified-0`: `Last-Modified: 0` gives a heuristic lifetime of about 2.6 years | 380 |
| `lenient-numbers` | numbers read with `parseInt`: `max-age=60abc` is 60, negative values pass, no 2^31 cap | §1.2.2 delta-seconds, §4.2.1: invalid freshness information is encouraged to mean stale | `w-lenient-numbers` | 261 |
| `empty-field-absent` | a field with an empty value counts as absent (`Expires:` empty is "no Expires") | §5.3: an invalid `Expires` means already expired | `w-empty-field-absent`: empty `Expires` with `Last-Modified` gets a heuristic lifetime | 80 |
| `no-cache-is-zero-lifetime` | `no-cache` is a lifetime of 0, so stale permissions apply to it | §5.2.2.4: every reuse needs validation | `w-no-cache-is-zero-lifetime`: request `max-stale` gets a `no-cache` response without validation | 285 |
| `stale-despite-prohibition` | `max-stale`, `stale-while-revalidate`, `stale-if-error` serve responses stale that `must-revalidate`, `proxy-revalidate` or `s-maxage` forbid serving stale | §4.2.4, §5.2.2.2, §5.2.2.8, §5.2.2.10 | `w-stale-despite-prohibition` | 80 |
| `set-cookie-zero-in-shared` | a shared cache gives a response with `Set-Cookie` (without `public` or `immutable`) a lifetime of 0 (*conservative*) | §7.3: `Set-Cookie` does not inhibit caching | `w-set-cookie-zero-in-shared` | 93 |
| `proxy-revalidate-zero` | a shared cache gives `proxy-revalidate` a lifetime of 0 (*conservative*) | §5.2.2.8: revalidate once stale | `w-proxy-revalidate-zero` | 61 |
| `vary-star-zero-lifetime` | `Vary: *` sets the lifetime to 0 | §4.1: it never matches; the lifetime is unaffected | `w-vary-star-zero-lifetime` | 71 |
| `response-pragma` | a response `Pragma: no-cache` without `Cache-Control` acts as `no-cache` (*conservative*) | §5.4: no meaning in responses | `w-response-pragma` | 15 |

### Storing

| quirk | what the library does | RFC | example | scenarios |
|---|---|---|---|---|
| `naive-directives` | `Cache-Control` is split with `split(",")` and `split("=", 2)`: commas inside quoted arguments split, names are compared case-sensitively, the last repeat wins, `name=` (empty) is ignored; `Pragma` is matched as a substring | §5.2: case-insensitive names, quoted-string arguments; §4.2.1: the first repeat or stale | `w-naive-directives-case`: `Max-Age=3600` is not read; `w-naive-directives-quoted-comma` | 481 |
| `understood-statuses-only` | only 200, 203, 204, 300–303, 307, 308, 404, 405, 410, 414 and 501 are storable, even with explicit freshness (*conservative*) | §3: any final status the cache understands | `w-understood-statuses-only`: 500 with `max-age=60` | 319 |
| `post-without-content-location` | a POST response with explicit freshness is storable without `Content-Location` | RFC 9110 §9.3.3 | `w-post-without-content-location` | 160 |
| `private-not-a-cacheable-mark` | `private` does not make a response storable in a private cache (*conservative*) | §3: `private` is a cacheable mark for a private cache | `w-private-not-a-cacheable-mark`: a 302 with only `private` | 24 |
| `must-understand-ignored` | `must-understand` is ignored, so `no-store` always wins (*conservative*) | §5.2.2.3 | `w-must-understand-ignored` | 8 |
| `qualified-private-as-unqualified` | `private="X-User"` keeps the whole response out of a shared cache (*conservative*) | §5.2.2.7: only the listed fields must not be stored | `w-qualified-private-as-unqualified` | 63 |

### Reusing a stored response

| quirk | what the library does | RFC | example | scenarios |
|---|---|---|---|---|
| `must-revalidate-while-fresh` | `must-revalidate` forces revalidation while the response is still fresh (*conservative*) | §5.2.2.2: only once stale | `w-must-revalidate-while-fresh` | 54 |
| `same-method-only` | a stored response only answers the same method: a stored GET does not answer HEAD (*conservative*) | RFC 9110 §9.3.2 | `w-same-method-only` | 22 |
| `non-safe-from-cache` | a request with a method that is not safe is matched against stored responses like a safe one | §4: such requests are written through | `w-non-safe-from-cache` | 8 |
| `request-pragma-always` | a request `Pragma: no-cache` counts even when the request has `Cache-Control` (*conservative*) | §5.4 (RFC 7234 §5.4): only without `Cache-Control` | `w-request-pragma-always` | 9 |
| `max-stale-exclusive` | `max-stale=N` needs staleness strictly below N | §5.2.1.2: "not exceeded" | `w-max-stale-exclusive` | 2 |
| `vary-exact-bytes` | `Vary` compares request field values byte for byte (*conservative*) | §4.1: normalising white space and combining lines is allowed | `w-vary-exact-bytes`: `gzip, br` and `gzip,br` | 2 |
| `only-if-cached-ignored` | `only-if-cached` is ignored: the library asks for revalidation | §5.2.1.7: 504 instead of contacting the origin | `w-only-if-cached-ignored` | 64 |
| `qualified-no-cache-as-unqualified` | `no-cache="Set-Cookie"` acts as plain `no-cache` (*conservative*; RFC 9111 notes many caches do this) | §5.2.2.4: the response may be reused without the listed fields | `w-qualified-no-cache-as-unqualified` | 52 |

### Revalidation and 304

| quirk | what the library does | RFC | example | scenarios |
|---|---|---|---|---|
| `weak-validators-dropped` | revalidating a stored non-GET response, or a request with `If-Match`, `If-Unmodified-Since` or `Accept-Ranges`, drops `If-Modified-Since` and weak entity tags | §4.3.1: send the stored entity tags; `If-None-Match` uses weak comparison | `w-weak-validators-dropped` | 74 |
| `merge-only-existing-fields` | a 304 updates only fields the stored response already has; new ones (a `Cache-Control` the original lacked) are dropped | §3.2: add the 304's fields | `w-merge-only-existing-fields`: a 304 bringing `max-age=60` leaves the heuristic lifetime in place | 85 |
| `strong-matches-weak-stored` | a 304 with a strong ETag updates a stored response with the weak form of it | §4.3.4: a strong validator selects only the same strong validator | `w-strong-matches-weak-stored` | 19 |
| `no-date-added` | a 304 without `Date` leaves the stored `Date`, so the updated response is as old as before | RFC 9110 §6.6.1: the receipt time is recorded as `Date` | `w-no-date-added`: a response fresh by `Expires` is fresh again although `Expires` has passed | 96 |
| `keeps-stored-age` | the stored `Age` survives a successful validation | §4.2, §4.2.3: age counts from the validation | `w-keeps-stored-age` | 74 |

## Chromium 158

59 representative cases, each one response stored by the browser's private
HTTP cache and a second `fetch()`
([tests/data/chromium-cases.jsonl](tests/data/chromium-cases.jsonl), record in
[tests/data/chromium.jsonl](tests/data/chromium.jsonl)). 43 come out as RFC
9111 says. Chromium implements the qualified `no-cache="X-Private"` as the RFC
describes it: the response is reused and the listed field is not in it, a
reading that RFC 9111 notes is not widely implemented (and that
http-cache-semantics does not implement).

Against a recommendation or requirement of RFC 9111 (4 cases):

| case | Chromium 158 | RFC 9111 |
|---|---|---|
| `expires-plus0000`, `expires-iso` | `Expires` with `+0000` or in ISO 8601 is read as a date: served fresh | §5.3: a cache MUST treat an invalid date as in the past (HTTP-date is GMT only, RFC 9110 §5.6.7) |
| `max-age-invalid` | `max-age=abc` is ignored and the `Last-Modified` heuristic applies: served fresh | §4.2.1: invalid freshness information is encouraged to mean stale |
| `max-age-quoted` | `max-age="600"` is not read: no lifetime, revalidated | §5.2: recipients ought to accept the quoted-string form |

Within what RFC 9111 allows (12 cases):

| case | Chromium 158 | why it is allowed |
|---|---|---|
| `heuristic-404` | no heuristic lifetime for a 404 with `Last-Modified` | §4.2.2: a heuristic is optional (MAY) |
| `heuristic-must-revalidate` | no heuristic lifetime with `must-revalidate` | §4.2.2 |
| `status-301`, `status-410` | a bare 301 or 410 is served from the cache with no lifetime information at all | §4.2.2: any heuristic for a heuristically cacheable status; only `Last-Modified` bounds it |
| `pragma-response`, `pragma-response-heuristic` | a response `Pragma: no-cache` acts as `no-cache`, even next to `max-age=600` | §5.4 gives it no meaning; caching is optional (§2) |
| `vary-mismatch`, `vary-star` | the stored response is revalidated with its `ETag` | §4.3.1: a cache may validate a response it cannot select |
| `request-no-cache`, `request-pragma` | forwarded without validators | request directives are advisory (§5.2.1) |
| `request-max-stale`, `request-min-fresh` | ignored | §5.2.1 |

## Reproducing

`make -C crates/httpcache verify-full` re-runs both oracles from the pinned
versions and checks the committed records byte for byte, then runs 20,000 new
random scenarios through the library and the model. A single example:

```console
$ httpcache --compare --cache private -R 'Cache-Control: max-age=60, must-revalidate' --after 30
```
