"""Representative HTTP cache cases for Chromium (run.mjs), as JSON Lines.

    python3 -I cases.py cases.jsonl

Each case is one response stored by the browser's private HTTP cache, then a
second fetch() of the same URL. A case is also a scenario for the Rust crate
(crates/httpcache/tests/chromium.rs evaluates it as a private cache under
RFC 9111) once its date placeholders are filled in:

    {date}          the instant the server answers (Unix seconds, IMF-fixdate)
    {date-120}      120 seconds before it, {date+600} 600 seconds after it
    {date+600:fmt}  in another format: rfc850, asctime, plus0000, utc, lower, iso

The second fetch follows the first within a second; the scenario puts it one
second later (`after`). Every lifetime is at least 10 minutes away from the age
the case aims at, so the real browser's timing cannot change the outcome.

`chromium` says what Chromium did where it is not what RFC 9111 (as this crate
reads it) predicts, and which clause that concerns. With `latitude` the RFC
allows Chromium's answer too (caching is optional, RFC 9111 §2: a cache may
always revalidate or forward instead of reusing; request directives are
advisory, §5.2.1); without it Chromium goes against a requirement or a
recommendation. The Rust test fails if a case without a note differs from
RFC 9111, or a case with one does not. `field` names a response header whose
value on the second fetch is recorded too.
"""

import json
import sys

D = ["Date", "{date}"]
OLD = ["Date", "{date-1200}"]  # 20 minutes ago: max-age=600 is stale
LM = ["Last-Modified", "{date-100000}"]  # heuristic lifetime 10000 s (2.8 h)


def case(id, note, headers, status=200, req=(), nxt=None, method="GET", chromium=None, latitude=False, field=None):
    c = {
        "id": id,
        "note": note,
        "request": {"method": method, "headers": [list(h) for h in req]},
        "response": {"status": status, "headers": [list(h) for h in headers]},
        "after": 1,
        "next": {"method": method, "headers": [list(h) for h in (req if nxt is None else nxt)]},
    }
    if field:
        c["field"] = field
    if chromium:
        c["chromium"] = chromium
    if latitude:
        c["latitude"] = True
    return c


ADVISORY = "request directives are advisory (RFC 9111 §5.2.1)"
OPTIONAL = "a cache may always revalidate instead of reusing (RFC 9111 §2: caching is optional)"


