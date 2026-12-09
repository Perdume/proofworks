"""Generate the corsguard oracle corpus (one JSON case per line).

    python3 -I gen.py OUT.jsonl                 the committed corpus
    python3 -I gen.py OUT.jsonl SEED COUNT      COUNT random cases only (verify-full)

Deterministic (fixed seed). Each case is one fetch() from a page to the local
servers of run.mjs. Placeholders {A} {B} {C} {D} stand for the four origins.
Families:
  req      which requests need a preflight and what it carries: methods,
           safelisted / unsafe / forbidden request headers, value limits,
           body-implied Content-Type, Chromium's client-hint safelist
  pre      the preflight response: Allow-Origin / Allow-Credentials / status /
           Allow-Methods / Allow-Headers in every credentials mode
  res      the actual response: Allow-Origin / Allow-Credentials and which
           response headers JavaScript can read (Expose-Headers)
  redir    redirect chains across origins: CORS check on the redirect, the
           tainted origin, method rewriting, preflight per hop, credentials in
           the Location URL, a redirected preflight
  null     a sandboxed page whose origin is opaque ("null")
  lna      a page in the public address space fetching a loopback server
           (Chrome Local Network Access), permission denied and granted
  cache    two fetches in a row: preflight cache (Max-Age, credentials,
           methods and headers the cached result covers)
  rand     random combinations of all of the above
"""
import json
import random
import sys

R = random.Random(20261209)
cases = []


def ex(status, headers, body_len=None):
    hs = [list(h) for h in headers]
    if body_len is None:
        body_len = 0 if (300 <= status < 400 or status in (204, 304)) else 2
    hs.append(["Content-Length", str(body_len)])
    return {"status": status, "headers": hs}


def add(fam, page="A", target="B", method="GET", headers=(), credentials="same-origin",
        body=None, hops=None, second=None):
    cid = f"{fam}{len(cases):05d}"
    url = "{%s}/c/%s/0" % (target, cid)
    hops = hops or []
    # Location placeholders: "@N" points at hop N of this case on origin X.
    for hop in hops:
        for part in ("preflight", "response"):
            ex_ = hop.get(part)
            if not ex_:
                continue
            for h in ex_["headers"]:
                if h[0].lower() == "location" and h[1].startswith("@"):
                    o, n = h[1][1:].split(":")
                    h[1] = "{%s}/c/%s/%s" % (o, cid, n)
    c = {"id": cid, "page": page, "url": url, "method": method,
         "headers": [list(h) for h in headers], "credentials": credentials,
         "body": body, "hops": hops}
    if second:
        c["second"] = second
    cases.append(c)
    return c


def origin_for(page):
    return {"A": "{A}", "null": "null", "D": "{D}", "D+": "{D}", "E": "{E}"}[page]


def ok_pre(page="A", cred="same-origin", methods=None, headers=None):
    hs = [["Access-Control-Allow-Origin", origin_for(page)]]
    if cred == "include":
        hs.append(["Access-Control-Allow-Credentials", "true"])
    if methods:
        hs.append(["Access-Control-Allow-Methods", methods])
    if headers:
        hs.append(["Access-Control-Allow-Headers", headers])
    return ex(204, hs)


def ok_res(page="A", cred="same-origin", extra=()):
    hs = [["Access-Control-Allow-Origin", origin_for(page)]]
    if cred == "include":
        hs.append(["Access-Control-Allow-Credentials", "true"])
    hs.extend(extra)
    return ex(200, hs)


CREDS = ["omit", "same-origin", "include"]

# ---------------------------------------------------------------- req
METHODS = ["GET", "HEAD", "POST", "get", "Post", "head", "PUT", "put", "DELETE", "delete",
           "PATCH", "patch", "OPTIONS", "options", "FOO", "M-SEARCH", "Connect", "TRACE",
           "track", "GE T", "", "PROPFIND"]
for m in METHODS:
    for cred in ("same-origin", "include"):
        body = "text" if m.upper() not in ("GET", "HEAD") and m.strip() and R.random() < 0.3 else None
        add("req", method=m, credentials=cred, body=body,
            hops=[{"preflight": ok_pre(cred=cred, methods=m.strip() or "GET", headers="*"),
                   "response": ok_res(cred=cred)}])

CT = ["text/plain", "TEXT/PLAIN", "text/plain;charset=UTF-8", "text/plain; charset=utf-8",
      "application/x-www-form-urlencoded", "multipart/form-data", "multipart/form-data; boundary=x",
      "application/json", "application/json; charset=utf-8", "text/html", "text/plain,application/json",
      "text/plain; a=\"b\"", "text/plain; a=(b)", " text/plain", "text/plain ", "text /plain",
      "text/ plain", "text/plain;", "text/plain;;", "text/plain\t", "\ttext/plain", "text", "",
      "text/plain{", "text/plain; x=@", "text/plain; charset=\"utf-8\"", "*/*", "text/*",
      "application/x-www-form-urlencoded;charset=UTF-8", "multipart/related", "text/plain\x7f",
      "text/plain\x01", "Multipart/Form-Data", "text/plainx", "x" * 120 + "/plain",
      "text/plain; a=" + "b" * 113, "text/plain; a=" + "b" * 114, "application/csp-report",
      "text/plain, text/plain", "text/plain;charset=utf-8;charset=utf-16"]
for ct in CT:
    add("req", method="POST", headers=[["Content-Type", ct]], body="text",
        hops=[{"preflight": ok_pre(headers="*", methods="POST"), "response": ok_res()}])

