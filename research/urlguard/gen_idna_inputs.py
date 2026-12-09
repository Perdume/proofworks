#!/usr/bin/env python3
"""Inputs of the urllib3/requests IDNA record (tests/data/pyclients-idna-record.tsv):
http(s) URLs whose host exercises urllib3's call into idna 3.20 -- every WPT
IdnaTestV2/toascii input and every Unicode IdnaTestV2 input as a host, then
N random hosts built from pools aimed at each IDNA 2008 rule: lowercasing
(Kelvin sign, dotted I, final sigma), NFC, hyphens, leading marks, CONTEXTJ
(ZWJ/ZWNJ after viramas and joining letters), CONTEXTO (middle dot, keraia,
geresh, katakana middle dot, Arabic-Indic digits), the Bidi rule, A-labels
(valid, non-canonical, upper case), the 63-octet label limit, and code points
that idna 3.20 (Unicode 18) allows but CPython 3.13 (Unicode 15.1) does not know.

usage: python3 -E -P gen_idna_inputs.py <crate dir> <out.tsv> [N] [SEED]"""
import os, random, sys, unicodedata
sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), "oracles"))
from esc import esc, unesc
from idna import idnadata

assert sys.version_info[:3] == (3, 13, 18) and unicodedata.unidata_version == "15.1.0"
assert idnadata.__version__ == "18.0.0"
crate, outp = sys.argv[1], sys.argv[2]
N = int(sys.argv[3]) if len(sys.argv) > 3 else 12000
SEED = int(sys.argv[4]) if len(sys.argv) > 4 else 1

inputs, seen = [], set()


def add(s, src):
    if s not in seen:
        seen.add(s)
        inputs.append((s, src))


for name, src in (("wpt-idna.tsv", "wpt-idna"), ("uts46-conformance.tsv", "uts46")):
    for line in open(os.path.join(crate, "tests", "data", name), encoding="utf-8"):
        if line.startswith("#") or not line.strip():
            continue
        h = unesc(line.rstrip("\n").split("\t")[0])
        add("http://" + h + "/", src)

newer = [c for a, b in ((r >> 32, r & 0xFFFFFFFF) for r in idnadata.codepoint_classes["PVALID"])
         for c in range(a, b) if unicodedata.category(chr(c)) == "Cn"]
P = {
    "ascii": "abcxyz0189-",
    "upper": "ABKXZ",
    "latin": "äöüßéñçøåæœ",
    "latinup": "ÄÖÜÉÑÇØÅÆŒẞ",
    "lowerspecial": "KÅΩİΣẞ",
    "greek": "αβγσςΣΑ",
    "cyr": "абвгдАБ",
    "cjk": "中文日本",
    "kana": "ひらカタ",
    "hangul": "한국",
    "joiner": "‌‍",
    "virama": "्்്",
    "indic": "कषतமலக",
    "arabic": "بيتاءـكم",
    "harakat": "َِّ",
    "contexto": "·͵׳״・",
    "l": "l",
    "an": "٠١٩",
    "ean": "۰۱۹",
    "hebrew": "שלוםא",
    "hebmark": "ִּ",
    "marks": "̣́̈",
    "nfcpair": "aeo",
    "bad": "!_% 。．․\U0001f600♥\u0080­​",
    "newer": "".join(chr(c) for c in newer[::max(1, len(newer) // 40)]),
}
KEYS = list(P)
R = random.Random(SEED)


def label():
    k = R.random()
    if k < 0.06:  # A-labels: real, upper case, broken
        u = "".join(R.choice(P[R.choice(["latin", "greek", "cjk", "arabic", "hebrew", "kana"])]) for _ in range(R.randint(1, 6)))
        try:
            a = "xn--" + u.encode("punycode").decode()
        except UnicodeError:
            a = "xn--abc"
        return R.choice([a, a.upper(), a[:-1], a + "a", "xn--", "xn--a", "xn---", "xn--K", "xn--" + R.choice("ab9") + "-",
                         "xn--zca", "Kn--zca", "xn--ls8h"])
    if k < 0.10:  # hyphen positions
        return R.choice(["ä-", "-ä", "äb--c", "ab--ä", "KK--a", "a-ä-b"])
    if k < 0.14:  # length limit around 63 octets after punycode
        n = R.randint(50, 64)
        return "ä" * R.randint(1, 3) + "a" * (n - 3)
    if k < 0.24:  # CONTEXTJ shapes
        return R.choice(["क्‍ष", "क्‌ष", "क‍ष", "ب‌ي", "بَ‌َي", "ا‌ب",
                         "ب‌ا", "‌ب", "ب‌", "a‌b", "ت‍", "‍"]) + R.choice(["", "", "a", "ب"])
    if k < 0.34:  # CONTEXTO shapes
        return R.choice(["l·l", "a·l", "l·", "͵α", "͵a", "͵", "א׳", "a״", "׳",
                         "・カ", "・", "・・", "a・ひ", "٠١", "٠۰",
                         "۰۱", "ب٠", "ب۰"])
    if k < 0.46:  # Bidi
        return "".join(R.choice(P[R.choice(["hebrew", "arabic", "an", "ean", "ascii", "hebmark", "harakat", "marks", "latin"])])
                       for _ in range(R.randint(1, 5)))
    n = R.randint(1, 8)
    pools = R.sample(KEYS, R.randint(1, 3))
    s = "".join(R.choice(P[R.choice(pools)]) for _ in range(n))
    if "nfcpair" in pools and R.random() < 0.5:
        s += R.choice(P["marks"])
    return s


fixed = len(inputs)
while len(inputs) < fixed + N:
    host = ".".join(label() for _ in range(R.choice([1, 1, 2, 2, 3])))
    if R.random() < 0.05:
        host += "."
    pre = R.choice(["http://", "http://", "https://", "HTTP://", "http://u:p@", ""])
    post = R.choice(["/", "/", ":8080/", "/x?y", ""])
    add(pre + host + post, "random")

with open(outp, "w", encoding="utf-8") as w:
    w.write("# urllib3 IDNA inputs: %d WPT idna, %d Unicode IdnaTestV2, rest random (seed %d)\n"
            % (sum(1 for _, s in inputs if s == "wpt-idna"), sum(1 for _, s in inputs if s == "uts46"), SEED))
    w.write("# input\tsource\n")
    for s, src in inputs:
        w.write(esc(s) + "\t" + src + "\n")
print(len(inputs), "inputs ->", outp)
