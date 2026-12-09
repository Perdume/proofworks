#!/usr/bin/env python3
"""Generate the cspguard oracle cases (deterministic).

    python3 -I gen.py [OUT]      default OUT: ../../crates/cspguard/tests/data/cases.jsonl

Each line is one case: a document URL, its policies (CSP headers, report-only
headers, <meta> contents) and one load to try (a request, inline code, eval,
or being framed). oracle.js runs every case in Chromium and records what
happened; crates/cspguard/tests/oracle.rs runs the same cases through the
engine and requires the same outcome.

Groups (the number after each is the case count):
  match     source expressions against URLs, per directive and fallback
  self      'self' from different document origins, renderer and browser
  inline    inline script/style/attributes/javascript: URLs, nonces, hashes,
            'unsafe-inline', 'unsafe-hashes', 'strict-dynamic'
  external  external scripts with nonce, integrity, 'strict-dynamic'
  eval      eval() and WebAssembly
  multi     several policies (comma, header + meta, report-only)
  parse     policy text quirks (duplicates, invalid names and values, ...)
  upgrade   upgrade-insecure-requests
  misc      workers, websockets, base-uri, form-action, redirects,
            frame-ancestors, object about:
  extra     nonces on stylesheets, nonce whitespace and case, attribute
            hashes with 'unsafe-hashes', blob: and data: workers and scripts
  steps     which URL each policy sees: report-only policies before
            upgrade-insecure-requests, fetch()/sendBeacon() checked before and
            after it, XMLHttpRequest/EventSource/WebSocket, <object>/<embed>
            documents (object-src, then frame-src), redirects
  media     <video> loads, which Chromium checks like fetch(): before and
            after upgrade-insecure-requests

A redirect never meets an enforced upgrade-insecure-requests: the oracle's
redirects are Playwright responses, which Chromium follows without the
upgrade the network stack would apply.
"""
import base64
import hashlib
import json
import os
import random
import sys

R = random.Random(20261209)
CASES = []


def add(group, page, load, csp=(), ro=(), meta=()):
    case = {"id": len(CASES), "group": group, "page": page, "csp": list(csp), "ro": list(ro), "meta": list(meta), "load": load}
    CASES.append(case)


def tag(url):
    """Make every network URL unique per case so the oracle can tell which
    request was made (CSP ignores the query)."""
    if url.startswith(("http:", "https:")):
        return url + ("&" if "?" in url else "?") + "c=%d" % len(CASES)
    return url


def b64(d):
    return base64.b64encode(d).decode()


def hsrc(alg, text, form="std"):
    d = getattr(hashlib, alg)(text.encode()).digest()
    v = b64(d)
    if form == "url":
        v = v.replace("+", "-").replace("/", "_")
    elif form == "nopad":
        v = v.rstrip("=")
    elif form == "urlnopad":
        v = v.replace("+", "-").replace("/", "_").rstrip("=")
    name = {"sha256": "sha256", "sha384": "sha384", "sha512": "sha512"}[alg]
    return "'%s-%s'" % (name, v)


# ---------------------------------------------------------------------------
# Building blocks.
# ---------------------------------------------------------------------------
PAGES = [
    "http://a.test/p",
    "http://a.test:8000/p",
    "https://a.test/p",
    "https://a.test:8443/p",
    "http://sub.a.test/p",
    "http://127.0.0.1:8000/p",
    "http://localhost/p",
]
HOSTS = ["a.test", "sub.a.test", "x.sub.a.test", "b.test", "a.test.b.test", "127.0.0.1", "localhost", "aa.test"]
PORTS = ["", ":8000", ":8443", ":80", ":443", ":81", ":0080"]
PATHS = ["/", "/r/x.js", "/r/", "/R/x.js", "/r/x%2Ejs", "/%72/x.js", "/r/sub/x.js", "/r/x.js/", "/r;x/y", "/~u/x", "/r/%C3%A9.js", "/r/%E9.js", "/r/a%2Fb.js", "/r//x.js"]