SAFE_VALUES = {
    "Accept": ["*/*", "application/json", "text/html, application/xhtml+xml;q=0.9", "a\"b", "a(b)",
               "a:b", "a<b", "a>b", "a?b", "a@b", "a[b", "a\\b", "a]b", "a{b", "a}b", "a\x7fb",
               "a\x01b", "a\tb", "", "x" * 128, "x" * 129, "é"],
    "Accept-Language": ["en-US", "ko-KR,ko;q=0.9,en;q=0.8", "*", "en_US", "en/US", "en US",
                        "de-CH; q=0.5", "", "x" * 128, "x" * 129, "zh-Hant-TW", "en!", "en+"],
    "Content-Language": ["en", "en, ko", "en-US;q=1", "en'", "", "x" * 128, "x" * 129],
    "Range": ["bytes=0-", "bytes=0-99", "bytes=5-5", "bytes=10-5", "bytes=-500", "bytes=0-1,2-3",
              "bytes= 0-1", "bytes=0 -1", "Bytes=0-1", "bytes =0-1", "bytes=", "bytes=-",
              "bytes=0-99999999999999999999", "bytes=99999999999999999999-", "bytes=1-1 ",
              "items=0-1", "bytes=+1-2", "bytes=00-01"],
    "DPR": ["2", "1.5", "1.", ".5", "2x", "", "1.5.5", "10"],
    "Device-Memory": ["8", "0.5", "a", "1.25"],
    "Width": ["100", "1.5", "-1", "a", "0"],
    "Viewport-Width": ["800", "80 0", "8e2"],
    "RTT": ["50", "5.0", "x"],
    "Downlink": ["1.5", "10", "1,5"],
    "ECT": ["4g", "3g", "2g", "slow-2g", "5g", "4G", "offline", ""],
    "Save-Data": ["on", "ON", "On", "off", "on;", ""],
    "Intervention": ["<https://www.chromestatus.com/features/x>; level=\"warning\"", "x"],
    "Sec-CH-UA": ["\"x\""],
    "Lang": ["en"],
}
for name, values in SAFE_VALUES.items():
    for v in values:
        add("req", method="GET", headers=[[name, v]],
            hops=[{"preflight": ok_pre(headers="*"), "response": ok_res()}])

FORBIDDEN = [("Accept-Charset", "utf-8"), ("Accept-Encoding", "br"), ("Access-Control-Request-Headers", "x"),
             ("Access-Control-Request-Method", "PUT"), ("Connection", "close"), ("Content-Length", "999"),
             ("Cookie", "a=1"), ("Cookie2", "a=1"), ("Date", "x"), ("DNT", "1"), ("Expect", "x"),
             ("Host", "example.com"), ("Keep-Alive", "1"), ("Origin", "http://evil.test"),
             ("Referer", "http://evil.test/"), ("Set-Cookie", "a=1"), ("TE", "trailers"), ("Trailer", "x"),
             ("Transfer-Encoding", "chunked"), ("Upgrade", "h2c"), ("User-Agent", "corsguard"),
             ("Via", "x"), ("Proxy-Authorization", "x"), ("proxy-x", "1"), ("Sec-Fetch-Mode", "no-cors"),
             ("sec-x", "1"), ("X-HTTP-Method-Override", "TRACE"), ("X-HTTP-Method-Override", "PUT"),
             ("X-HTTP-Method", "connect"), ("X-Method-Override", "GET, track"), ("X-Method-Override", "trace2"),
             ("Keep-Alive2", "1"), ("Priority", "u=1"), ("Authorization", "Bearer x"), ("Content-Encoding", "gzip"),
             ("Cache-Control", "no-cache"), ("Pragma", "no-cache"), ("If-None-Match", "\"x\""),
             ("If-Modified-Since", "Tue, 01 Jan 2030 00:00:00 GMT"), ("Last-Event-ID", "1")]
for n, v in FORBIDDEN:
    for cred in ("same-origin", "include"):
        add("req", method="GET", headers=[[n, v]], credentials=cred,
            hops=[{"preflight": ok_pre(cred=cred, headers=n.lower()), "response": ok_res(cred=cred)}])

# names, values, combination
ODD = [[("X-A", "1"), ("x-a", "2")], [("X-B", "2"), ("X-A", "1")], [("x-z", "1"), ("X-a", "1"), ("x-M", "1")],
       [("Accept", "a"), ("Accept", "b")], [("Content-Type", "text/plain"), ("content-type", "text/html")],
       [("Accept", "x" * 100), ("Accept", "y" * 100)], [("X-A", " v ")], [("X-A", "\tv\t")],
       [("X-A", "")], [("X-A", "a\x00b")], [("X-A", "a\nb")], [("X-A", "a\rb")], [("X A", "1")],
       [("X:A", "1")], [("", "1")], [("X-Ä", "1")], [("X-A", "é")], [("X-A", "Ā")],
       [("Content-Type", " text/plain ")], [("Accept", "\x0bx")], [("X-A", "1"), ("Cookie", "a"), ("X-B", "2")]]
for hs in ODD:
    add("req", method="GET", headers=hs, hops=[{"preflight": ok_pre(headers="*"), "response": ok_res()}])

