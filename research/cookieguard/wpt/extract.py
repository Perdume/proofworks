"""Extract the data-driven cookie tests of web-platform-tests as JSON lines.

    python3 -I extract.py <wpt checkout> > crates/cookieguard/tests/data/wpt.jsonl

The WPT pages are read as data: no WPT JavaScript is executed. Pages whose
tests are array literals fed to httpCookieTest/domCookieTest are parsed with
the small literal evaluator below (strings, templates, `+`, `.repeat(n)`,
`.slice(n)`, `cookieStringWithNameAndValueLengths(n, m)` and `const` names).
Pages that build their cases in loops (the CTL pages, the prefix pages) are
transcribed by hand in `transcribed()` with a pointer to the source lines.

Each output line is one test:
  kind      http | dom | prefix-http | prefix-dom
  page      WPT path of the page
  secure    the page is served over https
  host      host of the page
  page_path path of the page (document.cookie is read there when
            default_path is false, and DOM cookies are set there)
  cookie    one Set-Cookie value / document.cookie assignment, or a list
  expected  the expected document.cookie string (http, dom)
  default_path, allow_fetch_failure: see cookies/resources/cookie-test.js
"""

import json
import re
import sys
from pathlib import Path

HOST = "web-platform.test"

PAGES = [
    "cookies/name/name.html",
    "cookies/value/value.html",
    "cookies/attributes/expires.html",
    "cookies/attributes/invalid.html",
    "cookies/attributes/max-age.html",
    "cookies/attributes/path.html",
    "cookies/attributes/secure.https.html",
    "cookies/size/name-and-value.html",
    "cookies/size/attributes.www.sub.html",
]


class Unsupported(Exception):
    pass


class Lit:
    """Evaluator for the literal subset of JavaScript the WPT data arrays use."""

    def __init__(self, src, env):
        self.s = src
        self.i = 0
        self.env = env

    def ws(self):
        s = self.s
        while self.i < len(s):
            c = s[self.i]
            if c in " \t\r\n":
                self.i += 1
            elif s.startswith("//", self.i):
                j = s.find("\n", self.i)
                self.i = len(s) if j < 0 else j + 1
            elif s.startswith("/*", self.i):
                self.i = s.index("*/", self.i) + 2
            else:
                break

    def peek(self, t):
        self.ws()
        return self.s.startswith(t, self.i)

    def eat(self, t):
        if not self.peek(t):
            raise Unsupported(f"expected {t!r} at {self.s[self.i:self.i + 40]!r}")
        self.i += len(t)

    def expr(self):
        v = self.term()
        while self.peek("+"):
            self.eat("+")
            w = self.term()
            if isinstance(v, str) and isinstance(w, str):
                v = v + w
            else:
                raise Unsupported("+ on non-strings")
        return v

    def term(self):
        v = self.primary()
        while True:
            if self.peek(".repeat("):
                self.eat(".repeat(")
                n = self.expr()
                self.eat(")")
                v = v * n
            elif self.peek(".slice("):
                self.eat(".slice(")
                n = self.expr()
                self.eat(")")
                v = v[n:]
            elif self.peek(".toString(16)"):
                self.eat(".toString(16)")
                v = format(v, "x")
            else:
                return v

    def ident(self):
        self.ws()
        m = re.compile(r"[A-Za-z_$][A-Za-z0-9_$]*").match(self.s, self.i)
        if not m:
            raise Unsupported(f"identifier at {self.s[self.i:self.i + 40]!r}")
        self.i = m.end()
        return m.group(0)

    def primary(self):
        self.ws()
        c = self.s[self.i]
        if c in "\"'":
            return self.string(c)
        if c == "`":
            return self.template()
        if c == "[":
            self.eat("[")
            out = []
            while not self.peek("]"):
                out.append(self.expr())
                if self.peek(","):
                    self.eat(",")
            self.eat("]")
            return out
        if c == "{":
            self.eat("{")
            out = {}
            while not self.peek("}"):
                k = self.ident()
                self.eat(":")
                out[k] = self.expr()
                if self.peek(","):
                    self.eat(",")
            self.eat("}")
            return out
        if c == "(":
            self.eat("(")
            v = self.expr()
            self.eat(")")
            return v
        if c == "-" or c.isdigit():
            m = re.compile(r"-?\d+").match(self.s, self.i)
            self.i = m.end()
            return int(m.group(0))
        name = self.ident()
        if name == "true":
            return True
        if name == "false":
            return False
        if name == "cookieStringWithNameAndValueLengths":
            self.eat("(")
            a = self.expr()
            self.eat(",")
            b = self.expr()
            self.eat(")")
            return "t" * a + "=" + "1" * b
        if name in self.env:
            return self.env[name]
        raise Unsupported(f"name {name}")

    def escape(self):
        s = self.s
        c = s[self.i]
        self.i += 1
        simple = {"n": "\n", "t": "\t", "r": "\r", "0": "\0", "b": "\b", "f": "\f", "v": "\v"}
        if c in simple:
            return simple[c]
        if c == "x":
            v = chr(int(s[self.i:self.i + 2], 16))
            self.i += 2
            return v
        if c == "u":
            v = chr(int(s[self.i:self.i + 4], 16))
            self.i += 4
            return v
        if c == "\n":
            return ""
        return c

    def string(self, q):
        self.i += 1
        out = []
        while self.s[self.i] != q:
            c = self.s[self.i]
            self.i += 1
            out.append(self.escape() if c == "\\" else c)
        self.i += 1
        return "".join(out)

    def template(self):
        self.i += 1
        out = []
        while self.s[self.i] != "`":
            c = self.s[self.i]
            if c == "\\":
                self.i += 1
                out.append(self.escape())
            elif self.s.startswith("${", self.i):
                self.i += 2
                v = self.expr()
                self.eat("}")
                out.append(v if isinstance(v, str) else str(v))
            else:
                out.append(c)
                self.i += 1
        self.i += 1
        return "".join(out)