SRC_HOSTS = ["*", "*.a.test", "*.test", "a.test", "sub.a.test", "b.test", "127.0.0.1", "localhost", "A.Test", "a.test.", "*a.test", "a.*.test", "*.sub.a.test", "test"]
SRC_PORTS = ["", "", "", ":*", ":80", ":443", ":8000", ":8443", ":081", ":0443", ":65537", ":99999"]
SRC_PATHS = ["", "", "", "/", "/r/", "/r", "/r/x.js", "/R/", "/%72/", "/r/x%2Ejs", "/r/sub/", "/r?q", "/r/#f", "/r/x.js/", "/r/%C3%A9.js", "/r/%E9.js", "/r/a/", "/r/a%2Fb.js", "/r//"]
SRC_SCHEMES = ["", "", "", "http://", "https://", "ws://", "wss://", "HTTP://", "data://"]
KEYWORDS = ["'self'", "*", "'none'", "data:", "blob:", "https:", "http:", "ws:", "wss:", "HTTPS:", "self", "'unsafe-inline'", "a.test:", "*:*", "*:8000", "'SELF'"]


def target_url(kind, page):
    secure_page = page.startswith("https:")
    if kind == "connect" and R.random() < 0.25:
        scheme = R.choice(["wss"] if secure_page else ["ws", "wss"])
    else:
        scheme = "https" if secure_page or R.random() < 0.45 else "http"
    host = R.choice(HOSTS)
    port = R.choice(PORTS)
    if scheme in ("ws", "wss"):
        return "%s://%s%s/sock" % (scheme, host, port)
    return tag("%s://%s%s%s" % (scheme, host, port, R.choice(PATHS)))


def related_expression(url):
    """An expression derived from the URL with some parts changed, so the
    corpus has close calls on both sides."""
    scheme, rest = url.split("://", 1)
    hostport = rest.split("/", 1)[0]
    path = "/" + rest.split("/", 1)[1].split("?")[0] if "/" in rest else ""
    host, _, port = hostport.partition(":")
    s = R.choice([scheme + "://", "", "", "http://", "https://", "ws://"])
    h = R.choice([host, host, "*." + host.split(".", 1)[-1] if "." in host else "*", "*", host.upper()])
    p = R.choice(["", "", ":" + port if port else "", ":*", ":80", ":443"])
    pa = R.choice(["", "", path, path.rsplit("/", 1)[0] + "/", "/r/", path.upper()])
    return s + h + p + pa


def random_expression():
    if R.random() < 0.22:
        return R.choice(KEYWORDS)
    return R.choice(SRC_SCHEMES) + R.choice(SRC_HOSTS) + R.choice(SRC_PORTS) + R.choice(SRC_PATHS)


def source_list(url):
    n = R.choice([1, 1, 2, 2, 3])
    out = []
    for _ in range(n):
        out.append(related_expression(url) if R.random() < 0.55 and "://" in url else random_expression())
    return " ".join(out)


# kind -> (specific directive, other directives in its fallback chain)
FALLBACK = {
    "script": ["script-src-elem", "script-src", "default-src"],
    "img": ["img-src", "default-src"],
    "connect": ["connect-src", "default-src"],
    "frame": ["frame-src", "child-src", "default-src"],
    "style": ["style-src-elem", "style-src", "default-src"],
    "font": ["font-src", "default-src"],
    "media": ["media-src", "default-src"],
    "object": ["object-src", "default-src"],
}


def policy_for(kind, lst):
    chain = FALLBACK[kind]
    where = R.choice(chain)
    parts = ["%s %s" % (where, lst)]
    # Sometimes add an earlier directive of the chain that is absent, or a
    # later one that must not be consulted.
    if R.random() < 0.3:
        other = R.choice(chain)
        if other != where:
            parts.append("%s %s" % (other, R.choice(["'none'", "*", "'self'", "https:", random_expression()])))
    R.shuffle(parts)
    return "; ".join(parts)


# ---------------------------------------------------------------------------
# Groups.
# ---------------------------------------------------------------------------
def group_match(n):
    kinds = ["script", "script", "img", "img", "connect", "frame", "frame", "style", "font", "media", "object"]
    for _ in range(n):
        kind = R.choice(kinds)
        page = R.choice(PAGES)
        if R.random() < 0.06 and kind in ("img", "script", "media", "font", "style"):
            url = R.choice(["data:,x", "data:image/png;base64,iVBORw0KGgo=", "blob:"])
        else:
            url = target_url(kind, page)
        lst = source_list(url)
        add("match", page, {"kind": kind, "url": url}, csp=[policy_for(kind, lst)])


