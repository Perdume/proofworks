"""Judge every corpus string with a literal reading of the RFC ABNF.

    python3 -I check.py grammar.abnf CORPUS.hex > verdicts.txt

grammar.abnf is the output of extract.py. Each output line holds one flag per
judgment (1 = member, 0 = not), in the order of JUDGMENTS; `cargo run --example
spec` prints the same lines from emailguard, and the two files must be equal.

The matcher works on octets and has set semantics: a rule applied at a position
returns every position where a match of it can end, so the grammar's ambiguity
and backtracking need no care. String literals are case-insensitive (RFC 5234
§2.3). The prose of the RFCs is applied as filters on rules:

- RFC 5321 Snum: "a decimal integer value in the range 0 through 255";
- IPv6-comp / IPv6v4-comp: "No more than 6 (4) groups in addition to the '::'";
- Standardized-tag: "MUST be ... registered with IANA" -- the registry holds only
  IPv6, which has its own production, so no general literal is accepted (the
  "unregistered" judgment accepts every tag except IPv6);
- sizes (RFC 5321 §4.5.3.1, RFC 1035 §2.3.4): local part <= 64 octets, domain
  <= 255, mailbox <= 254, ASCII label <= 63;
- U-label (RFC 6531 sub-domain =/ U-label): see u_label() below;
- HTML label: "limited to a length of 63 characters".
"""
import re
import sys
import threading
import unicodedata

EMPTY = frozenset()

JUDGMENTS = [
    ("rfc5322 addr-spec", "rfc5322", "addr-spec", dict(obs=False, utf8=False)),
    ("rfc5322 addr-spec obs", "rfc5322", "addr-spec", dict(obs=True, utf8=False)),
    ("rfc5322 mailbox", "rfc5322", "mailbox", dict(obs=False, utf8=False)),
    ("rfc5322 mailbox obs", "rfc5322", "mailbox", dict(obs=True, utf8=False)),
    ("rfc5322 addr-spec utf8", "rfc5322", "addr-spec", dict(obs=False, utf8=True)),
    ("rfc5322 addr-spec obs utf8", "rfc5322", "addr-spec", dict(obs=True, utf8=True)),
    ("rfc5322 mailbox utf8", "rfc5322", "mailbox", dict(obs=False, utf8=True)),
    ("rfc5322 mailbox obs utf8", "rfc5322", "mailbox", dict(obs=True, utf8=True)),
    ("rfc5321 Mailbox", "rfc5321", "Mailbox", dict(utf8=False, tags=False, limits=True)),
    ("rfc5321 Mailbox smtputf8", "rfc5321", "Mailbox", dict(utf8=True, tags=False, limits=True)),
    ("rfc5321 Mailbox any-tag no-limits", "rfc5321", "Mailbox", dict(utf8=False, tags=True, limits=False)),
    ("html valid email address", "html", "email", dict()),
]

# --- ABNF (RFC 5234, with RFC 7405 %s/%i) ---------------------------------------

TOK = re.compile(
    r"""\s*(?:
    (?P<rep>\d*\*\d*|\d+(?=[(\["%<A-Za-z]))
  | (?P<sym>[/()\[\]])
  | (?P<cs>%[sSiI])?"(?P<str>[^"]*)"
  | %(?P<base>[bdxBDX])(?P<num>[0-9A-Fa-f]+(?:(?:\.[0-9A-Fa-f]+)+|-[0-9A-Fa-f]+)?)
  | <(?P<prose>[^>]*)>
  | (?P<name>[A-Za-z][A-Za-z0-9-]*)
)""",
    re.X,
)


def strip_comment(line):
    out, q = [], False
    for c in line:
        if c == '"':
            q = not q
        if c == ";" and not q:
            break
        out.append(c)
    return "".join(out)


def tokenize(s):
    toks, i = [], 0
    s = s.rstrip()
    while i < len(s):
        if s[i:].strip() == "":
            break
        m = TOK.match(s, i)
        if not m or m.end() == i:
            raise SystemExit(f"check: cannot tokenize ABNF at {s[i:i + 30]!r}")
        toks.append(m)
        i = m.end()
    return toks