def page_info(page):
    secure = ".https." in page
    host = ("www." + HOST) if ".www." in page else HOST
    page_path = "/" + page.replace(".sub.", ".")
    return {"page": page, "secure": secure, "host": host, "page_path": page_path}


def scripts(html):
    return re.findall(r"<script(?![^>]*\bsrc=)[^>]*>([\s\S]*?)</script>", html)


def from_arrays(page, html):
    """Array literals consumed by `for (const test of X) xCookieTest(test.cookie, ...)`."""
    out = []
    info = page_info(page)
    for src in scripts(html):
        env = {}
        for m in re.finditer(r"const\s+(\w+)\s*=\s*", src):
            lit = Lit(src, env)
            lit.i = m.end()
            try:
                env[m.group(1)] = lit.expr()
            except (Unsupported, IndexError, ValueError):
                pass
        loops = re.finditer(
            r"for\s*\(\s*const\s+test\s+of\s+(\w+)\s*\)\s*\{\s*(httpCookieTest|domCookieTest)\(\s*"
            r"test\.cookie\s*,\s*test\.expected\s*,\s*test\.name(?:\s*\+\s*\"([^\"]*)\")?\s*(,\s*test\.defaultPath)?\s*\)",
            src)
        for m in loops:
            arr, fn, suffix, dp = m.group(1), m.group(2), m.group(3) or "", m.group(4)
            if arr not in env:
                raise Unsupported(f"{page}: could not evaluate {arr}")
            for t in env[arr]:
                rec = dict(info)
                rec["kind"] = "http" if fn == "httpCookieTest" else "dom"
                rec["name"] = t["name"] + suffix
                rec["cookie"] = t["cookie"]
                rec["expected"] = t["expected"]
                rec["default_path"] = bool(t.get("defaultPath", True)) if dp else True
                rec["allow_fetch_failure"] = False
                out.append(rec)
    return out


def ctl_chars():
    return [(c, chr(c)) for c in list(range(0x20)) + [0x7F]]


