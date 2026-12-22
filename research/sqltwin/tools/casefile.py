"""Read and write sqltwin case files (../FORMAT.md). Standard library only.

  python3 -I casefile.py check FILE...    parse, validate, compare with the canonical layout
  python3 -I casefile.py format FILE...   rewrite in the canonical layout
  python3 -I casefile.py stat FILE...     count cases, targets, verdicts and reasons
"""
import datetime
import decimal
import re
import sys
from dataclasses import dataclass, field

MAGIC = "%% sqltwin-cases 1"
DIALECTS = ("oracle", "pg", "mysql", "mariadb")
VERDICTS = ("same", "differs", "fails", "rejected")
HOW = ("rows", "order", "empty", "type", "error")


class FormatError(Exception):
    """A file that does not follow FORMAT.md."""


@dataclass
class Data:
    """Rows as INSERT statements, plus the values of the parameters."""

    sql: str = ""
    binds: dict = field(default_factory=dict)  # name -> literal as written


@dataclass
class Target:
    """One converted statement and what is known about it."""

    dialect: str
    verdict: str = ""
    reasons: list = field(default_factory=list)
    sql: str = ""
    by: str = ""
    schema: str = ""
    session: list = field(default_factory=list)
    how: str = ""
    notes: list = field(default_factory=list)
    witness: Data = None


@dataclass
class Case:
    """An original statement and its conversions."""

    id: str
    title: str = ""
    schema: str = ""
    dialect: str = ""
    sql: str = ""
    order: str = "bag"
    after: list = field(default_factory=list)
    params: dict = field(default_factory=dict)  # name -> [literal, ...]
    now: str = ""
    session: list = field(default_factory=list)  # (dialect, "NAME=value")
    origin: str = ""
    tags: list = field(default_factory=list)
    notes: list = field(default_factory=list)
    targets: list = field(default_factory=list)
    comments: list = field(default_factory=list)


# ---------------------------------------------------------------- SQL tokens

TOKEN = re.compile(
    r"""(?P<space>\s+)
      | (?P<comment>--[^\n]*|/\*.*?\*/)
      | (?P<qstr>[nN]?[qQ]'(?:\[.*?\]|\{.*?\}|\(.*?\)|<.*?>|(?P<qc>[^\s\[\{\(<]).*?(?P=qc))')
      | (?P<estr>[eE]'(?:[^'\\]|''|\\.)*')
      | (?P<str>[nN]?'(?:[^']|'')*')
      | (?P<dollar>\$(?P<dt>[A-Za-z_]*)\$.*?\$(?P=dt)\$)
      | (?P<ident>"(?:[^"]|"")*"|`[^`]*`)
      | (?P<cast>::)
      | (?P<param>:[A-Za-z_][A-Za-z_0-9]*)
      | (?P<num>(?:\d+(?:\.\d*)?|\.\d+)(?:[eE][+-]?\d+)?)
      | (?P<word>[^\W\d][\w$\#]*)
      | (?P<op>.)""",
    re.X | re.S,
)


def tokens(sql):
    """Yield (kind, text) for every token, spaces and comments included."""
    pos = 0
    while pos < len(sql):
        m = TOKEN.match(sql, pos)
        yield m.lastgroup if m.lastgroup else "op", m.group(0)
        pos = m.end()


def params_of(sql):
    """Names of the `:name` parameters, in order of first use."""
    out = []
    for kind, text in tokens(sql):
        if kind == "param" and text[1:] not in out:
            out.append(text[1:])
    return out


NOW_WORDS = {
    "sysdate", "systimestamp", "current_date", "current_timestamp", "localtimestamp", "now",
    "clock_timestamp", "statement_timestamp", "transaction_timestamp", "curdate", "curtime", "current_time",
}


def uses_now(sql):
    """Whether the statement reads the clock."""
    return any(k == "word" and t.lower() in NOW_WORDS for k, t in tokens(sql))


