#!/usr/bin/env python3
"""Python's vobject as an independent reader (and writer) for vcardkit.

    oracle.py read FILE...            one line per contact, as vcardkit's tests print them
    oracle.py write DIR N SEED        N files with random Korean contacts: two in three
                                      written by vobject (vCard 3.0), one in three by the
                                      vCard 2.1 writer below (quoted-printable whose soft
                                      line breaks fall anywhere, also inside a character)

vobject parses every file (readComponents with transform=False and allowQP=True:
unfolding, quoted-printable soft line breaks and decoding, CHARSET, groups,
parameters, TEXT unescaping); this script only picks the values out. In
vCard 3.0 and 4.0, N and ADR parts are split with vobject.vcard.splitFields
(a part that vobject splits into a list at commas is joined back with ",");
vCard 2.1 has no comma lists, so there they are split, like ORG in every
version, with vobject.vcard.splitComponents (a comma is text). Trailing empty
ORG units are dropped; CATEGORIES is vobject's list (empty items dropped).
Line breaks inside a value are read as LF.

Each contact line is tab-separated: file name, VERSION, FN, the five N parts,
TEL, EMAIL, ORG, TITLE, NOTE, BDAY, CATEGORIES, URL, UID, ADR, the number of
PHOTO properties. A list is joined with "|"; a TEL or EMAIL is
"TYPES:LABEL:VALUE" (TYPE values, PREF and 2.1 bare parameters, upper case,
sorted, joined with ","; LABEL from the X-ABLabel of the same group, Apple's
_$!<Other>!$_ as Other); an ADR
is "TYPES:LABEL:" and its seven parts joined with ":". Text escapes
backslash, tab, CR, LF, "|" and ":" as \\\\ \\t \\r \\n \\p \\c. A missing value is
empty. crates/vcardkit/tests/oracle.rs prints the same lines from
vcardkit::read, and research/vcardkit/compare.sh diffs the two.

Pinned in requirements.txt (vobject 0.9.12 on Python 3.13).
"""
import io
import os
import random
import sys

import vobject
from vobject.vcard import splitComponents, splitFields

SKIP_BARE = {"QUOTED-PRINTABLE", "BASE64", "8BIT", "7BIT", "B"}


def e(s) -> str:
    s = "" if s is None else str(s)
    s = s.replace("\r\n", "\n").replace("\r", "\n")
    return (s.replace("\\", "\\\\").replace("\t", "\\t").replace("\n", "\\n").replace("|", "\\p")
            .replace(":", "\\c"))


def text(line) -> str:
    v = line.value
    if isinstance(v, bytes):
        v = v.decode("utf-8", "replace")
    return v


def types(line) -> str:
    t = set()
    for v in line.params.get("TYPE", []):
        t.update(x.strip().upper() for x in v.split(",") if x.strip())
    if "PREF" in line.params:
        t.add("PREF")
    for s in line.singletonparams:
        if s.upper() not in SKIP_BARE:
            t.add(s.upper())
    return ",".join(sorted(t))


def joined(part) -> str:
    return ",".join(part) if isinstance(part, list) else part


def contact_line(name: str, card) -> str:
    c = card.contents
    labels = {}
    for line in c.get("x-ablabel", []):
        if line.group:
            lab = text(line)
            # Apple's built-in labels are written _$!<Other>!$_.
            if lab.startswith("_$!<") and lab.endswith(">!$_") and len(lab) >= 8:
                lab = lab[4:-4]
            labels.setdefault(line.group.lower(), lab)

    def label(line):
        return labels.get(line.group.lower(), "") if line.group else ""

    def first(key):
        v = c.get(key)
        return text(v[0]) if v else ""

    # vCard 2.1 has no comma lists inside N and ADR parts.
    split = splitComponents if first("version") == "2.1" else splitFields
    n = [""] * 5
    if c.get("n"):
        parts = split(c["n"][0].value)
        for i, p in enumerate(parts[:5]):
            n[i] = joined(p)
    org = []
    if c.get("org"):
        org = splitComponents(c["org"][0].value)
        while org and org[-1] == "":
            org.pop()
    cats = []
    for line in c.get("categories", []):
        v = line.value
        cats.extend(x for x in (v if isinstance(v, list) else [v]) if x != "")
    tels = [f"{types(t)}:{e(label(t))}:{e(text(t))}" for t in c.get("tel", [])]
    mails = [f"{types(m)}:{e(label(m))}:{e(text(m))}" for m in c.get("email", [])]
    adrs = []
    for a in c.get("adr", []):
        parts = [joined(p) for p in split(a.value)][:7]
        parts += [""] * (7 - len(parts))
        adrs.append(f"{types(a)}:{e(label(a))}:" + ":".join(e(p) for p in parts))
    row = [
        name, e(first("version")), e(first("fn")), *[e(x) for x in n],
        "|".join(tels), "|".join(mails), "|".join(e(x) for x in org), e(first("title")),
        "|".join(e(text(x)) for x in c.get("note", [])), e(first("bday")), "|".join(e(x) for x in cats),
        "|".join(e(text(x)) for x in c.get("url", [])), e(first("uid")), "|".join(adrs), str(len(c.get("photo", []))),
    ]
    return "\t".join(row)