# repeated names: a Headers object combines them first, then fetch() checks
# the combined value (so a forbidden method anywhere drops the whole header)
for hs in ([["X-Method-Override", "GET, track"], ["X-Method-Override", "trace2"]],
           [["X-Method-Override", "trace2"], ["X-Method-Override", "GET, track"]],
           [["X-HTTP-Method", "trace2"], ["X-HTTP-Method", "connect"]],
           [["X-HTTP-Method-Override", "PUT"], ["X-HTTP-Method-Override", "PUT"]],
           [["Accept", "a"], ["Accept", ""]],
           [["Accept", ""], ["Accept", "a"]],
           [["Accept", ""], ["Accept", ""]],
           [["Content-Language", "en"], ["Content-Language", " "], ["Content-Language", "ko"]]):
    add("req", headers=hs, hops=[{"preflight": ok_pre(headers="*"), "response": ok_res()}])
# the 1024-byte budget for safelisted values (each value <= 128 bytes)
BUDGET_NAMES = [("Content-Type", None), ("Accept", "a"), ("Accept-Language", "e"), ("Content-Language", "e"), ("DPR", "1"),
                ("Width", "2"), ("Device-Memory", "3"), ("Viewport-Width", "4"), ("RTT", "5"), ("Downlink", "6")]
for total in (128, 1000, 1023, 1024, 1025, 1100, 1280):
    hs, left = [], total
    for name, ch in BUDGET_NAMES:
        if left <= 0:
            break
        n = min(128, left)
        if name == "Content-Type":
            if n < 10:
                continue
            v = "text/plain" if n == 10 else ("text/plain; a=" + "b" * (n - 14))[:n] if n >= 15 else "text/plain"
            v = v + ";" * (n - len(v))
        else:
            v = ch * n
        hs.append([name, v])
        left -= len(v)
    for extra in ([], [["X-Custom", "1"]]):
        add("req", method="POST", headers=hs + extra, body="text",
            hops=[{"preflight": ok_pre(headers="*", methods="POST"), "response": ok_res()}])
        add("req", method="POST", headers=list(reversed(hs)) + extra, body="text",
            hops=[{"preflight": ok_pre(headers="content-type, x-custom", methods="POST"), "response": ok_res()}])

for body in ("text", "urlencoded", "formdata", "blob:", "blob:text/plain", "blob:application/json",
             "blob:TEXT/PLAIN;charset=utf-8", "blob:image/png", "arraybuffer"):
    for m in ("POST", "PUT"):
        for hs in ([], [["Content-Type", "application/json"]]):
            add("req", method=m, body=body, headers=hs,
                hops=[{"preflight": ok_pre(headers="*", methods=m), "response": ok_res()}])
add("req", method="GET", body="text", hops=[{"response": ok_res()}])
add("req", method="HEAD", body="text", hops=[{"response": ok_res()}])

# ---------------------------------------------------------------- pre
ACAO = ["{A}", "*", None, "", "{A}/", "{B}", "null", "{A}, {A}", "{A} ", " {A}", "http://127.0.0.1",
        "HTTP://127.0.0.1:47801", "{A},*", "* ", "**", "{A}\t", "example.com", "http://", "http:",
        "https://*.example.com", "foo:bar", "x y", "\"{A}\"", "{A}é", "{A}#", "{A}?", "{A}/path",
        "http://127.0.0.1:47801:1", "http://[::1]", "chrome://x", "{A}\x01"]
for v in ACAO:
    for cred in CREDS:
        hs = [] if v is None else [["Access-Control-Allow-Origin", v]]
        if cred == "include":
            hs.append(["Access-Control-Allow-Credentials", "true"])
        add("pre", method="PUT", credentials=cred,
            hops=[{"preflight": ex(204, hs + [["Access-Control-Allow-Methods", "PUT"]]),
                   "response": ok_res(cred=cred)}])
# duplicated Allow-Origin lines
for pair in (["{A}", "{A}"], ["*", "*"], ["{A}", ""], ["", "{A}"], ["", ""], ["*", "{A}"]):
    add("pre", method="PUT", hops=[{"preflight": ex(204, [["Access-Control-Allow-Origin", pair[0]],
                                                         ["Access-Control-Allow-Origin", pair[1]],
                                                         ["Access-Control-Allow-Methods", "PUT"]]),
                                    "response": ok_res()}])
ACAC = [None, "true", "True", "TRUE", "1", "false", "", "true ", "true, true", "\"true\"", "yes"]
for v in ACAC:
    for acao in ("{A}", "*"):
        for cred in CREDS:
            hs = [["Access-Control-Allow-Origin", acao]]
            if v is not None:
                hs.append(["Access-Control-Allow-Credentials", v])
            add("pre", method="DELETE", credentials=cred,
                hops=[{"preflight": ex(204, hs + [["Access-Control-Allow-Methods", "DELETE"]]),
                       "response": ok_res(cred=cred)}])
for status in (200, 201, 204, 206, 299, 300, 304, 400, 401, 403, 404, 405, 418, 500, 503):
    for acao in ("{A}", None):
        hs = [] if acao is None else [["Access-Control-Allow-Origin", acao]]
        add("pre", method="PUT",
            hops=[{"preflight": ex(status, hs + [["Access-Control-Allow-Methods", "PUT"]]), "response": ok_res()}])
for status in (301, 302, 303, 307, 308):
    for acao in ("{A}", None):
        hs = [] if acao is None else [["Access-Control-Allow-Origin", acao]]
        add("pre", method="PUT",
            hops=[{"preflight": ex(status, hs + [["Access-Control-Allow-Methods", "PUT"], ["Location", "@B:1"]]),
                   "response": ok_res()},
                  {"preflight": ok_pre(methods="PUT"), "response": ok_res()}])