def group_self(n):
    kinds = ["script", "img", "frame", "connect"]
    for _ in range(n):
        kind = R.choice(kinds)
        page = R.choice(PAGES)
        origin = page.rsplit("/", 1)[0]
        scheme, hp = origin.split("://")
        host = hp.split(":")[0]
        tscheme = R.choice(["http", "https", "https"] if not page.startswith("https") else ["https"])
        if kind == "connect" and R.random() < 0.4:
            tscheme = R.choice(["ws", "wss"] if not page.startswith("https") else ["wss"])
        tport = R.choice(["", ":8000", ":8443", ":80", ":443", hp[len(host):]])
        thost = host if R.random() < 0.8 else R.choice(HOSTS)
        url = "%s://%s%s/r/x.js" % (tscheme, thost, tport)
        if tscheme.startswith("http"):
            url = tag(url)
        else:
            url = "%s://%s%s/sock" % (tscheme, thost, tport)
        lst = R.choice(["'self'", "'self'", "'self' https:", "'self' http://" + host, "'self' 'none'"])
        add("self", page, {"kind": kind, "url": url}, csp=[policy_for(kind, lst)])


INLINE_KINDS = ["inline-script", "inline-script", "inline-style", "script-attr", "style-attr", "javascript-url"]
CONTENT = {
    "inline-script": ["window.__ran=1", "\n  window.__ran = 1;\n", "window.__ran=1 // é"],
    "inline-style": ["#probe{color:rgb(1, 2, 3)}", "\n#probe { color: rgb(1, 2, 3) }\n"],
    "script-attr": ["window.__ran=1", "window.__ran = 1"],
    "style-attr": ["color:rgb(1, 2, 3)", "color: rgb(1, 2, 3);"],
    "javascript-url": ["window.__ran=1"],
}


def inline_list(kind, content, nonce):
    toks = []
    hashed = content if kind != "javascript-url" else R.choice([content, "javascript:" + content])
    for _ in range(R.choice([1, 2, 2, 3, 4])):
        r = R.random()
        if r < 0.2:
            toks.append("'unsafe-inline'")
        elif r < 0.32:
            toks.append("'nonce-%s'" % R.choice([nonce, nonce, "other123"]))
        elif r < 0.5:
            toks.append(hsrc(R.choice(["sha256", "sha256", "sha384", "sha512"]), hashed, R.choice(["std", "std", "url", "nopad", "urlnopad"])))
        elif r < 0.55:
            toks.append(hsrc("sha256", hashed + " "))
        elif r < 0.68:
            toks.append("'unsafe-hashes'")
        elif r < 0.8:
            toks.append("'strict-dynamic'")
        elif r < 0.86:
            toks.append("'self'")
        elif r < 0.9:
            toks.append("'none'")
        else:
            toks.append(R.choice(["*", "'unsafe-eval'", "'report-sample'", "https:", "'sha-256-" + b64(hashlib.sha256(hashed.encode()).digest()) + "'"]))
    return " ".join(toks)


def group_inline(n):
    for _ in range(n):
        kind = R.choice(INLINE_KINDS)
        content = R.choice(CONTENT[kind])
        nonce = R.choice(["abc123", "r4nd0mNonce", "n+/="])
        lst = inline_list(kind, content, nonce)
        script = kind in ("inline-script", "script-attr", "javascript-url")
        chain = {
            "inline-script": ["script-src-elem", "script-src", "default-src"],
            "javascript-url": ["script-src-elem", "script-src", "default-src"],
            "script-attr": ["script-src-attr", "script-src", "default-src"],
            "inline-style": ["style-src-elem", "style-src", "default-src"],
            "style-attr": ["style-src-attr", "style-src", "default-src"],
        }[kind]
        where = R.choice(chain)
        parts = ["%s %s" % (where, lst)]
        if R.random() < 0.3:
            o = R.choice(chain + (["style-src"] if script else ["script-src"]))
            if o != where:
                parts.append("%s %s" % (o, R.choice(["'none'", "'unsafe-inline'", "'self'", "'strict-dynamic'"])))
        load = {"kind": kind, "content": content}
        if kind in ("inline-script", "inline-style"):
            load["nonce"] = R.choice([nonce, nonce, "", "zzz"])
            if kind == "inline-script":
                load["dynamic"] = R.random() < 0.3
                if R.random() < 0.1:
                    load["attrs"] = R.choice([' data-x="<script"', ' title="a<STYLE b"', ' data-y="<link>"', ' data-z="safe"'])
        add("inline", R.choice(PAGES[:3]), load, csp=["; ".join(parts)])