def has_order(sql):
    """Whether the outermost query has an ORDER BY of its own."""
    depth, prev = 0, ""
    for kind, text in tokens(sql):
        if kind in ("space", "comment"):
            continue
        low = text.lower()
        if text == "(":
            depth += 1
        elif text == ")":
            depth -= 1
        elif depth == 0 and prev in ("order", "siblings") and low == "by":
            return True
        prev = low
    return False


# ---------------------------------------------------------------- literals

def split_bar(text):
    """Split `a | 'b|c' | NULL` at the bars outside quotes."""
    out, cur, quoted = [], "", False
    for ch in text:
        if ch == "'":
            quoted = not quoted
        if ch == "|" and not quoted:
            out.append(cur.strip())
            cur = ""
        else:
            cur += ch
    if quoted:
        raise FormatError("unclosed quote in: " + text)
    out.append(cur.strip())
    return out


LITERAL = re.compile(r"^(?:(?P<null>NULL)|(?P<num>[+-]?(?:\d+(?:\.\d*)?|\.\d+))|(?P<kw>DATE|TIMESTAMP)?\s*'(?P<text>(?:[^']|'')*)')$", re.I)


def value(literal):
    """A literal's value: None, Decimal, str, date or datetime."""
    m = LITERAL.match(literal.strip())
    if not m:
        raise FormatError("not a literal: " + literal)
    if m.group("null"):
        return None
    if m.group("num"):
        return decimal.Decimal(m.group("num"))
    text = m.group("text").replace("''", "'")
    kw = (m.group("kw") or "").upper()
    if kw == "DATE":
        return datetime.date.fromisoformat(text)
    if kw == "TIMESTAMP":
        return datetime.datetime.fromisoformat(text)
    return text


def literal(v):
    """The literal of a value (the inverse of `value`)."""
    if v is None:
        return "NULL"
    if isinstance(v, bool):
        return "TRUE" if v else "FALSE"
    if isinstance(v, (int, decimal.Decimal)):
        return format(v, "f") if isinstance(v, decimal.Decimal) else str(v)
    if isinstance(v, datetime.datetime):
        return "TIMESTAMP '%s'" % v.isoformat(sep=" ")
    if isinstance(v, datetime.date):
        return "DATE '%s'" % v.isoformat()
    if isinstance(v, str):
        return "'" + v.replace("'", "''") + "'"
    raise FormatError("no literal for %r" % (v,))


INSERT = re.compile(r"^INSERT INTO ([A-Za-z_][\w$#]*) \(([^()]*)\) VALUES \((.*)\)$", re.S | re.I)


def split_commas(text):
    """Split a VALUES list at the commas outside quotes."""
    out, cur, quoted = [], "", False
    for ch in text:
        if ch == "'":
            quoted = not quoted
        if ch == "," and not quoted:
            out.append(cur.strip())
            cur = ""
        else:
            cur += ch
    out.append(cur.strip())
    return out


def rows_of(sql):
    """INSERT statements (one per `;`) as [(table, {column: value})]."""
    out = []
    for stmt in split_statements(sql):
        m = INSERT.match(stmt)
        if not m:
            raise FormatError("only INSERT INTO t (cols) VALUES (literals) is allowed: " + stmt[:80])
        cols = [c.strip().lower() for c in m.group(2).split(",")]
        vals = [value(x) for x in split_commas(m.group(3))]
        if len(cols) != len(vals):
            raise FormatError("columns and values do not match: " + stmt[:80])
        out.append((m.group(1).lower(), dict(zip(cols, vals))))
    return out


def insert_of(table, row):
    """One INSERT statement."""
    return "INSERT INTO %s (%s) VALUES (%s)" % (table, ", ".join(row), ", ".join(literal(v) for v in row.values()))


def split_statements(sql):
    """Split a script at its semicolons (outside strings and comments)."""
    out, cur = [], ""
    for kind, text in tokens(sql):
        if kind == "op" and text == ";":
            if cur.strip():
                out.append(cur.strip())
            cur = ""
        elif kind != "comment":
            cur += text
    if cur.strip():
        out.append(cur.strip())
    return out


# ---------------------------------------------------------------- files

ID = re.compile(r"^[a-z0-9][a-z0-9_.-]*$")