ACAM = [None, "PUT", "put", "Put", "*", "GET", "GET, PUT", "GET,PUT", " PUT ", "PUT,", ",PUT", ",,PUT,,",
        "PUT, *", "PU T", "\"PUT\"", "PUT;", "PUT/1", "", "PUT\t,\tGET", "get, post", "PATCH", "patch",
        "DELETE, PUT, PATCH", "PUT, PUT", "OPTIONS", "*, GET", "PUT,\"x,y\"", "PUT, \"x\"", "PUT;GET"]
for v in ACAM:
    for m in ("PUT", "put", "patch", "PATCH", "POST", "GET", "DELETE", "FOO"):
        for cred in ("same-origin", "include"):
            if R.random() < 0.55:
                continue
            hs = [["Access-Control-Allow-Origin", "{A}"]]
            if cred == "include":
                hs.append(["Access-Control-Allow-Credentials", "true"])
            if v is not None:
                hs.append(["Access-Control-Allow-Methods", v])
            # force a preflight for safelisted methods with an unsafe header
            rh = [["X-Force", "1"]] if m.upper() in ("GET", "POST") else []
            if rh:
                hs.append(["Access-Control-Allow-Headers", "x-force"])
            add("pre", method=m, headers=rh, credentials=cred,
                hops=[{"preflight": ex(204, hs), "response": ok_res(cred=cred)}])
# duplicated Allow-Methods lines
for pair in (["GET", "PUT"], ["", "PUT"], ["PUT", ""], ["P UT", "PUT"]):
    add("pre", method="PUT", hops=[{"preflight": ex(204, [["Access-Control-Allow-Origin", "{A}"],
                                                         ["Access-Control-Allow-Methods", pair[0]],
                                                         ["Access-Control-Allow-Methods", pair[1]]]),
                                    "response": ok_res()}])
ACAH = [None, "*", "x-a", "X-A", "x-a, x-b", "x-b, x-a", "x-a,x-b,authorization", "authorization", "*, authorization",
        "authorization, *", "x-a, *", "", " x-a ", "x-a,", ",x-a", "x-a x-b", "x-a;x-b", "\"x-a\"", "x-a, \"x-b\"",
        "content-type", "Content-Type", "x-*", "x-a,,x-b", "X-A, X-B, CONTENT-TYPE, AUTHORIZATION"]
REQ_HEADER_SETS = [[["X-A", "1"]], [["X-A", "1"], ["X-B", "2"]], [["X-B", "2"], ["X-A", "1"]],
                   [["Authorization", "Bearer t"]], [["Authorization", "Bearer t"], ["X-A", "1"]],
                   [["Content-Type", "application/json"]], [["Content-Type", "application/json"], ["X-A", "1"]],
                   [["X-C", "1"], ["X-A", "1"], ["X-B", "1"]], [["Accept", "x" * 200], ["X-A", "1"]],
                   [["Content-Type", "text/plain"], ["X-A", "1"]]]
for v in ACAH:
    for rh in REQ_HEADER_SETS:
        for cred in ("same-origin", "include"):
            if R.random() < 0.6:
                continue
            hs = [["Access-Control-Allow-Origin", "{A}"]]
            if cred == "include":
                hs.append(["Access-Control-Allow-Credentials", "true"])
            if v is not None:
                hs.append(["Access-Control-Allow-Headers", v])
            add("pre", method="POST", headers=rh, credentials=cred, body="text",
                hops=[{"preflight": ex(204, hs), "response": ok_res(cred=cred)}])
for v in ("*", "x-a", None):
    add("pre", method="PUT", headers=[["X-A", "1"]], credentials="include",
        hops=[{"preflight": ex(204, [["Access-Control-Allow-Origin", "{A}"], ["Access-Control-Allow-Credentials", "true"],
                                     ["Access-Control-Allow-Methods", "*"]] +
               ([["Access-Control-Allow-Headers", v]] if v else [])), "response": ok_res(cred="include")}])
# ordering of checks: everything wrong at once
add("pre", method="PUT", headers=[["X-A", "1"]], credentials="include",
    hops=[{"preflight": ex(500, [["Access-Control-Allow-Methods", "P UT"], ["Access-Control-Allow-Headers", "x a"]]),
           "response": ok_res()}])
add("pre", method="PUT", headers=[["X-A", "1"]],
    hops=[{"preflight": ex(500, [["Access-Control-Allow-Origin", "{A}"], ["Access-Control-Allow-Methods", "P UT"]]),
           "response": ok_res()}])
add("pre", method="PUT", headers=[["X-A", "1"]],
    hops=[{"preflight": ex(204, [["Access-Control-Allow-Origin", "{A}"], ["Access-Control-Allow-Methods", "P UT"],
                                 ["Access-Control-Allow-Headers", "x a"]]), "response": ok_res()}])
add("pre", method="PUT", headers=[["X-A", "1"]],
    hops=[{"preflight": ex(204, [["Access-Control-Allow-Origin", "{A}"], ["Access-Control-Allow-Headers", "x a"]]),
           "response": ok_res()}])
add("pre", method="PUT", headers=[["X-A", "1"]],
    hops=[{"preflight": ex(204, [["Access-Control-Allow-Origin", "{A}"]]), "response": ok_res()}])

