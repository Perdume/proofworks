#!/usr/bin/env python3
"""Generate the httpcache oracle corpus (one JSON scenario per line).

    python3 -I gen.py OUT.jsonl [SEED [COUNT]]

The default (seed 1, 6000 random cases) is the committed corpus
crates/httpcache/tests/data/corpus.jsonl: first the hand-written witness cases
of witnesses.json (one or more per quirk), then random scenarios drawn from
vocabularies of the header values that matter to caching: Cache-Control
directives with valid, invalid, quoted, mis-cased and repeated arguments,
Expires / Date / Last-Modified in the three HTTP-date forms and in forms only
JavaScript's Date.parse reads, Age, ETag, Vary, Set-Cookie, Pragma,
Authorization, request directives, and times around every boundary.

Deterministic: the same seed and count give the same bytes.
"""
import json
import os
import random
import sys

EPOCH = 1767225600  # 2026-01-01T00:00:00Z
DAYS = ["Thu", "Fri", "Sat", "Sun", "Mon", "Tue", "Wed"]
LONG = ["Thursday", "Friday", "Saturday", "Sunday", "Monday", "Tuesday", "Wednesday"]
MONTHS = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"]


def civil(t):
    days, secs = divmod(t, 86400)
    z = days + 719468
    era = z // 146097
    doe = z - era * 146097
    yoe = (doe - doe // 1460 + doe // 36524 - doe // 146096) // 365
    doy = doe - (365 * yoe + yoe // 4 - yoe // 100)
    mp = (5 * doy + 2) // 153
    d = doy - (153 * mp + 2) // 5 + 1
    m = mp + 3 if mp < 10 else mp - 9
    y = yoe + era * 400 + (1 if m <= 2 else 0)
    return y, m, d, secs // 3600, secs // 60 % 60, secs % 60, DAYS[days % 7], LONG[days % 7]


def fmt(t, form="imf"):
    y, m, d, hh, mm, ss, dn, dl = civil(t)
    mon = MONTHS[m - 1]
    if form == "imf":
        return f"{dn}, {d:02} {mon} {y:04} {hh:02}:{mm:02}:{ss:02} GMT"
    if form == "lower":
        return f"{dn}, {d:02} {mon} {y:04} {hh:02}:{mm:02}:{ss:02} GMT".lower()
    if form == "rfc850":
        return f"{dl}, {d:02}-{mon}-{y % 100:02} {hh:02}:{mm:02}:{ss:02} GMT"
    if form == "asctime":
        return f"{dn} {mon} {d:2} {hh:02}:{mm:02}:{ss:02} {y:04}"
    if form == "utc":
        return f"{dn}, {d:02} {mon} {y:04} {hh:02}:{mm:02}:{ss:02} UTC"
    if form == "plus0000":
        return f"{dn}, {d:02} {mon} {y:04} {hh:02}:{mm:02}:{ss:02} +0000"
    if form == "plus0900":  # names the same wall-clock time in UTC+9
        return f"{dn}, {d:02} {mon} {y:04} {hh:02}:{mm:02}:{ss:02} +0900"
    if form == "nozone":
        return f"{dn}, {d:02} {mon} {y:04} {hh:02}:{mm:02}:{ss:02}"
    if form == "oneday":
        return f"{dn}, {d} {mon} {y:04} {hh:02}:{mm:02}:{ss:02} GMT"
    if form == "iso":
        return f"{y:04}-{m:02}-{d:02}T{hh:02}:{mm:02}:{ss:02}Z"
    raise ValueError(form)


DATE_FORMS = [("imf", 80), ("rfc850", 3), ("asctime", 3), ("lower", 2), ("utc", 2), ("plus0000", 2), ("plus0900", 2), ("nozone", 2), ("oneday", 2), ("iso", 2)]
JUNK_DATES = ["0", "-1", "", "never", "Thu, 31 Feb 2026 00:00:00 GMT", "Thu, 01 Jan 2026 25:00:00 GMT", "tomorrow"]


def pick(r, weighted):
    total = sum(w for _, w in weighted)
    x = r.uniform(0, total)
    for v, w in weighted:
        x -= w
        if x <= 0:
            return v
    return weighted[-1][0]


def a_date(r, t, junk=0.04):
    if r.random() < junk:
        return r.choice(JUNK_DATES)
    return fmt(t, pick(r, DATE_FORMS))


SECONDS = [("0", 6), ("1", 2), ("30", 4), ("59", 2), ("60", 8), ("61", 2), ("120", 3), ("300", 4), ("3600", 6), ("86400", 4),
           ("31536000", 3), ("", 1), ("abc", 1), ("60abc", 1), ("-1", 1), ('"60"', 2), ("1.5", 1), ("99999999999", 1), ("2147483648", 1),
           ("007", 1)]
RES_DIRECTIVES = [("max-age", 30), ("s-maxage", 10), ("no-cache", 8), ("no-store", 5), ("private", 8), ("public", 10), ("must-revalidate", 7),
                  ("proxy-revalidate", 3), ("immutable", 4), ("stale-while-revalidate", 6), ("stale-if-error", 4), ("must-understand", 2),
                  ("no-transform", 2), ('no-cache="set-cookie"', 2), ('private="set-cookie, x-foo"', 2), ("Max-Age", 2), ("MAX-AGE", 1),
                  ("Public", 1), ("max_age", 1), ("no-cache=", 1), ("private=", 1)]
VALUED = {"max-age", "s-maxage", "stale-while-revalidate", "stale-if-error", "Max-Age", "MAX-AGE", "max_age"}


def res_cache_control(r):
    n = pick(r, [(1, 40), (2, 35), (3, 18), (4, 7)])
    parts = []
    for _ in range(n):
        name = pick(r, RES_DIRECTIVES)
        if name in VALUED:
            parts.append(f"{name}={pick(r, SECONDS)}")
        else:
            parts.append(name)
    sep = pick(r, [(", ", 85), (",", 10), (" , ", 5)])
    return sep.join(parts)


REQ_CC = [("no-cache", 6), ("no-store", 3), ("max-age=0", 5), ("max-age=30", 3), ("max-age=3600", 3), ("max-age=abc", 1), ("Max-Age=0", 1),
          ("min-fresh=10", 3), ("min-fresh=3600", 2), ("max-stale", 4), ("max-stale=10", 3), ("max-stale=100", 3), ("max-stale=3600", 2),
          ("max-stale=abc", 1), ("max-stale=", 1), ("only-if-cached", 3), ("max-stale, only-if-cached", 1), ("no-cache, max-stale", 1)]

STATUSES = [(200, 50), (203, 2), (204, 2), (206, 2), (300, 1), (301, 3), (302, 3), (303, 1), (304, 2), (307, 2), (308, 2), (400, 1),
            (403, 1), (404, 4), (405, 1), (410, 2), (414, 1), (418, 1), (500, 2), (501, 1), (502, 1), (503, 2), (504, 1), (299, 1), (199, 1)]
ELAPSED = [0, 0, 1, 10, 29, 30, 31, 59, 60, 61, 100, 119, 120, 121, 299, 300, 301, 600, 3599, 3600, 3601, 8640, 86399, 86400, 86401,
           100000, 864000, 10000000, 100000000]
VARY_FIELDS = {"accept-encoding": ["gzip", "gzip, br", "gzip,br", "br", " gzip"], "accept-language": ["en", "ko", "en, ko"], "cookie": ["a=1", "a=2"],
               "user-agent": ["A", "B"]}


def request_headers(r, method):
    h = []
    if r.random() < 0.5:
        h.append(["accept-encoding", r.choice(VARY_FIELDS["accept-encoding"])])
    if r.random() < 0.3:
        h.append(["accept-language", r.choice(VARY_FIELDS["accept-language"])])
    if r.random() < 0.1:
        h.append(["cookie", r.choice(VARY_FIELDS["cookie"])])
    if r.random() < 0.15:
        h.append(["user-agent", r.choice(VARY_FIELDS["user-agent"])])
    if r.random() < 0.15:
        h.append(["authorization", r.choice(["Bearer t", "Bearer t", ""])])
    if r.random() < 0.1:
        h.append(["cache-control", pick(r, REQ_CC)])
    if r.random() < 0.04:
        h.append(["pragma", "no-cache"])
    return h


def one(r, i):
    cache = r.choice(["shared", "private"])
    method = pick(r, [("GET", 85), ("HEAD", 7), ("POST", 8)])
    url = "https://example.com/r"
    req_h = request_headers(r, method)
    status = pick(r, STATUSES)
    request_time = EPOCH + r.randrange(0, 86400 * 30)
    delay = pick(r, [(0, 70), (1, 10), (2, 5), (5, 10), (30, 5)])
    response_time = request_time + delay
    skew = pick(r, [(0, 60), (-30, 8), (-3600, 8), (-100000, 3), (60, 4), (None, 15), ("junk", 2)])
    date_t = response_time + skew if isinstance(skew, int) else skew
    h = []
    gen = date_t if isinstance(date_t, int) else response_time
    if date_t == "junk":
        h.append(["date", r.choice(JUNK_DATES)])
    elif date_t is not None:
        h.append(["date", a_date(r, date_t, junk=0)])
    if r.random() < 0.75:
        h.append(["cache-control", res_cache_control(r)])
    if r.random() < 0.3:
        exp = gen + pick(r, [(-3600, 3), (0, 2), (30, 3), (60, 3), (3600, 4), (86400, 3), (24 * 365 * 86400, 1)])
        h.append(["expires", a_date(r, exp, junk=0.15)])
    if r.random() < 0.4:
        lm = gen - pick(r, [(0, 1), (60, 1), (3600, 2), (86400, 3), (864000, 3), (86400 * 400, 2), (-60, 1)])
        h.append(["last-modified", a_date(r, lm, junk=0.06)])
    if r.random() < 0.18:
        h.append(["age", pick(r, [("0", 2), ("10", 3), ("100", 3), ("3600", 2), ("abc", 1), ("-5", 1), ("10, 20", 1), ("60abc", 1), ("", 1)])])
    if r.random() < 0.5:
        h.append(["etag", pick(r, [('"v1"', 6), ('W/"v1"', 3), ("", 1)])])
    if r.random() < 0.2:
        h.append(["vary", pick(r, [("accept-encoding", 6), ("Accept-Encoding, Accept-Language", 3), ("*", 2), ("cookie", 2), ("accept-encoding, *", 1),
                                   ("user-agent", 1), ("", 1)])])
    if r.random() < 0.1:
        h.append(["set-cookie", "sid=1"])
    if r.random() < 0.06:
        h.append(["pragma", pick(r, [("no-cache", 4), ("x-no-cache", 1)])])
    if method == "POST" and r.random() < 0.5:
        h.append(["content-location", r.choice([url, "/r", "/other"])])
    r.shuffle(h)
    case = {
        "id": f"r{i:05}",
        "cache": cache,
        "request": {"method": method, "url": url, "headers": req_h},
        "response": {"status": status, "headers": h},
        "request_time": request_time,
        "response_time": response_time,
        "now": response_time + r.choice(ELAPSED),
    }
    if r.random() < 0.9:
        nh = [list(x) for x in req_h if x[0] not in ("cache-control", "pragma")]
        roll = r.random()
        if roll < 0.15 and nh:
            k = r.randrange(len(nh))
            name = nh[k][0]
            if name in VARY_FIELDS:
                nh[k][1] = r.choice(VARY_FIELDS[name])
        elif roll < 0.22 and nh:
            nh.pop(r.randrange(len(nh)))
        elif roll < 0.3:
            f = r.choice(list(VARY_FIELDS))
            if all(x[0] != f for x in nh):
                nh.append([f, r.choice(VARY_FIELDS[f])])
        if r.random() < 0.3:
            nh.append(["cache-control", pick(r, REQ_CC)])
        if r.random() < 0.05:
            nh.append(["pragma", "no-cache"])
        nmethod = method if r.random() < 0.85 else r.choice(["GET", "HEAD", "POST", "PUT", "DELETE"])
        case["next"] = {"method": nmethod, "headers": nh}
    if r.random() < 0.35:
        case["validation"] = validation(r, h, case["now"])
    return case


def validation(r, stored, now):
    """The origin's answer to a revalidation: mostly 304, with or without the
    stored validators, a new Cache-Control, Date, Age, or entity fields."""
    old = {k: v for k, v in stored}
    status = pick(r, [(304, 85), (200, 15)])
    h = []
    if r.random() < 0.8:
        h.append(["date", fmt(now)])
    if "etag" in old and r.random() < 0.6:
        e = old["etag"]
        h.append(["etag", pick(r, [(e, 6), (e[2:] if e.startswith("W/") else "W/" + e, 2), ('"v2"', 2)]) or '"v1"'])
    elif r.random() < 0.15:
        h.append(["etag", pick(r, [('"v1"', 2), ('W/"v1"', 1), ('"v2"', 1)])])
    if "last-modified" in old and r.random() < 0.5:
        h.append(["last-modified", old["last-modified"] if r.random() < 0.85 else fmt(now - 60)])
    if r.random() < 0.5:
        h.append(["cache-control", res_cache_control(r)])
    if r.random() < 0.1:
        h.append(["expires", fmt(now + pick(r, [(60, 1), (3600, 1)]))])
    if r.random() < 0.08:
        h.append(["age", pick(r, [("0", 1), ("5", 1)])])
    if r.random() < 0.1:
        h.append(["content-length", "0"])
    if r.random() < 0.05:
        h.append(["content-encoding", "gzip"])
    if r.random() < 0.05:
        h.append(["x-extra", "1"])
    r.shuffle(h)
    return {"status": status, "headers": h}


def main():
    out = sys.argv[1]
    seed = int(sys.argv[2]) if len(sys.argv) > 2 else 1
    count = int(sys.argv[3]) if len(sys.argv) > 3 else 6000
    here = os.path.dirname(os.path.abspath(__file__))
    lines = []
    if seed == 1:
        with open(os.path.join(here, "witnesses.json"), encoding="utf-8") as f:
            for w in json.load(f):
                lines.append(w)
    r = random.Random(seed)
    for i in range(count):
        lines.append(one(r, i))
    with open(out, "w", encoding="utf-8", newline="\n") as f:
        for c in lines:
            f.write(json.dumps(c, ensure_ascii=False, separators=(",", ":")) + "\n")


if __name__ == "__main__":
    main()
