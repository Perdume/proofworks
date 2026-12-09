"""Extract the ABNF that emailguard is checked against, verbatim, from the RFC texts.

    python3 -I extract.py RFCDIR > grammar.abnf

RFCDIR holds rfc5234.txt, rfc5321.txt, rfc5322.txt, rfc6531.txt, rfc6532.txt and
rfc3629.txt as published at https://www.rfc-editor.org/rfc/rfcNNNN.txt. Each module
takes the rules reachable from its start symbols, as they appear in the RFC (page
breaks removed, comments kept). The only change is verified technical erratum 1908
to RFC 5322 (obs-FWS); the other verified technical errata of these RFCs do not touch
the rules used here (5321: 1683, Additional-Registered-Clauses; 5322: 1905,
obs-unstruct; 3979, received; 6639, zone; 6531: 7580 is wording only).

The HTML module is transcribed by hand from the HTML Standard ("valid email
address", https://html.spec.whatwg.org/multipage/input.html#valid-e-mail-address)
and RFC 1034 section 3.5, whose BNF it refers to.
"""
import re
import sys

RULE = re.compile(r"^( *)([A-Za-z][A-Za-z0-9-]*)\s*(=/|=)\s")


def text(path):
    """The RFC's lines as (line number, text), page breaks removed: the blank lines
    before the footer, the footer, the form feed, the header and the blank lines after."""
    lines = open(path, encoding="ascii").read().split("\n")
    drop = set()
    for i, l in enumerate(lines):
        if re.search(r"\[Page \d+\]$", l) and i + 2 < len(lines) and lines[i + 1].startswith("\f"):
            a = i
            while a > 0 and not lines[a - 1].strip():
                a -= 1
            b = i + 2
            if lines[i + 1].strip("\f").strip():
                b = i + 1  # header on the form feed line
            b += 1
            while b < len(lines) and not lines[b].strip():
                b += 1
            drop.update(range(a, b))
    return [(i + 1, l) for i, l in enumerate(lines) if i not in drop]


def rules(numbered, start=0):
    """[(name, op, [lines], lineno)] for every rule definition from line `start` on,
    dedented by the rule name's indentation."""
    nums = [n for n, _ in numbered]
    lines = [l for _, l in numbered]
    out = []
    i = next(k for k, n in enumerate(nums) if n >= start)
    while i < len(lines):
        m = RULE.match(lines[i])
        if not m:
            i += 1
            continue
        indent = len(m.group(1))
        body = [lines[i].rstrip()]
        j = i + 1
        while j < len(lines) and lines[j].strip() and not RULE.match(lines[j]):
            if len(lines[j]) - len(lines[j].lstrip()) <= indent:
                break
            body.append(lines[j].rstrip())
            j += 1
        out.append((m.group(2), m.group(3), [l[indent:] for l in body], nums[i]))
        i = j
    return out


def refs(body):
    s = "\n".join(re.sub(r";.*", "", re.sub(r'"[^"]*"', "", l)) for l in body)
    s = re.sub(r"<[^>]*>", "", s)
    s = RULE.sub("", s, count=1) if RULE.match(s) else s
    return {n.lower() for n in re.findall(r"(?<![%\w-])([A-Za-z][A-Za-z0-9-]*)", s)}


def closure(defs, starts, external=()):
    by = {}
    for d in defs:
        by.setdefault(d[0].lower(), []).append(d)
    want, todo = [], [s.lower() for s in starts]
    seen = set()
    while todo:
        n = todo.pop()
        if n in seen:
            continue
        seen.add(n)
        if n not in by:
            if n not in external:
                raise SystemExit(f"extract: rule {n} not found")
            continue
        for d in by[n]:
            want.append(d)
            body = list(d[2])
            body[0] = RULE.sub("", body[0], count=1)
            todo.extend(refs(body))
    return sorted(want, key=lambda d: d[3])


def emit(name, src, defs, fix=None):
    print(f";@module {name}")
    for n, op, body, line in defs:
        if fix and n in fix:
            print(f"; {src}:{line}, replaced by verified erratum {fix[n][0]}; the RFC text was:")
            for l in body:
                print(";" + l)
            print(fix[n][1])
        else:
            print(f"; {src}:{line}")
            for l in body:
                print(l)
    print()


def main(d):
    core_lines = text(f"{d}/rfc5234.txt")
    b1 = [n for n, l in core_lines if l.startswith("B.1.  Core Rules")][-1]
    core = rules(core_lines, b1)
    core = [r for r in core if r[0] != "LWSP"]  # not used, and its comment block is long
    CORE = {r[0].lower() for r in core}

    r5322 = rules(text(f"{d}/rfc5322.txt"))
    m5322 = closure(r5322, ["addr-spec", "mailbox"], CORE)

    r3629 = rules(text(f"{d}/rfc3629.txt"))
    m3629 = closure(r3629, ["UTF8-2", "UTF8-3", "UTF8-4"], CORE)

    r6532 = rules(text(f"{d}/rfc6532.txt"))
    m6532 = [r for r in r6532 if r[1] == "=/" and r[0] != "text"]
    m6532 += [r for r in r6532 if r[0] == "UTF8-non-ascii"]
    m6532.sort(key=lambda r: r[3])

    r5321 = rules(text(f"{d}/rfc5321.txt"))
    m5321 = closure(r5321, ["Mailbox"], CORE | {"atext"})

    r6531 = rules(text(f"{d}/rfc6531.txt"))
    m6531 = [r for r in r6531 if r[1] == "=/" and r[0] in ("sub-domain", "atext", "qtextSMTP")]

    print("; Generated by research/emailguard/spec/extract.py from the RFC texts. Do not edit.")
    print("; Modules: core (RFC 5234 B.1), rfc5322 (closure of addr-spec and mailbox),")
    print("; rfc6532 (UTF-8 extensions to RFC 5322), rfc3629 (UTF-8), rfc5321 (closure of")
    print("; Mailbox, atext from RFC 5322), rfc6531 (SMTPUTF8 extensions), html.")
    print()
    emit("core", "rfc5234.txt", core)
    emit(
        "rfc5322",
        "rfc5322.txt",
        m5322,
        {"obs-FWS": ("1908", "obs-FWS         =   1*([CRLF] WSP)")},
    )
    emit("rfc6532", "rfc6532.txt", m6532)
    emit("rfc3629", "rfc3629.txt", m3629)
    emit("rfc5321", "rfc5321.txt", m5321)
    emit("rfc6531", "rfc6531.txt", m6531)
    print(";@module html")
    print("; HTML Standard, 4.10.5.1.5 E-mail state, \"valid email address\":")
    print('email         = 1*( atext / "." ) "@" label *( "." label )')
    print("label         = let-dig [ [ ldh-str ] let-dig ]  ; limited to a length of 63 characters by RFC 1034 section 3.5")
    print("; atext       = < as defined in RFC 5322 section 3.2.3 >")
    print("; RFC 1034 3.5: <let-dig> ::= <letter> | <digit>")
    print("let-dig       = ALPHA / DIGIT")
    print("; RFC 1034 3.5: <ldh-str> ::= <let-dig-hyp> | <let-dig-hyp> <ldh-str>")
    print(";               <let-dig-hyp> ::= <let-dig> | \"-\"")
    print('ldh-str       = 1*( let-dig / "-" )')


if __name__ == "__main__":
    main(sys.argv[1])