class Parser:
    def __init__(self, toks):
        self.t, self.i = toks, 0

    def peek(self):
        return self.t[self.i] if self.i < len(self.t) else None

    def sym(self, c):
        m = self.peek()
        return m is not None and m.group("sym") == c

    def alt(self):
        alts = [self.cat()]
        while self.sym("/"):
            self.i += 1
            alts.append(self.cat())
        return alts[0] if len(alts) == 1 else ("alt", alts)

    def cat(self):
        items = []
        while self.peek() is not None and not (self.sym("/") or self.sym(")") or self.sym("]")):
            items.append(self.rep())
        if not items:
            raise SystemExit("check: empty concatenation")
        return items[0] if len(items) == 1 else ("cat", items)

    def rep(self):
        m = self.peek()
        if m.group("rep") is not None:
            self.i += 1
            r = m.group("rep")
            if "*" in r:
                a, b = r.split("*")
                lo, hi = int(a or 0), (int(b) if b else None)
            else:
                lo = hi = int(r)
            return ("rep", lo, hi, self.element())
        return self.element()

    def element(self):
        m = self.peek()
        self.i += 1
        if m.group("sym") == "(":
            e = self.alt()
            assert self.sym(")"), "missing )"
            self.i += 1
            return e
        if m.group("sym") == "[":
            e = self.alt()
            assert self.sym("]"), "missing ]"
            self.i += 1
            return ("rep", 0, 1, e)
        if m.group("str") is not None:
            ci = (m.group("cs") or "%i").lower() != "%s"
            return ("lit", m.group("str").encode("ascii"), ci)
        if m.group("num") is not None:
            base = {"b": 2, "d": 10, "x": 16}[m.group("base").lower()]
            n = m.group("num")
            if "-" in n:
                a, b = n.split("-")
                return ("rng", int(a, base), int(b, base))
            return ("lit", bytes(int(x, base) for x in n.split(".")), False)
        if m.group("prose") is not None:
            return ("prose", m.group("prose"))
        if m.group("name") is not None:
            return ("ref", m.group("name").lower())
        raise SystemExit(f"check: unexpected {m.group(0)!r}")


def load(path):
    """{module: [(name, op, ast)]}"""
    mods, cur, rule = {}, None, None
    lines = open(path, encoding="utf-8").read().split("\n")
    entries = []
    for line in lines:
        if line.startswith(";@module "):
            cur = line.split()[1]
            mods[cur] = []
            continue
        body = strip_comment(line)
        if not body.strip():
            continue
        if body[0] not in " \t":
            entries.append([cur, body])
        else:
            entries[-1][1] += " " + body.strip()
    for mod, text in entries:
        m = re.match(r"([A-Za-z][A-Za-z0-9-]*)\s*(=/|=)(.*)$", text)
        p = Parser(tokenize(m.group(3)))
        ast = p.alt()
        assert p.peek() is None, f"trailing tokens in {m.group(1)}"
        mods[mod].append((m.group(1).lower(), m.group(2), ast))
    return mods


# --- set-semantics matcher -------------------------------------------------------


class Grammar:
    def __init__(self, defs, never=(), filters=None, custom=None):
        self.ast = {}
        for name, op, ast in defs:
            if op == "=/" and name in self.ast:
                self.ast[name] = ("alt", [self.ast[name], ast])
            else:
                assert op == "=" or name not in self.ast, name
                self.ast[name] = ast
        for n in never:
            self.ast[n] = ("never",)
        self.filters = filters or {}
        self.custom = custom or {}
        self.fns = {}
        self.s = b""
        self.memo = {}
        for n in list(self.ast) + list(self.custom):
            self.fns[n] = self.compile_rule(n)

    def compile_rule(self, name):
        if name in self.custom:
            cust = self.custom[name]
            base = lambda p: cust(self.s, p)  # noqa: E731
        else:
            base = self.compile(self.ast[name])
        flt = self.filters.get(name)
        memo = self.memo
        key = name

        def f(p):
            k = (key, p)
            r = memo.get(k)
            if r is None:
                r = base(p)
                if flt is not None:
                    r = frozenset(e for e in r if flt(self.s, p, e))
                memo[k] = r
            return r

        return f

    def compile(self, node):
        kind = node[0]
        if kind == "ref":
            name = node[1]
            fns = self.fns
            if name not in self.ast and name not in self.custom:
                raise SystemExit(f"check: undefined rule {name}")
            return lambda p: fns[name](p)
        if kind == "never" or kind == "prose":
            return lambda p: EMPTY
        if kind == "lit":
            lit, ci = node[1], node[2]
            n = len(lit)
            low = lit.lower()

            def f(p):
                seg = self.s[p : p + n]
                if (seg.lower() == low) if ci else (seg == lit):
                    return frozenset((p + n,))
                return EMPTY

            return f
        if kind == "rng":
            lo, hi = node[1], node[2]

            def f(p):
                s = self.s
                if p < len(s) and lo <= s[p] <= hi:
                    return frozenset((p + 1,))
                return EMPTY

            return f
        if kind == "alt":
            gs = [self.compile(a) for a in node[1]]

            def f(p):
                out = set()
                for g in gs:
                    out |= g(p)
                return out

            return f
        if kind == "cat":
            gs = [self.compile(a) for a in node[1]]

            def f(p):
                cur = (p,)
                for g in gs:
                    nxt = set()
                    for q in cur:
                        nxt |= g(q)
                    if not nxt:
                        return EMPTY
                    cur = nxt
                return cur

            return f
        if kind == "rep":
            lo, hi, g = node[1], node[2], self.compile(node[3])

            def step(ps):
                out = set()
                for q in ps:
                    out |= g(q)
                return out

            def f(p):
                cur = {p}
                for _ in range(lo):
                    cur = step(cur)
                    if not cur:
                        return EMPTY
                result = set(cur)
                if hi is None:
                    frontier = cur
                    while frontier:
                        frontier = step(frontier) - result
                        result |= frontier
                else:
                    for _ in range(hi - lo):
                        cur = step(cur)
                        if not cur:
                            break
                        result |= cur
                return result

            return f
        raise SystemExit(f"check: unknown node {kind}")

    def run(self, s, start):
        self.s = s
        self.memo.clear()
        return self.fns[start.lower()](0)