def transcribed():
    """Loop-built cases, transcribed from the WPT sources named in each block."""
    out = []

    def add(page, kind, cookie, expected, name, default_path=True, allow_fetch_failure=False):
        rec = page_info(page)
        rec.update(kind=kind, name=name, cookie=cookie, expected=expected,
                   default_path=default_path, allow_fetch_failure=allow_fetch_failure)
        out.append(rec)

    # cookies/name/name.html, the loop after nameTests.
    for n in ["a", "1", "$", "!a", "@a", "#a", "$a", "%a", "^a", "&a", "*a", "(a", ")a",
              "-a", "_a", "+", '"a', '"a=b"']:
        c = f"{n}=test"
        add("cookies/name/name.html", "http", c, c, f"Name is set as expected for {n}=test")

    # cookies/name/name-ctl.html and cookies/value/value-ctl.html.
    for page, what in [("cookies/name/name-ctl.html", "name"), ("cookies/value/value-ctl.html", "value")]:
        for code, ch in ctl_chars():
            c = f"test{code}{ch}name={code}" if what == "name" else f"test={code}{ch}value"
            hx = format(code, "x")
            if code == 0x09:
                add(page, "dom", c, c, f"Cookie with %x{hx} in {what} is accepted (DOM).")
            else:
                add(page, "dom", c, "", f"Cookie with %x{hx} in {what} is rejected (DOM).")
        for code, ch in ctl_chars():
            c = f"test{code}{ch}name={code}" if what == "name" else f"test={code}{ch}value"
            hx = format(code, "x")
            if code == 0x09:
                add(page, "http", c, c, f"Cookie with %x{hx} in {what} is accepted (HTTP).")
            elif code in (0x00, 0x0A, 0x0D):
                # Both pages use the name variant here (value-ctl.html copies it).
                c = f"test{code}{ch}name={code}"
                add(page, "http", c, f"test{code} name={code}",
                    f"Cookie with %x{hx} in name is rejected or modified (HTTP).", True, True)
            else:
                add(page, "http", c, "", f"Cookie with %x{hx} in {what} is rejected (HTTP).")

    # cookies/attributes/attributes-ctl.sub.html (DOM part and HTTP part).
    page = "cookies/attributes/attributes-ctl.sub.html"
    host, path = HOST, "/cookies/attributes"
    for code, ch in ctl_chars():
        hx = format(code, "x")
        tests = [
            (f"test{code}domain=t; Domain=test{ch}.co; Domain={host};", "in Domain attribute value"),
            (f"test{code}domain2=t; Domain={host}{ch};", "after Domain attribute value"),
            (f"test{code}path=t; Path=/te{ch}st; Path={path}", "in Path attribute value"),
            (f"test{code}path2=t; Path={path}{ch};", "after Path attribute value"),
            (f"test{code}maxage=t; Max-Age=10{ch}00; Max-Age=1000;", "in Max-Age attribute value"),
            (f"test{code}maxage2=t; Max-Age=1000{ch};", "after Max-Age attribute value"),
            (f"test{code}expires=t; Expires=Fri, 01 Jan 20{ch}38 00:00:00 GMT; "
             "Expires=Fri, 01 Jan 2038 00:00:00 GMT;", "in Expires attribute value"),
            (f"test{code}expires2=t; Expires=Fri, 01 Jan 2038 00:00:00 GMT{ch};", "after Expires attribute value"),
            (f"test{code}secure=t; Sec{ch}ure;", "in Secure attribute"),
            (f"test{code}secure2=t; Secure{ch};", "after Secure attribute"),
            (f"test{code}httponly=t; Http{ch}Only;", "in HttpOnly attribute"),
            (f"test{code}samesite=t; SameSite=La{ch}x; SameSite=Lax;", "in SameSite attribute value"),
            (f"test{code}samesite2=t; SameSite=Lax{ch};", "after SameSite attribute value"),
        ]
        for c, where in tests:
            exp = c.split(";")[0] if code == 0x09 else ""
            add(page, "dom", c, exp, f"Cookie with %x{hx} {where} is handled correctly.", False)
    return out


PREFIX_PAGES = [
    "cookies/prefix/__host.header.html",
    "cookies/prefix/__host.header.https.html",
    "cookies/prefix/__host.document-cookie.html",
    "cookies/prefix/__host.document-cookie.https.html",
    "cookies/prefix/__secure.header.html",
    "cookies/prefix/__secure.header.https.html",
    "cookies/prefix/__secure.document-cookie.html",
    "cookies/prefix/__secure.document-cookie.https.html",
]
CROSS_SITE_HOST = "not-web-platform.test"