def group_external(n):
    for _ in range(n):
        page = R.choice(PAGES[:4])
        url = tag(R.choice(["https://cdn.test/app.js", "https://a.test/r/x.js", page.rsplit("/", 1)[0] + "/r/x.js"]))
        body = "window.__ran=1"
        toks = []
        for _ in range(R.choice([1, 2, 3])):
            r = R.random()
            if r < 0.3:
                toks.append("'nonce-abc123'")
            elif r < 0.5:
                toks.append("'strict-dynamic'")
            elif r < 0.65:
                toks.append(R.choice(["https://cdn.test", "'self'", "*", "https:"]))
            elif r < 0.8:
                toks.append(hsrc(R.choice(["sha256", "sha384"]), body))
            else:
                toks.append(R.choice(["'unsafe-inline'", "'none'", "'sha256-" + b64(b"x" * 32) + "'"]))
        where = R.choice(["script-src", "script-src-elem", "default-src"])
        load = {"kind": "script", "url": url, "nonce": R.choice(["abc123", "", "nope"]), "dynamic": R.random() < 0.4}
        if R.random() < 0.35:
            sri = [hsrc("sha256", body)[1:-1], hsrc("sha384", body)[1:-1], "sha256-" + b64(b"y" * 32)]
            load["integrity"] = " ".join(R.sample(sri, R.choice([1, 1, 2])))
        add("external", page, load, csp=["%s %s" % (where, " ".join(toks))])


def group_eval(n):
    for _ in range(n):
        kind = R.choice(["eval", "eval", "wasm"])
        toks = R.sample(["'unsafe-eval'", "'wasm-unsafe-eval'", "'wasm-eval'", "'self'", "'unsafe-inline'", "'strict-dynamic'", "'nonce-abc'", "'trusted-types-eval'"], R.choice([1, 1, 2, 3]))
        where = R.choice(["script-src", "default-src", "script-src-elem", "script-src-attr", "img-src"])
        parts = ["%s %s" % (where, " ".join(toks))]
        if R.random() < 0.3:
            parts.append(R.choice(["script-src 'self'", "default-src 'unsafe-eval'", "require-trusted-types-for 'script'"]))
        add("eval", R.choice(PAGES[:3]), {"kind": kind}, csp=["; ".join(parts)])


def group_multi(n):
    kinds = ["script", "img", "connect", "frame", "inline-script", "eval"]
    for _ in range(n):
        kind = R.choice(kinds)
        page = R.choice(PAGES[:4])
        load = {"kind": kind}
        if kind in ("inline-script",):
            load["content"] = "window.__ran=1"
            k = "script"
        elif kind == "eval":
            k = "script"
        else:
            load["url"] = target_url(kind, page)
            k = kind
        def one():
            if kind == "eval":
                return R.choice(["script-src 'unsafe-eval'", "default-src 'self'", "script-src 'self'", "img-src *"])
            if kind == "inline-script":
                return R.choice(["script-src 'unsafe-inline'", "default-src 'self'", "script-src 'nonce-x'", "img-src *", "script-src 'unsafe-inline' 'strict-dynamic'"])
            lst = source_list(load["url"])
            return policy_for(k, lst)
        csp, ro, meta = [], [], []
        for _ in range(R.choice([2, 2, 3])):
            r = R.random()
            if r < 0.35:
                csp.append(one())
            elif r < 0.55:
                csp.append(one() + ", " + one())
            elif r < 0.8:
                ro.append(one())
            else:
                meta.append(one() if R.random() < 0.7 else one() + ", " + one())
        add("multi", page, load, csp=csp, ro=ro, meta=meta)