def read(paths):
    for p in paths:
        with open(p, encoding="utf-8", newline="") as fh:
            data = fh.read()
        name = os.path.basename(p)
        for card in vobject.readComponents(io.StringIO(data), transform=False, allowQP=True):
            if card.name == "VCARD":
                print(contact_line(name, card))


# Text that breaks careless writers: Hangul (3 octets), NFD jamo, emoji
# (4 octets), every TEXT escape, line breaks, quotes, colons, "|".
PIECES = ["가", "한", "글", "똠", "뷁", "학부모", "가람초등학교", "1학년 2반", "\u1112\u1161\u11ab", "😀", "🎄", "é", "a",
          "Z", "0", " ", ",", ";", "\\", ":", "\"", "\n", "(", ")", "~", "·", "–", "|", "👨\u200d👩\u200d👧"]
FAMILY = ["김", "이", "박", "최", "남궁", "황보", "제갈", "Smith", "선우"]
GIVEN = ["민수", "서연", "지우", "하늘", "John", "길동", "예린"]
PHONES = ["010-1234-5678", "01098765432", "+82 10-2222-3333", "02-123-4567", "031)987-6543", "1588-1234",
          "+1 202-555-0123", "070.1234.5678", "모름", "010-1234-567"]


def rtext(rng: random.Random, n: int) -> str:
    s = "".join(rng.choice(PIECES) for _ in range(1 + rng.randrange(n))).strip()
    return s or "글"


def contact(rng: random.Random, i: int) -> dict:
    d = {"family": rng.choice(FAMILY), "given": rng.choice(GIVEN)}
    d["fn"] = d["family"] + d["given"] if rng.random() < 0.7 else rtext(rng, 12)
    d["tels"] = [(rng.choice(["CELL", "HOME", "WORK", ""]), rng.choice(PHONES)) for _ in range(rng.randrange(4))]
    d["label"] = rtext(rng, 4).replace("\n", " ") if d["tels"] and rng.random() < 0.3 else None
    d["emails"] = [f"u{i}.{k}@example.com" for k in range(rng.randrange(3))]
    if rng.random() < 0.6:
        d["org"] = [rtext(rng, 6), rtext(rng, 4)] if rng.random() < 0.5 else [rtext(rng, 8)]
    if rng.random() < 0.5:
        d["title"] = rtext(rng, 6)
    if rng.random() < 0.6:
        d["note"] = rtext(rng, 80)
    if rng.random() < 0.4:
        d["bday"] = f"{1950 + rng.randrange(60)}-{1 + rng.randrange(12):02d}-{1 + rng.randrange(28):02d}"
    if rng.random() < 0.4:
        d["cats"] = [rtext(rng, 3).replace("\n", " ") for _ in range(1 + rng.randrange(3))]
    if rng.random() < 0.3:
        d["url"] = f"https://example.com/{i}?q={rng.randrange(1000)}"
    if rng.random() < 0.3:
        d["adr"] = [rtext(rng, 10), rtext(rng, 3), rtext(rng, 3), f"{rng.randrange(100000):05d}"]
    d["uid"] = f"py-{i}@example.com"
    return d