# ---------------------------------------------------------------- res
for v in ACAO:
    for cred in CREDS:
        hs = [] if v is None else [["Access-Control-Allow-Origin", v]]
        if cred == "include":
            hs.append(["Access-Control-Allow-Credentials", "true"])
        add("res", method="GET", credentials=cred, hops=[{"response": ex(200, hs)}])
for v in ACAC:
    for acao in ("{A}", "*"):
        for cred in CREDS:
            hs = [["Access-Control-Allow-Origin", acao]]
            if v is not None:
                hs.append(["Access-Control-Allow-Credentials", v])
            add("res", method="GET", credentials=cred, hops=[{"response": ex(200, hs)}])
for pair in (["{A}", "{A}"], ["*", "*"], ["{A}", ""], ["", "{A}"], ["", ""]):
    add("res", hops=[{"response": ex(200, [["Access-Control-Allow-Origin", pair[0]], ["Access-Control-Allow-Origin", pair[1]]])}])
for status in (200, 201, 202, 203, 206, 300, 304, 400, 404, 410, 500, 503):
    for acao in ("*", None):
        add("res", hops=[{"response": ex(status, [] if acao is None else [["Access-Control-Allow-Origin", acao]])}])
RESP_HEADERS = [("Cache-Control", "no-store"), ("Content-Language", "en"), ("Content-Type", "text/plain"),
                ("Expires", "0"), ("Last-Modified", "Tue, 01 Jan 2030 00:00:00 GMT"), ("Pragma", "no-cache"),
                ("X-Total-Count", "5"), ("X-Request-Id", "abc"), ("ETag", "\"x\""), ("Link", "<a>; rel=next"),
                ("Set-Cookie", "a=1"), ("Set-Cookie2", "a=1"), ("Location", "/x"), ("Date", "x"),
                ("Server", "x"), ("WWW-Authenticate", "Basic"), ("Access-Control-Allow-Methods", "PUT"),
                ("X-Dup", "1"), ("X-Dup", "2"), ("Vary", "Origin"), ("Content-Disposition", "attachment"),
                ("Content-Range", "bytes 0-1/2"), ("Accept-Ranges", "bytes"), ("Retry-After", "1")]
EXPOSE = [None, "*", "X-Total-Count", "x-total-count", "X-Total-Count, X-Request-Id", "X-Total-Count,", ",X-Total-Count",
          "X-Total-Count X-Request-Id", "X-Total-Count; X-Request-Id", "\"X-Total-Count\"", "*, X-Total-Count",
          "X-Total-Count, *", "Set-Cookie", "set-cookie, x-request-id", "ETag, Link", "", " , ,", "X-Total-Count\t,\tETag",
          "x-dup", "Content-Length", "Date, Server", "x-total-count,,etag", "X-Total-Count, X-Request-Id, *",
          "Location", "Content-Disposition", "*,", "x-total-count , etag", "é", "X-Total-Count,é"]
for v in EXPOSE:
    for cred in CREDS:
        for k in range(2):
            pick = R.sample(RESP_HEADERS, R.randint(3, 10))
            if k == 0:
                pick = RESP_HEADERS
            hs = [["Access-Control-Allow-Origin", "{A}"]]
            if cred == "include":
                hs.append(["Access-Control-Allow-Credentials", "true"])
            if v is not None:
                hs.append(["Access-Control-Expose-Headers", v])
            hs.extend([list(h) for h in pick])
            add("res", credentials=cred, hops=[{"response": ex(200, hs)}])
for pair in (["X-Total-Count", "ETag"], ["X-Total-Count", "*"], ["", "ETag"], ["a b", "ETag"]):
    add("res", hops=[{"response": ex(200, [["Access-Control-Allow-Origin", "*"], ["Access-Control-Expose-Headers", pair[0]],
                                           ["Access-Control-Expose-Headers", pair[1]], ["X-Total-Count", "1"], ["ETag", "x"]])}])
# same-origin: no CORS at all
for m in ("GET", "POST", "PUT", "HEAD"):
    add("res", target="A", method=m, headers=[["X-A", "1"]], body="text" if m in ("POST", "PUT") else None,
        hops=[{"response": ex(200, [["X-Total-Count", "1"], ["Set-Cookie", "a=1"], ["ETag", "x"]])}])

# ---------------------------------------------------------------- redir
def redirect(status, to, acao="{A}", extra=()):
    hs = [["Location", to]]
    if acao is not None:
        hs.append(["Access-Control-Allow-Origin", acao])
    hs.extend(extra)
    return ex(status, hs)


for status in (301, 302, 303, 307, 308):
    for m in ("GET", "POST", "PUT", "HEAD"):
        for acao1 in ("{A}", None, "*"):
            for dest in ("B", "C", "A"):
                body = "text" if m in ("POST", "PUT") else None
                hs = [["Content-Type", "application/json"]] if (m == "POST" and R.random() < 0.5) else []
                final_acao = R.choice(["{A}", "*", "null"])
                add("redir", method=m, body=body, headers=hs,
                    hops=[{"preflight": ok_pre(methods=m, headers="*"), "response": redirect(status, "@%s:1" % dest, acao1)},
                          {"preflight": ex(204, [["Access-Control-Allow-Origin", R.choice(["{A}", "*", "null"])],
                                                 ["Access-Control-Allow-Methods", m], ["Access-Control-Allow-Headers", "*"]]),
                           "response": ex(200, [["Access-Control-Allow-Origin", final_acao]])}])