PARSE_POLICIES = [
    "IMG-SRC 'none'",
    "img-src 'none'; img-src *",
    "img-src é.test; img-src *",
    "img-src https://é.test",
    "img-src\t'none'",
    "img-src\x0c'none'",
    "img-src 'none' https:",
    "img-src 'none' 'report-sample'",
    "img-src",
    "img-src ;",
    "img_src 'none'",
    "img-src 'none' default-src *",
    "image-src 'none'",
    "img-src 'self' https://*.a.test:*/r/?x",
    "img-src a.test:",
    "img-src a.test.",
    "img-src 'nonce-a' 'sha256-abc'",
    "img-src *;; ;",
    "  img-src   'none'  ",
    "default-src 'none'; img-src",
    "img-src https: 'unsafe-inline'",
    "img-src 'NONE'",
    "img-src ''",
    "img-src https://a.test:80:80",
    "img-src https://a.test/r/;",
    "img-src http://*",
    "img-src *://a.test",
    "img-src //a.test",
    "img-src http:/a.test",
    "img-src a.test:*",
    "img-src a.test:-1",
    "img-src a.test:2147483648",
    "img-src a.test:2147483647",
    "img-src xn--ls8h.test b.test",
    "img-src 1.2.3.4 127.0.0.1",
    "img-src [::1]",
    "img-src a_b.test b.test",
    "sandbox allow-scripts; img-src *",
    "frame-ancestors 'none'; img-src 'none'",
    "report-uri /r; img-src 'none'",
    "upgrade-insecure-requests; img-src 'none'",
]


def group_parse(n):
    pages = PAGES[:3]
    for pol in PARSE_POLICIES:
        for host in ["a.test", "b.test", "xn--ls8h.test", "127.0.0.1"]:
            for deliver in ["csp", "meta", "ro"]:
                if any(ord(c) > 126 or ord(c) < 32 and c not in "\t" for c in pol) and deliver != "meta":
                    continue
                page = R.choice(pages)
                url = tag("%s://%s/r/x.png" % ("https" if page.startswith("https") else R.choice(["http", "https"]), host))
                kw = {deliver: [pol]}
                add("parse", page, {"kind": "img", "url": url}, **kw)
    left = n - len([c for c in CASES if c["group"] == "parse"])
    for _ in range(max(0, left)):
        page = R.choice(pages)
        url = target_url("img", page)
        pol = R.choice(PARSE_POLICIES) + "; " + policy_for("img", source_list(url))
        add("parse", page, {"kind": "img", "url": url}, **{R.choice(["csp", "meta"]): [pol]})


def group_upgrade(n):
    for _ in range(n):
        page = R.choice(["http://a.test/p", "http://a.test:8000/p"])
        kind = R.choice(["img", "script", "connect", "frame"])
        url = R.choice(["http://b.test/r/x.js", "http://b.test:8000/r/x.js", "http://b.test:80/r/", "http://127.0.0.1:8000/r/x.js", "http://localhost/r/x.js", "http://a.test/r/x.js"])
        if kind == "connect" and R.random() < 0.3:
            url = R.choice(["ws://b.test/sock", "ws://b.test:8000/sock"])
        else:
            url = tag(url)
        lst = R.choice(["https://b.test", "http://b.test", "https://b.test:8000", "b.test", "'self'", "https:", "http:", "wss:", "ws:", "http://b.test:8000"])
        pol = policy_for(kind, lst)
        where = R.random()
        if where < 0.5:
            csp = ["upgrade-insecure-requests; " + pol]
            ro = []
        elif where < 0.75:
            csp = [pol, "upgrade-insecure-requests"]
            ro = []
        else:
            csp = [pol]
            ro = ["upgrade-insecure-requests"]
        add("upgrade", page, {"kind": kind, "url": url}, csp=csp, ro=ro)