def write_vobject(d: dict) -> str:
    card = vobject.vCard()
    card.add("n").value = vobject.vcard.Name(family=d["family"], given=d["given"])
    card.add("fn").value = d["fn"]
    for k, (kind, num) in enumerate(d["tels"]):
        t = card.add("tel")
        t.value = num
        if kind:
            t.type_param = kind
        if k == 0 and d["label"]:
            t.group = "item1"
            lab = card.add("x-ablabel")
            lab.value = d["label"]
            lab.group = "item1"
    for m in d["emails"]:
        x = card.add("email")
        x.value = m
        x.type_param = "INTERNET"
    if "org" in d:
        card.add("org").value = d["org"]
    if "title" in d:
        card.add("title").value = d["title"]
    if "note" in d:
        card.add("note").value = d["note"]
    if "bday" in d:
        card.add("bday").value = d["bday"]
    if "cats" in d:
        card.add("categories").value = d["cats"]
    if "url" in d:
        card.add("url").value = d["url"]
    if "adr" in d:
        street, city, region, code = d["adr"]
        a = card.add("adr")
        a.value = vobject.vcard.Address(street=street, city=city, region=region, code=code, country="대한민국")
        a.type_param = "HOME"
    card.add("uid").value = d["uid"]
    return card.serialize()


def qp76(head: str, value: str) -> str:
    """vCard 2.1 quoted-printable: soft line breaks every 76 characters of
    the value, wherever they fall (also inside a character's octets)."""
    toks = []
    raw = value.replace("\n", "\r\n").encode()
    for k, b in enumerate(raw):
        last = k == len(raw) - 1
        if 33 <= b <= 126 and b != 61 or (b == 32 and not last):
            toks.append(chr(b))
        else:
            toks.append("=%02X" % b)
    out, line = [], ""
    for t in toks:
        if len(line) + len(t) > 75:
            out.append(line + "=")
            line = ""
        line += t
    out.append(line)
    cs = "" if value.isascii() else ";CHARSET=UTF-8"
    return f"{head}{cs};ENCODING=QUOTED-PRINTABLE:" + "\r\n".join(out) + "\r\n"


def esc21(s: str, comma=False) -> str:
    s = s.replace("\\", "\\\\").replace(";", "\\;")
    return s.replace(",", "\\,") if comma else s


def write_21(d: dict) -> str:
    out = "BEGIN:VCARD\r\nVERSION:2.1\r\n"
    out += qp76("N", f"{esc21(d['family'])};{esc21(d['given'])};;;")
    out += qp76("FN", esc21(d["fn"]))
    for k, (kind, num) in enumerate(d["tels"]):
        head = ("item1." if k == 0 and d["label"] else "") + "TEL" + (f";{kind}" if kind else "")
        out += qp76(head, esc21(num)) if not num.isascii() else f"{head}:{esc21(num)}\r\n"
        if k == 0 and d["label"]:
            out += qp76("item1.X-ABLabel", esc21(d["label"]))
    for m in d["emails"]:
        out += f"EMAIL;INTERNET:{m}\r\n"
    if "org" in d:
        out += qp76("ORG", ";".join(esc21(x) for x in d["org"]))
    if "title" in d:
        out += qp76("TITLE", esc21(d["title"]))
    if "note" in d:
        out += qp76("NOTE", esc21(d["note"]))
    if "bday" in d:
        out += f"BDAY:{d['bday']}\r\n"
    if "cats" in d:
        out += qp76("CATEGORIES", ",".join(esc21(x, True) for x in d["cats"]))
    if "url" in d:
        out += f"URL:{d['url']}\r\n"
    if "adr" in d:
        street, city, region, code = d["adr"]
        out += qp76("ADR;HOME", ";".join(["", "", esc21(street), esc21(city), esc21(region), code, "대한민국"]))
    out += f"UID:{d['uid']}\r\nEND:VCARD\r\n"
    return out


def write(dirname: str, n: int, seed: int):
    os.makedirs(dirname, exist_ok=True)
    rng = random.Random(seed)
    for i in range(n):
        cards = [contact(rng, i * 10 + k) for k in range(1 + rng.randrange(3))]
        if i % 3 == 2:
            body, tag = "".join(write_21(d) for d in cards), "py21"
        else:
            body, tag = "".join(write_vobject(d) for d in cards), "py30"
        with open(os.path.join(dirname, f"{tag}-{seed}-{i:03d}.vcf"), "w", encoding="utf-8", newline="") as fh:
            fh.write(body)


def main():
    if len(sys.argv) >= 2 and sys.argv[1] == "read":
        read(sys.argv[2:])
    elif len(sys.argv) == 5 and sys.argv[1] == "write":
        write(sys.argv[2], int(sys.argv[3]), int(sys.argv[4]))
    else:
        sys.exit(__doc__)


if __name__ == "__main__":
    main()