# same-origin first hop redirecting cross-origin, and back
for dest, back in (("B", None), ("C", None), ("B", "A"), ("B", "C")):
    for m, hs in (("GET", []), ("GET", [["X-A", "1"]]), ("PUT", [])):
        for final_acao in ("{A}", "*", "null", None):
            hops = [{"response": redirect(302 if m == "GET" else 307, "@%s:1" % dest, None)}]
            if back:
                hops.append({"preflight": ok_pre(methods=m, headers="*"), "response": redirect(307, "@%s:2" % back, "{A}")})
            hops.append({"preflight": ex(204, [["Access-Control-Allow-Origin", "{A}"], ["Access-Control-Allow-Methods", m],
                                               ["Access-Control-Allow-Headers", "*"]]),
                         "response": ex(200, [] if final_acao is None else [["Access-Control-Allow-Origin", final_acao]])})
            add("redir", target="A", method=m, headers=hs, hops=hops)
# credentials in Location, relative Location
for loc in ("http://u:p@127.0.0.1:{pB}/c/{id}/1", "http://u@127.0.0.1:{pB}/c/{id}/1", "http://:p@127.0.0.1:{pC}/c/{id}/1",
            "/c/{id}/1", "//127.0.0.1:{pC}/c/{id}/1", "1"):
    for cred in ("same-origin", "include"):
        c = add("redir", credentials=cred,
                hops=[{"response": redirect(302, "", "{A}", [["Access-Control-Allow-Credentials", "true"]])},
                      {"response": ok_res(cred=cred)}])
        loc_v = loc.replace("{id}", c["id"])
        for h in c["hops"][0]["response"]["headers"]:
            if h[0] == "Location":
                h[1] = loc_v
for start in ("A",):
    for loc in ("http://u:p@127.0.0.1:{pB}/c/{id}/1", "http://u:p@127.0.0.1:{pA}/c/{id}/1"):
        c = add("redir", target=start, hops=[{"response": redirect(302, "", None)}, {"response": ok_res()}])
        for h in c["hops"][0]["response"]["headers"]:
            if h[0] == "Location":
                h[1] = loc.replace("{id}", c["id"])
# headers that do not survive a redirect: Authorization leaves on a
# cross-origin hop (Fetch step 13); Chromium drops the client hints whose
# permissions policy is 'self' once the target is not the page's origin
DROP_SETS = [
    [["Authorization", "Bearer t"]],
    [["Authorization", "Bearer t"], ["X-A", "1"]],
    [["DPR", "x"], ["Width", "x"], ["Viewport-Width", "x"], ["Device-Memory", "x"]],
    [["RTT", "x"], ["Downlink", "x"], ["ECT", "x"], ["Save-Data", "x"]],
    [["DPR", "2"], ["ECT", "4g"], ["Authorization", "Basic eA=="]],
]
for page in ("A", "null", "E"):
    for start, chain in (("B", "BB"), ("B", "CA"), ("B", "AB"), ("A", "AB"), ("A", "BA"), ("A", "AA"), ("E", "EB")):
        if page != "E" and "E" in start + chain:
            continue
        for hs in DROP_SETS:
            hops = []
            for k, dest in enumerate(chain):
                hops.append({"preflight": ok_pre(page=page, methods="PUT", headers="*"),
                             "response": redirect(307, "@%s:%d" % (dest, k + 1), origin_for(page))})
            hops.append({"preflight": ok_pre(page=page, methods="PUT", headers="*"), "response": ok_res(page=page)})
            add("redir", page=page, target=start, method=R.choice(["GET", "PUT"]), headers=hs, hops=hops)
# redirect chains of length 3 and a redirect loop to the limit
for _ in range(60):
    n = R.randint(2, 4)
    hops = []
    m = R.choice(["GET", "POST", "PUT", "DELETE"])
    cred = R.choice(CREDS)
    for k in range(n - 1):
        dest = R.choice("ABC")
        hops.append({"preflight": ok_pre(cred=cred, methods=m, headers="*") if R.random() < 0.8 else
                     ex(204, [["Access-Control-Allow-Origin", R.choice(["*", "null", "{A}"])], ["Access-Control-Allow-Methods", m]]),
                     "response": redirect(R.choice([301, 302, 303, 307, 308]), "@%s:%d" % (dest, k + 1),
                                          R.choice(["{A}", "*", "null", None]),
                                          [["Access-Control-Allow-Credentials", "true"]] if R.random() < 0.6 else [])})
    hops.append({"preflight": ex(204, [["Access-Control-Allow-Origin", R.choice(["*", "null", "{A}"])],
                                       ["Access-Control-Allow-Methods", m], ["Access-Control-Allow-Credentials", "true"]]),
                 "response": ex(200, [["Access-Control-Allow-Origin", R.choice(["*", "null", "{A}"])],
                                      ["Access-Control-Allow-Credentials", "true"]])})
    add("redir", target=R.choice("AB"), method=m, credentials=cred, body="text" if m in ("POST", "PUT") else None,
        headers=[["X-A", "1"]] if R.random() < 0.3 else [], hops=hops)
for n in (20, 21):
    hops = [{"response": redirect(302, "@B:%d" % (k + 1), "*")} for k in range(n)]
    hops.append({"response": ok_res()})
    add("redir", hops=hops)