CASES = [
    # Freshness lifetime (§4.2.1) and age (§4.2.3).
    case("max-age", "max-age=600, just received: fresh", [D, ["Cache-Control", "max-age=600"]]),
    case("max-age-old-date", "Date 20 min ago, max-age=600: the apparent age makes it stale; no validator", [OLD, ["Cache-Control", "max-age=600"]]),
    case("max-age-old-date-etag", "the same with an ETag: revalidated", [OLD, ["Cache-Control", "max-age=600"], ["ETag", '"a"']]),
    case("age-header", "Age: 1200 with max-age=600: stale (§4.2.3 age_value)", [D, ["Age", "1200"], ["Cache-Control", "max-age=600"], ["ETag", '"a"']]),
    case("age-under", "Age: 100 with max-age=600: still fresh", [D, ["Age", "100"], ["Cache-Control", "max-age=600"]]),
    case("age-invalid", "Age: abc is ignored", [D, ["Age", "abc"], ["Cache-Control", "max-age=600"]]),
    case("date-future", "a Date 1 h ahead does not make the age negative", [["Date", "{date+3600}"], ["Cache-Control", "max-age=600"]]),
    case("no-date", "no Date: the cache adds the receipt time (RFC 9110 §6.6.1)", [["Cache-Control", "max-age=600"]]),
    case("max-age-capitalised", "directive names are case-insensitive (§5.2)", [D, ["Cache-Control", "Max-Age=600"]]),
    case("max-age-quoted", 'max-age="600": a recipient accepts the quoted-string form (§5.2)', [D, ["Cache-Control", 'max-age="600"'], ["ETag", '"q"']], chromium="Chromium does not read max-age=\"600\", so the response has no lifetime and is revalidated; RFC 9111 §5.2: recipients ought to accept the quoted-string form"),
    case("max-age-duplicate", "max-age=600, max-age=0: the first occurrence is used (§4.2.1)", [D, ["Cache-Control", "max-age=600, max-age=0"], ["ETag", '"d"']]),
    case("max-age-invalid", "max-age=abc: an invalid lifetime means stale (§4.2.1), not a heuristic", [D, ["Cache-Control", "max-age=abc"], LM], chromium="Chromium ignores max-age=abc and uses the Last-Modified heuristic (served fresh); RFC 9111 §4.2.1 encourages treating invalid freshness information as stale"),
    case("max-age-huge", "max-age beyond 2^31 is capped, still fresh (§1.2.2)", [D, ["Cache-Control", "max-age=99999999999"]]),
    case("max-age-zero", "max-age=0 with an ETag: revalidated", [D, ["Cache-Control", "max-age=0"], ["ETag", '"z"']]),
    # Expires (§5.3).
    case("expires", "Expires 10 min ahead: fresh", [D, ["Expires", "{date+600}"]]),
    case("expires-past", "Expires 10 min ago: stale", [D, ["Expires", "{date-600}"], ["ETag", '"e"']]),
    case("expires-zero", "Expires: 0 is a time in the past (§5.3)", [D, ["Expires", "0"], ["ETag", '"e"']]),
    case("expires-zero-last-modified", "Expires: 0 is still an explicit expiration time: no heuristic (§4.2.2)", [D, ["Expires", "0"], LM]),
    case("expires-past-max-age", "max-age wins over an Expires in the past", [D, ["Cache-Control", "max-age=600"], ["Expires", "{date-600}"]]),
    case("expires-rfc850", "Expires in the obsolete RFC 850 form is accepted", [D, ["Expires", "{date+600:rfc850}"]]),
    case("expires-asctime", "Expires in the asctime form is accepted", [D, ["Expires", "{date+600:asctime}"]]),
    case("expires-lower", "HTTP-date is case-insensitive in parsing", [D, ["Expires", "{date+600:lower}"]]),
    case("expires-plus0000", 'Expires with "+0000" instead of "GMT" is invalid, so in the past (§5.3)', [D, ["Expires", "{date+600:plus0000}"], ["ETag", '"p"']], chromium="Chromium reads \"+0000\" as GMT and serves the response fresh; RFC 9111 §5.3: a cache MUST treat an invalid Expires as in the past (HTTP-date allows GMT only, RFC 9110 §5.6.7)"),
    case("expires-iso", "Expires as ISO 8601 is invalid, so in the past (§5.3)", [D, ["Expires", "{date+600:iso}"], ["ETag", '"i"']], chromium="Chromium reads an ISO 8601 Expires and serves the response fresh; RFC 9111 §5.3: an invalid Expires MUST be treated as in the past"),
    # Heuristic freshness (§4.2.2).
    case("heuristic-200", "Last-Modified 100000 s ago, 200: heuristic lifetime 10000 s", [D, LM]),
    case("heuristic-404", "404 is heuristically cacheable too (RFC 9110 §15.1)", [D, LM], status=404, chromium="Chromium gives the 404 no heuristic lifetime and forwards; RFC 9111 §4.2.2 lets a cache use one (MAY), it does not have to", latitude=True),
    case("heuristic-must-revalidate", "must-revalidate does not forbid a heuristic lifetime", [D, ["Cache-Control", "must-revalidate"], LM], chromium="Chromium gives no heuristic lifetime when must-revalidate is present; a heuristic is optional (RFC 9111 §4.2.2 MAY)", latitude=True),
    case("last-modified-future", "Last-Modified after Date: no heuristic lifetime", [D, ["Last-Modified", "{date+600}"], ["ETag", '"f"']]),
    case("status-301", "a bare 301 has no lifetime (heuristically cacheable, but no Last-Modified)", [D, ["Location", "/elsewhere"]], status=301, chromium="Chromium serves a bare 301 from the cache without any lifetime information; RFC 9111 §4.2.2 lets a cache pick a heuristic lifetime for a heuristically cacheable status and bounds it only through Last-Modified", latitude=True),
    case("status-410", "a bare 410 has no lifetime either", [D], status=410, chromium="Chromium serves a bare 410 from the cache without any lifetime information (the same latitude as for 301, RFC 9111 §4.2.2)", latitude=True),
    case("status-500-max-age", "500 with max-age=600: explicit freshness makes it storable (§3)", [D, ["Cache-Control", "max-age=600"]], status=500),
    case("pragma-response", "Pragma: no-cache in a response has no defined meaning (§5.4)", [D, ["Pragma", "no-cache"], ["Cache-Control", "max-age=600"], ["ETag", '"p"']], chromium="Chromium treats a response Pragma: no-cache as no-cache, even next to max-age=600; RFC 9111 §5.4 gives it no meaning in responses, and " + OPTIONAL + "", latitude=True),
    case("pragma-response-heuristic", "Pragma: no-cache with only Last-Modified", [D, ["Pragma", "no-cache"], LM], chromium="Chromium treats a response Pragma: no-cache as no-cache; " + OPTIONAL + "", latitude=True),
    # Response directives (§5.2.2).
    case("no-store", "no-store: not stored", [D, ["Cache-Control", "no-store, max-age=600"], ["ETag", '"n"']]),
    case("no-cache-etag", "no-cache: always revalidated, with If-None-Match", [D, ["Cache-Control", "no-cache"], ["ETag", '"a"']]),
    case("no-cache-weak-etag", "a weak ETag goes into If-None-Match as is", [D, ["Cache-Control", "no-cache"], ["ETag", 'W/"w"']]),
    case("no-cache-last-modified", "no-cache with only Last-Modified: If-Modified-Since", [D, ["Cache-Control", "no-cache"], ["Last-Modified", "{date-100}"]]),
    case("no-cache-both", "both validators are sent", [D, ["Cache-Control", "no-cache"], ["ETag", '"b"'], ["Last-Modified", "{date-100}"]]),
    case("no-cache-no-validator", "no-cache and nothing to validate with", [D, ["Cache-Control", "no-cache"]]),
    case("no-cache-qualified", 'no-cache="Set-Cookie" only keeps that field from reuse (§5.2.2.4)', [D, ["Cache-Control", 'no-cache="Set-Cookie", max-age=600']]),
    case("no-cache-qualified-field", 'no-cache="X-Private": X-Private must not be sent from the cache without revalidation (§5.2.2.4)', [D, ["Cache-Control", 'no-cache="X-Private", max-age=600'], ["X-Private", "1"]], field="x-private"),
    case("must-revalidate-fresh", "must-revalidate only matters once stale", [D, ["Cache-Control", "max-age=600, must-revalidate"]]),
    case("private", "private: a private cache stores it", [D, ["Cache-Control", "private, max-age=600"]]),
    case("s-maxage-only", "s-maxage is for shared caches; a browser has no lifetime", [D, ["Cache-Control", "s-maxage=600"], ["ETag", '"s"']]),
    case("immutable-no-max-age", "immutable gives no lifetime of its own (RFC 8246)", [D, ["Cache-Control", "immutable"], ["ETag", '"i"']]),
    case("immutable-stale", "immutable does not stretch an expired max-age", [OLD, ["Cache-Control", "max-age=600, immutable"], ["ETag", '"i"']]),
    case("stale-while-revalidate", "stale by 10 min within stale-while-revalidate=1200: served, revalidated in the background (RFC 5861)", [OLD, ["Cache-Control", "max-age=600, stale-while-revalidate=1200"], ["ETag", '"r"']]),
    case("stale-while-revalidate-over", "stale beyond stale-while-revalidate=60: revalidated first", [OLD, ["Cache-Control", "max-age=600, stale-while-revalidate=60"], ["ETag", '"r"']]),
    case("set-cookie", "Set-Cookie does not stop a private cache", [D, ["Cache-Control", "max-age=600"], ["Set-Cookie", "a=1"]]),
    # Vary (§4.1).
    case("vary-match", "Vary: X-Test, same value: fresh", [D, ["Cache-Control", "max-age=600"], ["Vary", "X-Test"], ["ETag", '"v"']], req=[["X-Test", "a"]]),
    case("vary-mismatch", "Vary: X-Test, other value: the stored response is not selected", [D, ["Cache-Control", "max-age=600"], ["Vary", "X-Test"], ["ETag", '"v"']], req=[["X-Test", "a"]], nxt=[["X-Test", "b"]], chromium="Chromium validates the stored response with its ETag although Vary does not match; RFC 9111 §4.3.1 allows validating a response the cache cannot select", latitude=True),
    case("vary-star", "Vary: * never matches", [D, ["Cache-Control", "max-age=600"], ["Vary", "*"], ["ETag", '"v"']], chromium="Chromium validates the Vary: * response with its ETag; RFC 9111 §4.3.1 allows validating a response the cache cannot select", latitude=True),
    # Request directives (§5.2.1) and Pragma (§5.4).
    case("request-no-cache", "request no-cache: the cache revalidates", [D, ["Cache-Control", "max-age=600"], ["ETag", '"n"']], nxt=[["Cache-Control", "no-cache"]], chromium="Chromium forwards without validators instead of revalidating; no-cache only forbids reuse without validation (RFC 9111 §5.2.1.4), and " + ADVISORY + "", latitude=True),
    case("request-pragma", "request Pragma: no-cache without Cache-Control is no-cache", [D, ["Cache-Control", "max-age=600"], ["ETag", '"n"']], nxt=[["Pragma", "no-cache"]], chromium="Chromium forwards without validators instead of revalidating as for request no-cache: " + ADVISORY + "", latitude=True),
    case("request-max-age-zero", "request max-age=0: revalidated", [D, ["Cache-Control", "max-age=600"], ["ETag", '"m"']], nxt=[["Cache-Control", "max-age=0"]]),
    case("request-max-stale", "request max-stale=1200 accepts a response stale by 10 min", [OLD, ["Cache-Control", "max-age=600"], ["ETag", '"m"']], nxt=[["Cache-Control", "max-stale=1200"]], chromium="Chromium ignores max-stale and revalidates; max-stale only permits stale reuse, and " + ADVISORY + "", latitude=True),
    case("request-min-fresh", "request min-fresh=1200 refuses a response fresh for 10 more min", [D, ["Cache-Control", "max-age=600"], ["ETag", '"m"']], nxt=[["Cache-Control", "min-fresh=1200"]], chromium="Chromium ignores min-fresh and serves the response fresh; " + ADVISORY + "", latitude=True),
    case("authorization", "Authorization does not stop a private cache (§3.5 is about shared caches)", [D, ["Cache-Control", "max-age=600"]], req=[["Authorization", "Bearer t"]]),
    # Methods.
    case("post", "a POST response is not reused for a later POST (RFC 9110 §9.3.3)", [D, ["Cache-Control", "max-age=600"], ["Content-Location", "/c/post"]], method="POST"),
]


def main():
    out = sys.argv[1]
    ids = [c["id"] for c in CASES]
    assert len(ids) == len(set(ids)), "duplicate case ids"
    with open(out, "w", encoding="utf-8", newline="\n") as f:
        for c in CASES:
            f.write(json.dumps(c, ensure_ascii=False, separators=(", ", ": ")) + "\n")


if __name__ == "__main__":
    main()
