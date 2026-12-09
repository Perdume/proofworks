#!/usr/bin/env python3
"""Inputs of the differential record: every absolute WPT input, the SSRF
payload list, and RANDOM grammar-built URLs that stress the authority.

usage: gen_inputs.py <urltestdata.json> <urltestdata-javascript-only.json> <out.tsv> [N] [SEED]
"""
import json, os, random, sys
sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), "oracles"))
from esc import esc, unesc

wpt, wptjs, outp = sys.argv[1], sys.argv[2], sys.argv[3]
N = int(sys.argv[4]) if len(sys.argv) > 4 else 20000
SEED = int(sys.argv[5]) if len(sys.argv) > 5 else 1


def usv(s):
    return s.encode("utf-16", "surrogatepass").decode("utf-16", "replace")


inputs, seen = [], set()


def add(s, src):
    s = usv(s)
    if s not in seen:
        seen.add(s)
        inputs.append((s, src))


for f in (wpt, wptjs):
    for e in json.load(open(f, encoding="utf-8")):
        if isinstance(e, dict) and e.get("base") is None:
            add(e["input"], "wpt")
here = os.path.dirname(os.path.abspath(__file__))
for line in open(os.path.join(here, "payloads.txt"), encoding="utf-8"):
    line = line.rstrip("\n")
    if line and not line.startswith("#"):
        add(unesc(line), "payload")

R = random.Random(SEED)
SCHEMES = ["http", "https", "HTTP", "ws", "wss", "ftp", "file", "foo", "git+ssh", "hTTps", "", "h", "1http", "ht tp"]
SEPS = ["//", "//", "//", "//", "/", "///", "\\\\", "/\\", "\\/", "", ":", " //", "\t//", "/ /", "////", "\\"]
USERS = ["", "", "", "", "user@", "a:b@", "evil.com@", "a@b@", "a%40b@", "\\@", "@", ":@", "u:p:q@", "us er@", "ü@",
         "a\\b@", "evil.com:80@", "[::1]@", "x%2f@", "x/y@", "x#y@", "x?y@", "a;b@", "a\t@"]
HOSTS = ["example.com", "EXAMPLE.com", "localhost", "127.0.0.1", "2130706433", "0x7f.1", "0177.0.0.1", "127.1",
         "1.2.3.4.5", "[::1]", "[::ffff:127.0.0.1]", "[0:0::1]", "[::1%25eth0]", "[v1.x]", "１２７.０.０.１", "①②⑦.⓪.⓪.①",
         "a。b", "a．b", "a｡b", "xn--ls8h.la", "xn--", "XN--a", "faß.de", "İ.com", "Σ.com", "ΑΣ", "k.com", "ℂ",
         "%2e", "%41.com", "a%E3%80%82b", "%00", "a b", "a\tb", "a\nb", "a\\b", "a@b", "a:b", "a[b", "a]b", "a#b",
         "a?b", "a/b", "", "a..b", ".a", "a.", "0x", "0X1", "09", "4294967295", "4294967296", "[]", "[", "]", "[::1",
         "::1", "1.2.3.4", "evil.com", "a_b", "a-b", "a~b", "a!b", "a$b", "a&b", "a'b", "a(b)", "a*b", "a+b", "a,b",
         "a;b", "a=b", "a<b>", "a\"b", "a^b", "a`b", "a{b}", "a|b", "a%b", "a%2", "a%zz", "\u2100", "a\uff0fb",
         "a\uff20b", "a\ufe55b", "ﬀ", "\u00ad", "\u200b", "\u3000", "ｘ.com", "ß", "ⓔⓧ", "%ef%bc%8e"]
PORTS = ["", "", "", ":80", ":443", ":8080", ":0080", ":", ":65535", ":65536", ":8a", ":-1", ":1:2", ": 80", ":０"]
PATHS = ["", "/", "/x", "/a/b", "\\x", "/%2", "/%zz", "/@evil.com", "/..", "/./x", "?q", "#f", "/?a#b", "/ x", "/\t",
         "#@evil.com", "?@evil.com", "/\\evil.com", ";x", "/%00"]