def group_misc(n_each):
    # Workers: same-origin, data:, blob:.
    for _ in range(n_each):
        page = R.choice(PAGES[:4])
        origin = page.rsplit("/", 1)[0]
        url = R.choice([tag(origin + "/r/w.js"), tag(origin + "/w/w.js"), "data:text/javascript,1", "blob:"])
        toks = R.sample(["'self'", "'strict-dynamic'", "'none'", "data:", "blob:", origin + "/r/", "*", "'nonce-abc'"], R.choice([1, 2]))
        where = R.choice(["worker-src", "child-src", "script-src", "default-src"])
        parts = ["%s %s" % (where, " ".join(toks))]
        if R.random() < 0.4:
            parts.append(R.choice(["script-src 'none'", "child-src *", "default-src 'self'", "worker-src 'self'"]))
        add("misc", page, {"kind": "worker", "url": url}, csp=["; ".join(parts)])
    # WebSockets.
    for _ in range(n_each):
        page = R.choice(PAGES[:2] + PAGES[4:])
        url = "%s://%s%s/sock" % (R.choice(["ws", "wss"]), R.choice(["a.test", "b.test", "sub.a.test"]), R.choice(["", ":8000", ":443", ":80"]))
        lst = R.choice(["*", "ws:", "wss:", "http:", "https:", "'self'", "ws://a.test", "http://a.test", "a.test", "*.a.test", "wss://a.test:*", "ws://*:8000"])
        add("misc", page, {"kind": "connect", "url": url}, csp=[policy_for("connect", lst)])
    # base-uri.
    for _ in range(n_each):
        page = R.choice(PAGES[:4])
        url = tag(R.choice(["https://a.test/base/", "https://b.test/", page.rsplit("/", 1)[0] + "/x/"]))
        lst = R.choice(["'self'", "'none'", "https:", "https://a.test", "*", "https://b.test/base/"])
        pol = R.choice(["base-uri %s", "default-src %s", "base-uri %s; default-src 'none'"]) % lst
        add("misc", page, {"kind": "base", "url": url}, csp=[pol])
    # form-action.
    for _ in range(n_each):
        page = R.choice(PAGES[:4])
        url = tag(R.choice(["https://a.test/submit", "https://b.test/submit", page.rsplit("/", 1)[0] + "/submit", "http://b.test/submit"]))
        if page.startswith("https") and url.startswith("http:"):
            url = "https" + url[4:]
        lst = R.choice(["'self'", "'none'", "https:", "https://b.test", "*", "http://b.test", "b.test"])
        pol = R.choice(["form-action %s", "default-src %s", "form-action %s; default-src 'none'"]) % lst
        add("misc", page, {"kind": "form", "url": url}, csp=[pol])
    # Redirects: allowed first hop, target checked without its path.
    for _ in range(n_each):
        page = R.choice(PAGES[:3])
        kind = R.choice(["script", "img", "frame", "connect"])
        start = tag("https://start.test/go")
        target = tag(R.choice(["https://b.test/r/x.js", "https://b.test/other/x.js", "https://c.test/r/x.js", "https://b.test:8443/r/x.js"]))
        lst = R.choice(["https://start.test https://b.test/r/", "https://start.test/go https://b.test/r/x.js", "https://start.test https://b.test", "https://start.test", "https://start.test/other https://b.test", "*.test"])
        add("misc", page, {"kind": kind, "url": start, "redirect": target}, csp=[policy_for(kind, lst)])
    # frame-ancestors: the case page is framed by a parent.
    for _ in range(n_each):
        page = R.choice(PAGES[:4])
        # An https parent may not frame an http page (mixed content).
        if page.startswith("https:"):
            parent = R.choice(["https://a.test/parent", "https://b.test/parent", "http://a.test:8000/parent", "https://sub.a.test/parent", page.rsplit("/", 1)[0] + "/parent"])
        else:
            parent = R.choice(["http://a.test/parent", "http://b.test/parent", "http://a.test:8000/parent", "http://sub.a.test/parent", page.rsplit("/", 1)[0] + "/parent"])
        lst = R.choice(["'self'", "'none'", "https:", "https://a.test", "*.a.test", "*", "https://b.test http://a.test:8000", "http://a.test", "'unsafe-inline'"])
        deliver = R.choice(["csp", "csp", "ro", "meta"])
        add("misc", page, {"kind": "framed", "parent": parent}, **{deliver: ["frame-ancestors " + lst]})
    # object about: and frames with data:.
    for _ in range(n_each // 2):
        page = R.choice(PAGES[:3])
        kind = R.choice(["object", "frame"])
        url = R.choice(["about:blank", "data:text/html,x", tag("https://b.test/r/o.png")])
        lst = R.choice(["'none'", "'self'", "data:", "*", "https:"])
        add("misc", page, {"kind": kind, "url": url}, csp=[policy_for(kind, lst)])


def group_extra(n):
    """Nonces on stylesheets and with stray whitespace, nonce case, hashes
    with 'unsafe-hashes' on attributes, blob:/data: workers and scripts."""
    for _ in range(n):
        page = R.choice(PAGES[:4])
        r = R.random()
        if r < 0.3:
            url = tag(R.choice(["https://cdn.test/s.css", page.rsplit("/", 1)[0] + "/r/s.css"]))
            nonce = R.choice(["abc123", " abc123", "abc123 ", "ABC123", ""])
            lst = " ".join(R.sample(["'nonce-abc123'", "'self'", "https://cdn.test", "'strict-dynamic'", "'unsafe-inline'", "'none'"], R.choice([1, 2])))
            add("extra", page, {"kind": "style", "url": url, "nonce": nonce}, csp=[R.choice(["style-src", "style-src-elem", "default-src"]) + " " + lst])
        elif r < 0.55:
            nonce = R.choice([" abc123", "abc123\t", "ABC123", "abc123", "abc+/=", "abc-_"])
            lst = R.choice(["'nonce-abc123'", "'nonce-abc+/='", "'nonce-abc-_'", "'nonce-ABC123'", "'nonce-abc123' 'unsafe-inline'"])
            add("extra", page, {"kind": "inline-script", "content": "window.__ran=1", "nonce": nonce}, csp=["script-src " + lst])
        elif r < 0.75:
            kind = R.choice(["script-attr", "style-attr"])
            content = CONTENT[kind][0]
            h = hsrc("sha256", content, R.choice(["std", "url", "nopad"]))
            lst = " ".join(R.sample([h, "'unsafe-hashes'", "'unsafe-inline'", "'strict-dynamic'", "'self'"], R.choice([1, 2, 3])))
            where = R.choice({"script-attr": ["script-src-attr", "script-src", "default-src"], "style-attr": ["style-src-attr", "style-src", "default-src"]}[kind])
            add("extra", page, {"kind": kind, "content": content}, csp=[where + " " + lst])
        else:
            kind = R.choice(["worker", "script"])
            url = R.choice(["blob:", "data:text/javascript,1"])
            lst = " ".join(R.sample(["'self'", "blob:", "data:", "'strict-dynamic'", "'nonce-abc'", "*", "https:"], R.choice([1, 2])))
            where = R.choice(["worker-src", "script-src", "child-src", "default-src", "script-src-elem"])
            load = {"kind": kind, "url": url}
            if kind == "script":
                load["dynamic"] = R.random() < 0.5
            add("extra", page, load, csp=[where + " " + lst])


STEP_LISTS = [
    "https://b.test", "http://b.test", "http://b.test:8000", "https://b.test:8000", "b.test", "b.test:8000",
    "https:", "http:", "'self'", "*", "'none'", "wss:", "ws://b.test", "wss://b.test", "ws://b.test:8000",
    "https://a.test", "http://a.test", "data:", "https://c.test", "http://c.test", "https://b.test http://c.test",
]
UIR = "upgrade-insecure-requests"


def group_steps(n):
    """Which URL each policy sees, for the loads Chromium checks in steps."""
    # The two behaviours that started this group, as they were reported.
    add("steps", "http://a.test/p", {"kind": "connect", "url": tag("http://b.test/r/x.js")}, csp=["connect-src https://b.test; " + UIR])
    add("steps", "http://a.test/p", {"kind": "connect", "via": "xhr", "url": tag("http://b.test/r/x.js")}, csp=["connect-src https://b.test; " + UIR])
    add("steps", "http://a.test/p", {"kind": "object", "mime": "text/html", "url": tag("http://b.test/r/page.html")}, csp=["object-src http://b.test; default-src 'none'"])
    add("steps", "http://a.test/p", {"kind": "object", "url": "data:text/html,x"}, csp=["object-src data:; default-src 'none'"])
    while sum(1 for c in CASES if c["group"] == "steps") < n:
        page = R.choice(PAGES[:3])
        secure = page.startswith("https:")
        kind = R.choice(["connect", "connect", "connect", "img", "script", "style", "font", "media", "frame", "frame", "object", "object", "object"])
        load = {"kind": kind}
        host = R.choice(["b.test", "b.test", "b.test:8000", "a.test", "c.test"])
        scheme = "https" if secure or R.random() < 0.2 else "http"
        path = {"connect": "/r/x", "img": "/r/x.png", "script": "/r/x.js", "style": "/r/x.css", "font": "/r/f.woff2",
                "media": "/r/v.mp4", "frame": "/r/f.html", "object": "/r/o"}[kind]
        url = "%s://%s%s" % (scheme, host, path)
        directive_kind = kind
        if kind == "connect":
            via = R.choice(["fetch", "fetch", "xhr", "eventsource", "beacon", "websocket"])
            if via == "websocket":
                url = "%s://%s/sock" % ("wss" if scheme == "https" else "ws", host)
            else:
                load["via"] = via
        if kind == "object":
            if R.random() < 0.25:
                url = R.choice(["data:text/html,x", "data:text/plain,x", "data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg'/%3E",
                                "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg=="])
                # The type attribute names the URL's own type, or is absent.
                load["mime"] = R.choice([url[5:].split(";")[0].split(",")[0], ""])
            else:
                load["mime"] = R.choice(["text/html", "text/html", "image/svg+xml", "text/plain", "image/png"])
            if R.random() < 0.3:
                load["tag"] = "embed"
        upgrade = R.random() < 0.6
        redirect = not upgrade and R.random() < 0.2 and not url.startswith(("data:", "ws"))
        if redirect:
            url = "%s://b.test/go" % scheme
            load["redirect"] = R.choice(["%s://c.test%s" % (scheme, path), "%s://b.test:8000%s" % (scheme, path), "%s://a.test%s" % (scheme, path)])
        load["url"] = tag(url)
        csp, ro = [], []
        if kind == "object":
            def lists():
                parts = []
                if R.random() < 0.8:
                    parts.append(R.choice(["object-src", "object-src", "default-src"]) + " " + R.choice(STEP_LISTS))
                if R.random() < 0.7:
                    parts.append(R.choice(["frame-src", "child-src", "default-src"]) + " " + R.choice(STEP_LISTS))
                return "; ".join(parts)
        else:
            def lists():
                return policy_for(directive_kind, R.choice(STEP_LISTS))
        if R.random() < 0.7:
            csp.append(lists())
        if R.random() < 0.75:
            ro.append(lists())
        if upgrade:
            if csp and R.random() < 0.5:
                csp[0] = UIR + "; " + csp[0]
            else:
                csp.append(UIR)
        elif R.random() < 0.1:
            ro.append(UIR)
        if not csp and not ro:
            continue
        add("steps", page, load, csp=csp, ro=ro)


def group_media(n):
    """<video> loads: every policy on the URL as written, then enforced
    policies after upgrade-insecure-requests."""
    add("media", "http://a.test/p", {"kind": "media", "url": tag("http://b.test/r/v.mp4")}, csp=["media-src https://b.test; " + UIR])
    add("media", "http://a.test/p", {"kind": "media", "url": tag("http://b.test/r/v.mp4")}, csp=[UIR], ro=["media-src https://b.test"])
    while sum(1 for c in CASES if c["group"] == "media") < n:
        page = R.choice(PAGES[:3])
        scheme = "https" if page.startswith("https:") or R.random() < 0.2 else "http"
        host = R.choice(["b.test", "b.test", "b.test:8000", "a.test", "c.test"])
        load = {"kind": "media"}
        upgrade = R.random() < 0.6
        if not upgrade and R.random() < 0.25:
            load["url"] = tag("%s://b.test/go" % scheme)
            load["redirect"] = R.choice(["%s://c.test/r/v.mp4" % scheme, "%s://b.test:8000/r/v.mp4" % scheme])
        else:
            load["url"] = tag("%s://%s/r/v.mp4" % (scheme, host))
        csp, ro = [], []
        if R.random() < 0.7:
            csp.append(policy_for("media", R.choice(STEP_LISTS)))
        if R.random() < 0.7:
            ro.append(policy_for("media", R.choice(STEP_LISTS)))
        if upgrade:
            if csp and R.random() < 0.5:
                csp[0] = UIR + "; " + csp[0]
            else:
                csp.append(UIR)
        if not csp and not ro:
            continue
        add("media", page, load, csp=csp, ro=ro)


def main():
    out = sys.argv[1] if len(sys.argv) > 1 else os.path.join(os.path.dirname(os.path.abspath(__file__)), "../../crates/cspguard/tests/data/cases.jsonl")
    group_match(2600)
    group_self(400)
    group_inline(900)
    group_external(400)
    group_eval(160)
    group_multi(400)
    group_parse(700)
    group_upgrade(120)
    group_misc(60)
    group_extra(200)
    group_steps(400)
    group_media(80)
    with open(out, "w", encoding="utf-8", newline="\n") as f:
        for c in CASES:
            f.write(json.dumps(c, ensure_ascii=False, sort_keys=True) + "\n")
    counts = {}
    for c in CASES:
        counts[c["group"]] = counts.get(c["group"], 0) + 1
    print("%d cases: %s" % (len(CASES), ", ".join("%s %d" % kv for kv in counts.items())), file=sys.stderr)


if __name__ == "__main__":
    main()