# ---------------------------------------------------------------- null
for acao in ("null", "*", "{A}", None, "NULL", "null ", "null, null"):
    for m, hs in (("GET", []), ("PUT", []), ("GET", [["X-A", "1"]])):
        for cred in ("same-origin", "include"):
            pre_hs = [["Access-Control-Allow-Methods", "PUT"], ["Access-Control-Allow-Headers", "x-a"]]
            if acao is not None:
                pre_hs.append(["Access-Control-Allow-Origin", acao])
            if cred == "include":
                pre_hs.append(["Access-Control-Allow-Credentials", "true"])
            res_hs = [[k, v] for k, v in pre_hs if k != "Access-Control-Allow-Methods" and k != "Access-Control-Allow-Headers"]
            add("null", page="null", method=m, headers=hs, credentials=cred,
                hops=[{"preflight": ex(204, pre_hs), "response": ex(200, res_hs)}])
add("null", page="null", target="A", hops=[{"response": ex(200, [])}])
add("null", page="null", target="A", hops=[{"response": ex(200, [["Access-Control-Allow-Origin", "null"]])}])

# ---------------------------------------------------------------- lna
for page in ("D", "D+"):
    for target in ("B", "D"):
        for m, hs in (("GET", []), ("PUT", []), ("GET", [["X-A", "1"]])):
            for acao in ("{D}", None):
                pre = ex(204, ([["Access-Control-Allow-Origin", acao]] if acao else []) +
                         [["Access-Control-Allow-Methods", "PUT"], ["Access-Control-Allow-Headers", "x-a"]])
                add("lna", page=page, target=target, method=m, headers=hs,
                    hops=[{"preflight": pre, "response": ex(200, [["Access-Control-Allow-Origin", acao]] if acao else [])}])
    # public page redirected onto loopback
    add("lna", page=page, target="D", hops=[{"response": redirect(302, "@B:1", None)},
                                             {"response": ex(200, [["Access-Control-Allow-Origin", "*"]])}])

# an insecure public page (http://public.test) reaching loopback, and itself
for target in ("B", "E"):
    for m, hs in (("GET", []), ("PUT", [])):
        add("lna", page="E", target=target, method=m, headers=hs,
            hops=[{"preflight": ok_pre(page="E", methods="PUT"), "response": ok_res(page="E")}])
add("lna", page="E", target="E", hops=[{"response": redirect(302, "@B:1", None)}, {"response": ok_res(page="E")}])

# ---------------------------------------------------------------- cache
MAXAGE = [None, "0", "1", "5", "600", "7200", "86400", "-1", "-0", "+5", "5.5", "5s", " 5", "05", "", "abc",
          "99999999999999999999", "9223372036854775807", "-9223372036854775808", "0x10", "5, 10", "1e3"]
for v in MAXAGE:
    hs = [["Access-Control-Allow-Origin", "{A}"], ["Access-Control-Allow-Methods", "PUT"]]
    if v is not None:
        hs.append(["Access-Control-Max-Age", v])
    add("cache", method="PUT", hops=[{"preflight": ex(204, hs), "response": ok_res()}],
        second={"method": "PUT", "headers": [], "credentials": "same-origin", "body": None})
SECONDS = [
    ("PUT", [], "same-origin", {"method": "PUT", "headers": [], "credentials": "include"}, "PUT", None, False),
    ("PUT", [], "include", {"method": "PUT", "headers": [], "credentials": "same-origin"}, "PUT", None, True),
    ("PUT", [], "same-origin", {"method": "DELETE", "headers": [], "credentials": "same-origin"}, "PUT", None, False),
    ("PUT", [], "same-origin", {"method": "DELETE", "headers": [], "credentials": "same-origin"}, "PUT, DELETE", None, False),
    ("PUT", [], "same-origin", {"method": "DELETE", "headers": [], "credentials": "same-origin"}, "*", None, False),
    ("PUT", [["X-A", "1"]], "same-origin", {"method": "PUT", "headers": [["X-B", "1"]], "credentials": "same-origin"}, "PUT", "x-a", False),
    ("PUT", [["X-A", "1"]], "same-origin", {"method": "PUT", "headers": [["X-B", "1"]], "credentials": "same-origin"}, "PUT", "x-a, x-b", False),
    ("PUT", [["X-A", "1"]], "same-origin", {"method": "PUT", "headers": [["X-B", "1"]], "credentials": "same-origin"}, "PUT", "*", False),
    ("PUT", [["X-A", "1"]], "same-origin", {"method": "PUT", "headers": [["Authorization", "x"]], "credentials": "same-origin"}, "PUT", "*", False),
    ("PUT", [], "same-origin", {"method": "GET", "headers": [["X-A", "1"]], "credentials": "same-origin"}, "PUT", "x-a", False),
    ("PUT", [], "same-origin", {"method": "put", "headers": [], "credentials": "same-origin"}, "PUT", None, False),
    ("patch", [], "same-origin", {"method": "patch", "headers": [], "credentials": "same-origin"}, "patch", None, False),
]
for m, hs, cred, second, acam, acah, include_pre in SECONDS:
    for cred_pre in ((cred,) if not include_pre else ("include",)):
        pre = [["Access-Control-Allow-Origin", "{A}"], ["Access-Control-Allow-Methods", acam], ["Access-Control-Allow-Credentials", "true"]]
        if acah:
            pre.append(["Access-Control-Allow-Headers", acah])
        second = dict(second, body=None)
        add("cache", method=m, headers=hs, credentials=cred_pre,
            hops=[{"preflight": ex(204, pre),
                   "response": ex(200, [["Access-Control-Allow-Origin", "{A}"], ["Access-Control-Allow-Credentials", "true"]])}],
            second=second)