def matching(src, i, open_, close):
    """Index just past the bracket that closes the one at src[i]."""
    depth = 0
    q = None
    while i < len(src):
        c = src[i]
        if q:
            if c == "\\":
                i += 1
            elif c == q:
                q = None
        elif c in "\"'`":
            q = c
        elif c == open_:
            depth += 1
        elif c == close:
            depth -= 1
            if depth == 0:
                return i + 1
        i += 1
    raise Unsupported("unbalanced")


def prefix_calls(src, env):
    """set_prefixed_cookie_via_{http,dom}_test({...}) calls, in source order."""
    for m in re.finditer(r"set_prefixed_cookie_via_(http|dom)_test\(", src):
        lit = Lit(src, env)
        lit.i = m.end()
        yield m.group(1), lit.expr()


def from_prefix_page(page, html):
    """The prefix pages: `[...].forEach(extraParams => { calls })` plus single calls.

    Mirrors set_prefixed_cookie_via_{http,dom}_test in
    cookies/resources/cookie-helper.sub.js: the cookie is
    `<prefix>prefixtestcookie=<bar|foo><n>;<params>`, set through
    /cookies/resources/set.py (HTTP) or document.cookie (DOM) and looked up
    through /cookies/resources/list.py and document.cookie.
    """
    info = page_info(page)
    scheme = "https" if info["secure"] else "http"
    base = {
        "document.location.hostname": info["host"],
        "self.origin": f"{scheme}://{info['host']}",
        "CROSS_SITE_HOST": CROSS_SITE_HOST,
        "SECURE_CROSS_SITE_ORIGIN": f"https://{CROSS_SITE_HOST}",
    }
    out = []
    counters = {"http": 0, "dom": 0}

    def emit(kind, o):
        counters[kind] += 1
        n = counters[kind]
        value = ("bar" if kind == "http" else "foo") + str(n)
        name = o["prefix"] + "prefixtestcookie"
        rec = dict(info)
        rec.update(kind="prefix-" + kind, name=o["title"], cookie=f"{name}={value};{o['params']}",
                   cookie_name=name, cookie_value=value,
                   expect_http=bool(o.get("shouldExistViaHTTP")))
        if kind == "dom":
            rec["expect_dom"] = bool(o.get("shouldExistInDOM"))
        else:
            rec["cross_site"] = o.get("origin", base["self.origin"]) != base["self.origin"]
        out.append(rec)

    for src in scripts(html):
        # Dotted names are looked up whole.
        src = re.sub(r"document\.location\.hostname|self\.origin",
                     lambda m: m.group(0).replace(".", "__"), src)
        env = {k.replace(".", "__"): v for k, v in base.items()}
        pos = 0
        for m in re.finditer(r"\[[^\[\]]*\]\.forEach\(\s*extraParams\s*=>\s*\{", src):
            # Calls before this loop.
            for kind, o in prefix_calls(src[pos:m.start()], env):
                emit(kind, o)
            arr = Lit(src[m.start():], env).primary()
            body_start = m.end() - 1
            body_end = matching(src, body_start, "{", "}")
            body = src[body_start:body_end]
            for extra in arr:
                env2 = dict(env, extraParams=extra)
                for kind, o in prefix_calls(body, env2):
                    emit(kind, o)
            pos = body_end
        for kind, o in prefix_calls(src[pos:], env):
            emit(kind, o)
    return out


def main():
    root = Path(sys.argv[1])
    out = []
    for page in PAGES:
        html = (root / page).read_text(encoding="utf-8")
        html = html.replace("{{host}}", HOST)
        recs = from_arrays(page, html)
        if not recs:
            raise SystemExit(f"{page}: no tests found")
        print(f"{page}: {len(recs)}", file=sys.stderr)
        out += recs
    t = transcribed()
    print(f"transcribed: {len(t)}", file=sys.stderr)
    out += t
    for page in PREFIX_PAGES:
        html = (root / page).read_text(encoding="utf-8")
        recs = from_prefix_page(page, html)
        if not recs:
            raise SystemExit(f"{page}: no tests found")
        print(f"{page}: {len(recs)}", file=sys.stderr)
        out += recs
    for rec in out:
        print(json.dumps(rec, ensure_ascii=True, sort_keys=True))
    print(f"total: {len(out)}", file=sys.stderr)


if __name__ == "__main__":
    main()