def parse(text, name="<text>"):
    """The cases of a file."""
    lines = text.split("\n")
    if not lines or lines[0].strip() != MAGIC:
        raise FormatError("%s:1: the first line must be `%s`" % (name, MAGIC))
    cases, comments, case, body = [], [], None, None

    def fail(n, msg):
        raise FormatError("%s:%d: %s" % (name, n, msg))

    for n, line in enumerate(lines[1:], 2):
        if not line.startswith("%%"):
            if body is None:
                if line.strip():
                    fail(n, "text outside a body: " + line[:60])
            else:
                body.append(line)
            continue
        if line.startswith("%%#"):
            comments.append(line)
            continue
        word, _, rest = line[2:].strip().partition(" ")
        rest = rest.strip()
        body = None
        if word == "case":
            if not ID.match(rest):
                fail(n, "bad case id: " + rest)
            case = Case(rest, comments=comments)
            comments = []
            cases.append(case)
            continue
        if case is None:
            fail(n, "`%%%% %s` before the first case" % word)
        target = case.targets[-1] if case.targets else None
        if word == "from":
            if rest not in DIALECTS:
                fail(n, "unknown dialect: " + rest)
            case.dialect, case.sql = rest, []
            body = case.sql
        elif word == "to":
            parts = rest.split()
            if not parts or parts[0] not in DIALECTS:
                fail(n, "`%%%% to` needs a dialect: " + rest)
            if len(parts) > 1 and parts[1] not in VERDICTS:
                fail(n, "unknown verdict: " + parts[1])
            t = Target(parts[0], parts[1] if len(parts) > 1 else "", parts[2:], [])
            case.targets.append(t)
            body = t.sql
        elif word == "witness":
            if target is None:
                fail(n, "`%% witness` belongs under a `%% to`")
            target.witness = Data([])
            body = target.witness.sql
        elif word == "bind":
            if target is None or target.witness is None:
                fail(n, "`%% bind` belongs under a `%% witness`")
            k, _, v = rest.partition(" ")
            value(v)
            target.witness.binds[k] = v.strip()
        elif word == "note":
            (target or case).notes.append(rest)
        elif word == "session":
            d, _, s = rest.partition(" ")
            if d not in DIALECTS or "=" not in s:
                fail(n, "`%% session <dialect> NAME=value`: " + rest)
            (target or case).session.append((d, s.strip()))
        elif word == "schema":
            if target:
                target.schema = rest
            else:
                case.schema = rest
        elif target is not None and word in ("by", "how"):
            setattr(target, word, rest)
        elif target is None and word in ("title", "order", "now", "origin"):
            setattr(case, word, rest)
        elif target is None and word in ("after", "tags"):
            setattr(case, word, rest.replace(",", " ").split())
        elif target is None and word == "param":
            k, _, v = rest.partition(" ")
            case.params[k] = split_bar(v)
            for x in case.params[k]:
                value(x)
        else:
            fail(n, "`%%%% %s` is not allowed here" % word)
    text_of = lambda b: "\n".join(b).strip("\n").rstrip()
    for c in cases:
        c.sql = text_of(c.sql)
        for t in c.targets:
            t.sql = text_of(t.sql)
            if t.witness:
                t.witness.sql = text_of(t.witness.sql)
    return cases