SPECIAL = list("@:/\\?#[]%. \t\n\r\x00\x7f") + ["%2f", "%40", "%5c", "%3a", "。", "＠", "／", "\u200b", "\u00ad", "\ufeff"]

made = 0
while made < N:
    s = (R.choice(SCHEMES) + ":" if R.random() < 0.95 else "") + R.choice(SEPS) + R.choice(USERS) + \
        R.choice(HOSTS) + R.choice(PORTS) + R.choice(PATHS)
    if R.random() < 0.15:
        s = R.choice(HOSTS) + R.choice(HOSTS) if R.random() < 0.3 else s.replace("example", R.choice(HOSTS), 1)
    for _ in range(R.choice([0, 0, 0, 1, 1, 2, 3])):
        i = R.randrange(len(s) + 1)
        s = s[:i] + R.choice(SPECIAL) + s[i:]
    before = len(inputs)
    add(s, "random")
    made += len(inputs) - before

# Canonical URLs (what urlguard::check should accept) and one-edit near
# misses of them, so the real parsers are exercised on both sides of the
# strict subset's boundary.
import ipaddress
LDH = "abcdefghijklmnopqrstuvwxyz0123456789-_"
PCHAR = "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789-._~!$&'()*+,;=:@"


def canon_host():
    k = R.random()
    if k < 0.2:
        return ".".join(str(R.randrange(256)) for _ in range(4))
    if k < 0.3:
        v = R.getrandbits(128) if R.random() < 0.5 else R.choice([1, 0, (0xffff << 32) | R.getrandbits(32), 0xfe80 << 112 | R.getrandbits(16)])
        return "[" + ipaddress.IPv6Address(v).compressed + "]"
    labels = []
    for _ in range(R.choice([1, 2, 2, 3, 4])):
        labels.append("".join(R.choice(LDH) for _ in range(R.randrange(1, 12))))
    if labels[-1].isdigit() or labels[-1].startswith("0x"):
        labels[-1] += "z"
    h = ".".join(labels)
    return "".join(c.upper() if R.random() < 0.1 else c for c in h)


def canon_tail():
    t = ""
    for _ in range(R.choice([0, 1, 1, 2, 3])):
        t += "/" + "".join(R.choice(PCHAR) if R.random() < 0.9 else "%%%02X" % R.randrange(256) for _ in range(R.randrange(0, 8)))
    if R.random() < 0.3:
        t += "?" + "".join(R.choice(PCHAR + "/?") for _ in range(R.randrange(0, 10)))
    if R.random() < 0.2:
        t += "#" + "".join(R.choice(PCHAR + "/?") for _ in range(R.randrange(0, 10)))
    return t


EDITS = list("@:/\\?#[]%. \t0x-_") + ["%2e", "%40", "。", "\u00df", "\u0130", "xn--", "\u200b"]
for i in range(10000):
    s = R.choice(["http", "https", "HTTP", "Https"]) + "://" + canon_host()
    if R.random() < 0.3:
        s += ":" + str(R.choice([80, 443, 8080, 1, 65535, R.randrange(65536)]))
    s += canon_tail()
    if i % 2:
        j = R.randrange(len(s) + 1)
        op = R.random()
        if op < 0.6:
            s = s[:j] + R.choice(EDITS) + s[j:]
        elif op < 0.8 and j < len(s):
            s = s[:j] + s[j + 1:]
        elif j < len(s):
            s = s[:j] + R.choice(EDITS) + s[j + 1:]
    add(s, "canonical" if i % 2 == 0 else "near-miss")

with open(outp, "w", encoding="utf-8") as w:
    w.write("# differential inputs: %d WPT absolute, %d payloads, %d random, %d canonical, %d near-miss (seed %d)\n" % (
        sum(1 for _, s in inputs if s == "wpt"), sum(1 for _, s in inputs if s == "payload"),
        sum(1 for _, s in inputs if s == "random"), sum(1 for _, s in inputs if s == "canonical"),
        sum(1 for _, s in inputs if s == "near-miss"), SEED))
    for s, src in inputs:
        w.write(esc(s) + "\t" + src + "\n")
print(len(inputs), "inputs ->", outp)