# a failed preflight is not cached; a failing actual response does not evict
add("cache", method="PUT", hops=[{"preflight": ex(204, [["Access-Control-Allow-Origin", "{A}"]]), "response": ok_res()}],
    second={"method": "PUT", "headers": [], "credentials": "same-origin", "body": None})
add("cache", method="PUT", hops=[{"preflight": ok_pre(methods="PUT"), "response": ex(200, [])}],
    second={"method": "PUT", "headers": [], "credentials": "same-origin", "body": None})

# ---------------------------------------------------------------- rand
ALL_REQ_HEADERS = ([[n, v] for n, vs in SAFE_VALUES.items() for v in vs] +
                   [list(x) for x in FORBIDDEN] + [["X-A", "1"], ["X-B", "2"], ["x-a", "3"], ["Authorization", "Bearer t"],
                                                   ["X-Requested-With", "XMLHttpRequest"]] + [["Content-Type", c] for c in CT[:12]])
RAND_ACAO = ["*", "null", "{B}", "{A}/", "", "{A}, {A}", "http://localhost:47801", "{A} ", "*, {A}", "example.com"]
RAND_METHODS = ["GET", "POST", "PUT", "DELETE", "PATCH", "patch", "HEAD", "OPTIONS", "get", "post", "Put", "FOO", "propfind"]


def rand_case(R):
    page = R.choice(["A", "A", "A", "null", "D+"])
    m = R.choice(RAND_METHODS)
    cred = R.choice(CREDS)
    hs = R.sample(ALL_REQ_HEADERS, R.choice([0, 0, 1, 1, 2, 3, 4]))
    body = R.choice([None, "text", "urlencoded", "formdata", "blob:application/json", "blob:text/plain", "arraybuffer"]) \
        if m.upper() not in ("GET", "HEAD") else None
    org = origin_for(page)

    def resp_headers(pre, final=True):
        hs_ = []
        r = R.random()
        if r < 0.6:
            hs_.append(["Access-Control-Allow-Origin", org])
        elif r < 0.8:
            hs_.append(["Access-Control-Allow-Origin", "*"])
        elif r < 0.92:
            hs_.append(["Access-Control-Allow-Origin", R.choice(RAND_ACAO)])
        if R.random() < (0.6 if cred == "include" else 0.2):
            hs_.append(["Access-Control-Allow-Credentials", R.choice(["true", "true", "True", "", "true, true"])])
        if pre:
            if R.random() < 0.8:
                hs_.append(["Access-Control-Allow-Methods", R.choice([m, m.upper(), "*", "GET, POST", "PUT, DELETE, PATCH", m + ", *",
                                                                     "GET,PUT,POST,DELETE,PATCH,OPTIONS", "P UT"])])
            if R.random() < 0.7:
                names = sorted({h[0].lower() for h in hs})
                hs_.append(["Access-Control-Allow-Headers", R.choice(["*", ", ".join(names), ", ".join(names[:-1]), "x-a",
                                                                     "*, authorization", "x-a x-b", ",".join(n.upper() for n in names)])])
            if R.random() < 0.2:
                hs_.append(["Access-Control-Max-Age", R.choice(["0", "10", "-1", "x"])])
        elif final:
            if R.random() < 0.4:
                hs_.append(["Access-Control-Expose-Headers", R.choice(["*", "X-Total-Count", "X-Total-Count, ETag", "etag", "x y", "*,set-cookie"])])
            hs_.extend(R.sample([["X-Total-Count", "1"], ["ETag", "x"], ["Content-Type", "text/plain"],
                                 ["Set-Cookie", "a=1"], ["Cache-Control", "no-store"], ["Content-Language", "en"]], R.randint(0, 3)))
        return hs_

    hops = []
    n = R.choice([1, 1, 1, 1, 2, 2, 3])
    targets = [R.choice(["B", "B", "B", "A", "C"]) if page == "A" else "B"]
    for k in range(n):
        last = k == n - 1
        if last:
            resp = ex(R.choice([200, 200, 200, 201, 204, 404, 500]), resp_headers(False))
        else:
            nxt = R.choice("ABC")
            targets.append(nxt)
            resp = ex(R.choice([301, 302, 303, 307, 308]), [["Location", "@%s:%d" % (nxt, k + 1)]] + resp_headers(False, False))
        hops.append({"preflight": ex(R.choice([200, 204, 204, 204, 404, 302]),
                                     resp_headers(True) + ([["Location", "@B:9"]] if R.random() < 0.1 else [])),
                     "response": resp})
    return dict(page=page, target=targets[0], method=m, headers=hs, credentials=cred, body=body, hops=hops)


RAND_COUNT = int(sys.argv[3]) if len(sys.argv) > 3 else 1600
if len(sys.argv) > 2:
    # Fresh corpus for verify-full: random cases only, another seed.
    cases.clear()
    R.seed(int(sys.argv[2]))
for _ in range(RAND_COUNT):
    add("rand", **rand_case(R))

with open(sys.argv[1], "w", encoding="utf-8") as f:
    for c in cases:
        f.write(json.dumps(c, ensure_ascii=False, separators=(",", ":")) + "\n")
print(f"corsguard corpus: {len(cases)} cases", file=sys.stderr)