def dump(cases):
    """The canonical text of a file."""
    out = [MAGIC]
    for c in cases:
        out.append("")
        out.extend(c.comments)
        out.append("%% case " + c.id)
        for k in ("title", "schema"):
            if getattr(c, k):
                out.append("%%%% %s %s" % (k, getattr(c, k)))
        if c.tags:
            out.append("%% tags " + " ".join(c.tags))
        if c.origin:
            out.append("%% origin " + c.origin)
        if c.order != "bag":
            out.append("%% order " + c.order)
        if c.after:
            out.append("%% after " + " ".join(c.after))
        for k, v in c.params.items():
            out.append("%%%% param %s %s" % (k, " | ".join(v)))
        if c.now:
            out.append("%% now " + c.now)
        for d, s in c.session:
            out.append("%%%% session %s %s" % (d, s))
        for x in c.notes:
            out.append("%% note " + x)
        out.append("%% from " + c.dialect)
        out.append(c.sql)
        for t in c.targets:
            out.append(" ".join(["%% to", t.dialect] + ([t.verdict] if t.verdict else []) + t.reasons))
            out.append(t.sql)
            if t.by:
                out.append("%% by " + t.by)
            if t.schema:
                out.append("%% schema " + t.schema)
            for d, s in t.session:
                out.append("%%%% session %s %s" % (d, s))
            for x in t.notes:
                out.append("%% note " + x)
            if t.how:
                out.append("%% how " + t.how)
            if t.witness is not None:
                out.append("%% witness")
                if t.witness.sql:
                    out.append(t.witness.sql)
                for k, v in t.witness.binds.items():
                    out.append("%%%% bind %s %s" % (k, v))
    return "\n".join(out) + "\n"


def problems(cases, name="<text>"):
    """What the format demands beyond parsing, as a list of messages."""
    out, seen = [], set()
    for c in cases:
        def say(msg, c=c):
            out.append("%s: %s: %s" % (name, c.id, msg))

        if c.id in seen:
            say("duplicate id")
        seen.add(c.id)
        if not c.dialect or not c.sql:
            say("no original statement")
            continue
        if c.order not in ("bag", "list"):
            say("order must be bag or list")
        if not c.after and (c.order == "list") != has_order(c.sql):
            say("order is %s but the outermost ORDER BY says otherwise" % c.order)
        for sql, who in [(c.sql, "from")] + [(t.sql, "to/%d" % (i + 1)) for i, t in enumerate(c.targets)]:
            if not sql:
                say(who + ": empty statement")
            if sql.rstrip().endswith(";"):
                say(who + ": no semicolon at the end")
            for p in params_of(sql):
                if p not in c.params:
                    say("%s: parameter :%s has no `%%%% param`" % (who, p))
            if uses_now(sql) and not c.now:
                say(who + ": reads the clock but the case has no `%% now`")
        for i, t in enumerate(c.targets):
            who = "to/%d" % (i + 1)
            if t.how and t.how not in HOW:
                say(who + ": unknown how " + t.how)
            if t.verdict in ("differs", "fails"):
                if not t.reasons:
                    say(who + ": a %s needs a reason" % t.verdict)
                if t.witness is None:
                    say(who + ": a %s needs a witness" % t.verdict)
            if t.witness is not None:
                try:
                    rows_of(t.witness.sql)
                except FormatError as e:
                    say("%s: %s" % (who, e))
                for p in c.params:
                    if p not in t.witness.binds:
                        say("%s: the witness does not bind :%s" % (who, p))
                for p in t.witness.binds:
                    if p not in c.params:
                        say("%s: the witness binds an unknown :%s" % (who, p))
    return out


def load(path):
    """Parse a file."""
    with open(path, encoding="utf-8") as f:
        return parse(f.read(), path)


def main(argv):
    if len(argv) < 3 or argv[1] not in ("check", "format", "stat"):
        sys.stderr.write(__doc__)
        return 2
    bad, total = 0, {}
    for path in argv[2:]:
        cases = load(path)
        msgs = problems(cases, path)
        for m in msgs:
            print(m)
        bad += len(msgs)
        text = dump(cases)
        if argv[1] == "format":
            with open(path, "w", encoding="utf-8") as f:
                f.write(text)
        elif argv[1] == "check":
            with open(path, encoding="utf-8") as f:
                if f.read() != text:
                    print("%s: not in the canonical layout (casefile.py format)" % path)
                    bad += 1
        for c in cases:
            total["cases"] = total.get("cases", 0) + 1
            for t in c.targets:
                for k in ["targets", "verdict " + (t.verdict or "?")] + ["reason " + r for r in t.reasons]:
                    total[k] = total.get(k, 0) + 1
    if argv[1] == "stat":
        for k, v in sorted(total.items(), key=lambda kv: (kv[0].split()[0], -kv[1])):
            print("%6d  %s" % (v, k))
    return 1 if bad else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