# --- prose -----------------------------------------------------------------------


def snum(s, p, e):
    return int(s[p:e]) <= 255


def v6_groups(limit):
    def f(s, p, e):
        t = s[p:e]
        if limit == 4:  # IPv6v4-comp: drop the IPv4 literal after the last colon
            t = t[: t.rfind(b":") + 1]
        return sum(1 for g in t.split(b":") if g) <= limit

    return f


def u_label(s, p):
    """RFC 6531 sub-domain =/ U-label, the structural check: ASCII letters, digits
    and hyphens or non-ASCII characters that are neither white space nor controls;
    some non-ASCII; no hyphen first or last; no "--" as 3rd and 4th character; an
    A-label ("xn--" + Punycode) of at most 63 octets."""
    out = set()
    e = p
    while e < len(s) and s[e] != 0x2E:
        e += 1
    for end in range(p + 1, e + 1):
        try:
            t = s[p:end].decode("utf-8")
        except UnicodeDecodeError:
            continue
        if t.isascii() or t[0] == "-" or t[-1] == "-" or t[2:4] == "--":
            continue
        good = True
        for c in t:
            if c.isascii():
                good = c.isalnum() or c == "-"
            else:
                good = not (c.isspace() or unicodedata.category(c) == "Cc")
            if not good:
                break
        if good and len(b"xn--" + t.encode("punycode")) <= 63:
            out.add(end)
    return out


def build(mods, family, opts):
    core = mods["core"]
    if family == "rfc5322":
        defs = core + mods["rfc5322"]
        if opts["utf8"]:
            defs += mods["rfc6532"] + mods["rfc3629"]
        never = [] if opts["obs"] else [n for n, _, _ in mods["rfc5322"] if n.startswith("obs-")]
        return Grammar(defs, never=never)
    if family == "rfc5321":
        atext = [d for d in mods["rfc5322"] if d[0] == "atext"]
        defs = core + atext + mods["rfc5321"]
        custom = {}
        if opts["utf8"]:
            defs += mods["rfc6531"] + [d for d in mods["rfc6532"] if d[0] == "utf8-non-ascii"] + mods["rfc3629"]
            custom["u-label"] = u_label
        tags = opts["tags"]
        filters = {
            "snum": snum,
            "ipv6-comp": v6_groups(6),
            "ipv6v4-comp": v6_groups(4),
            "standardized-tag": (lambda s, p, e: s[p:e].lower() != b"ipv6") if tags else (lambda s, p, e: False),
        }
        if opts["limits"]:
            filters["sub-domain"] = lambda s, p, e: not s[p:e].isascii() or e - p <= 63
        return Grammar(defs, filters=filters, custom=custom)
    if family == "html":
        atext = [d for d in mods["rfc5322"] if d[0] == "atext"]
        return Grammar(core + atext + mods["html"], filters={"label": lambda s, p, e: e - p <= 63})
    raise SystemExit(family)


HTML_RE = re.compile(
    rb"[a-zA-Z0-9.!#$%&'*+/=?^_`{|}~-]+@[a-zA-Z0-9](?:[a-zA-Z0-9-]{0,61}[a-zA-Z0-9])?"
    rb"(?:\.[a-zA-Z0-9](?:[a-zA-Z0-9-]{0,61}[a-zA-Z0-9])?)*"
)


def judge(g, family, start, opts, s):
    ends = g.run(s, start)
    if len(s) not in ends:
        return False
    if family == "rfc5321" and opts["limits"]:
        if len(s) > 254:
            return False
        ok = False
        for e in g.run(s, "Local-part"):
            if s[e : e + 1] == b"@" and e <= 64 and len(s) - e - 1 <= 255:
                g.memo.clear()
                rest = g.fns["domain"](e + 1) | g.fns["address-literal"](e + 1)
                if len(s) in rest:
                    ok = True
        return ok
    return True


def main(grammar, corpus):
    mods = load(grammar)
    gs = [(name, build(mods, fam, opts), fam, start, opts) for name, fam, start, opts in JUDGMENTS]
    bad_re = 0
    out = sys.stdout
    for line in open(corpus):
        s = bytes.fromhex(line.strip())
        flags = []
        for name, g, fam, start, opts in gs:
            v = judge(g, fam, start, opts, s)
            if fam == "html" and v != bool(HTML_RE.fullmatch(s)):
                bad_re += 1
                print(f"check: html ABNF and regex disagree on {s!r}", file=sys.stderr)
            flags.append("1" if v else "0")
        out.write("".join(flags) + "\n")
    if bad_re:
        raise SystemExit(1)


if __name__ == "__main__":
    sys.setrecursionlimit(1_000_000)
    threading.stack_size(512 * 1024 * 1024)
    status = []

    def go():
        try:
            main(sys.argv[1], sys.argv[2])
            status.append(0)
        except SystemExit as e:
            status.append(e.code)

    t = threading.Thread(target=go)
    t.start()
    t.join()
    sys.exit(status[0] if status else 1)
