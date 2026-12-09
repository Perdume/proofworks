#!/usr/bin/env python3
"""Generate the data: URL differential corpus (deterministic).

Writes a JSON array of input strings, one per line:
  1. every input of WPT fetch/data-urls/resources/data-urls.json,
  2. hand-written adversarial inputs (base64 marker, fragment, '+', percent,
     whitespace, query, authority, dot segments, quoting, charset),
  3. grammar-generated inputs from a fixed seed.

Usage: gen_corpus.py WPT_DATA_URLS_JSON OUT_JSON
       gen_corpus.py --fresh SEED N OUT_JSON   (grammar-generated inputs only)
"""
import base64
import json
import random
import sys

wpt = [e[0] for e in json.load(open(sys.argv[1]))] if sys.argv[1] != "--fresh" else []

HAND = [
    # ;base64 marker spelling
    "data:;base64,PGI+", "data:; base64,PGI+", "data:;BASE64,PGI+", "data:;Base64,PGI+",
    "data:;base64 ,PGI+", "data:;base64\t,PGI+", "data:text/html;base64,PGI+",
    "data:text/html; base64,PGI+", "data:text/html;BASE64,PGI+", "data:text/html ;base64,PGI+",
    "data:text/html;base64 ,PGI+", "data:text/html;charset=utf-8;base64,PGI+",
    "data:text/html;base64;charset=utf-8,PGI+", "data:text/html;base64;,PGI+",
    "data:text/html;base64=,PGI+", "data:text/html;;base64,PGI+", "data:text/html;%20base64,PGI+",
    "data:text/html;base%36%34,PGI+", "data:text/html%3Bbase64,PGI+",
    # padding and whitespace inside base64
    "data:text/html;base64,PGI", "data:text/html;base64,PGI=", "data:text/html;base64,PGI==",
    "data:text/html;base64,PG I+", "data:text/html;base64,PG%20I+", "data:text/html;base64,PG%0AI+",
    "data:text/html;base64,PG%09I+", "data:text/html;base64,PG%0CI+", "data:text/html;base64,PGI%2B",
    "data:text/html;base64,PGI-", "data:text/html;base64,PGI_", "data:text/html;base64,P=GI+",
    "data:text/html;base64,PGI+=", "data:text/html;base64,PGI+==", "data:text/html;base64,PGI+===",
    "data:text/html;base64,=PGI+", "data:text/html;base64,PGI+#x", "data:text/html;base64,PGI+?x",
    "data:text/html;base64,PGI+?", "data:text/html;base64,PGI+#", "data:text/html;base64,PA==PGI+",
    "data:text/html;base64,PA=PGI+", "data:text/html;base64,P", "data:text/html;base64,PG",
    "data:text/html;base64,PGI+P", "data:text/html;base64,%50%47%49%2b", "data:text/html;base64,",
    "data:text/html;base64,%", "data:text/html;base64,PGI+%", "data:text/html;base64,PGI+%2",
    "data:text/html;base64,PGI+.", "data:text/html;base64,PGJvZHk+PHNjcmlwdD5hbGVydCgxKTwvc2NyaXB0Pg==",
    "data:image/svg+xml;base64,PHN2ZyBvbmxvYWQ9YWxlcnQoMSk+",
    # fragment / query / '+' / percent in plain bodies
    "data:,a#b", "data:,a%23b", "data:,a?b", "data:,a?b#c", "data:,a+b", "data:,a%2Bb", "data:,a%20b",
    "data:,a b", "data:,%", "data:,%%", "data:,%4", "data:,%4G", "data:,%41", "data:,%C3%A9",
    "data:,%FF", "data:,%E2%82", "data:,%u0041", "data:,é", "data:,†", "data:,💩", "data:,a\tb",
    "data:,a\nb", "data:,a\rb", "data:,a\x0cb", "data:,a\x00b", "data:,a\x7fb", "data:,<script>alert(1)</script>",
    "data:text/html,<script>alert(1)</script>", "data:text/html,%3Cscript%3Ealert(1)%3C/script%3E",
    "data:text/html,<b>#</b>", "data:,a#", "data:,#", "data:#,x", "data:?,x", "data:?a,x",
    "data:,a ?b", "data:,a  #b", "data:,a ", "data: ,x ", "data:,", "data:,,", "data:,,,",
    # mime type shapes
    "data:text/html,x", "data:TEXT/HTML,x", "data: text/html ,x", "data:text/html ,x",
    "data:text/html\t,x", "data:text/html\x0c,x", "data:text /html,x", "data:text/ html,x",
    "data:text\\html,x", "data:text/html/x,x", "data:text/html;,x", "data:text/html;;,x",
    "data:text/html;charset=utf-8,x", "data:text/html;charset=UTF-7,x", "data:text/html;CHARSET=x,x",
    "data:text/html;charset=\"utf-8\",x", "data:text/html;charset=\"a\\\"b\",x", "data:text/html;charset=a b,x",
    "data:text/html;charset=,x", "data:text/html;charset,x", "data:text/html;a=1;a=2,x",
    "data:text/html;a=\";\",x", "data:text/html;a=\",\",x", "data:text/html;a=%2C,x",
    "data:image/png;name=a.png;base64,iVBORw0KGgo=", "data:;charset=utf-8,x", "data:;x=y,x",
    "data:x,x", "data:x/,x", "data:/x,x", "data:/,x", "data:†/†,x", "data:text/é,x", "data:é/é,x",
    "data:text/html%00,x", "data:%74ext/html,x", "data:text%2Fhtml,x", "data:text/html%3Bx=y,x",
    "data:application/javascript,alert(1)", "data:application/x-javascript;base64,YWxlcnQoMSk=",
    "data:text/javascript;charset=utf-8;base64,YWxlcnQoMSk=",
    # scheme spelling and surrounding whitespace
    "DATA:,x", "Data:,x", " data:,x", "\tdata:,x", "\ndata:,x", "da\nta:,x", "da\tta:,x",
    "data\n:,x", "\x00data:,x", "data:,x\x00", "data:,x ", "data:,x\n", "\x7fdata:,x",
    "dat a:,x", "data :,x", "data;,x", "data,x", "datas:,x", "xdata:,x",
    # authority and hierarchical paths (URL parser territory)
    "data://,x", "data:///,x", "data:////,x", "data://x/,x", "data://x,x", "data://x:1/,x",
    "data://x:/,x", "data://x:a/,x", "data://x:65536/,x", "data://x:65535/,x", "data://u@x/,x",
    "data://u:p@x/,x", "data://@x/,x", "data://u@/,x", "data://[::1]/,x", "data://[::1/,x",
    "data://[1:2:3:4:5:6:7:8]/,x", "data://[::ffff:1.2.3.4]/,x", "data://[0:0::1]:80/,x",
    "data://x y/,x", "data://x%20y/,x", "data://x<y/,x", "data://x^y/,x", "data://é/,x",
    "data://text/html,x", "data://text/html;base64,PGI+", "data:/text/html,x",
    "data:/text/html;base64,PGI+", "data:/a/../text/html,x", "data:/./text/html,x",
    "data:/,a/../,b", "data:/,AAA/../,BBB", "data:/;base64,PGI+/../;base64,PHN2Zz4=",
    "data:/;base64,PGI+", "data:/,a/./b", "data:/,a/%2e%2e/b", "data:/,a/%2E./b", "data:/,a/.%2e/b",
    "data:/.//,x", "data:/,x y", "data:/,x\"y", "data:/,x{y}", "data:/,x^y", "data:/,x`y",
    "data:/,x?y z", "data:/,x#y", "data:/,é", "data://x/,a/../b", "data://x/;base64,PGI+/../PGI+",
    "data:/,x/..", "data:/,x/.", "data:/,/..", "data:/..,x", "data:/,..", "data://x/..,x",
    # data URLs inside wrappers that some backends unwrap
    "<data:,x>", "URL:data:,x", " <data:,x> ", "<URL:data:,x>",
    # charset confusion (UTF-7 and duplicate parameters)
    "data:text/html;charset=utf-8;CHARSET=UTF-7,x", "data:text/html;charset=UTF-7;charset=utf-8,x",
    "data:text/plain;charset=UTF-7,+ADw-script+AD4-", "data:text/html,<b>\n</b>",
]

PREFIX = ["data:"] * 14 + ["DATA:", "Data:", " data:", "data:\t", "\ndata:", "data://", "data:/",
          "data:///", "data://x/", "data://u@x/", "data://[::1]/", "data:/./", "data:/../", "data:/a/../"]
TYPES = ["", "", "", "text/html", "text/html", "text/plain", "image/png", "image/svg+xml",
         "TEXT/HTML", "text/html ", " text/html", "text / html", "text/html\x0c", "text/javascript",
         "application/json", "x", "†/†", "text/html%20", "text\\html", "image/gif", "text/xml",
         "application/octet-stream", "text/html\t", "te\nxt/html", "text/ht%6Dl"]
PARAMS = [";charset=utf-8", ";charset=UTF-7", "; charset=x", ";charset=\"x\"", ";a=b", ";a=\",\"",
          ";base64x", ";x=;y", ";", ";;", ";name=a b", ";charset= x", ";CHARSET=X", ";a", ";=b",
          ";a=b ", ";a=\"b", ";a=\\\"b\\\"", ";a=%22", ";charset=utf-8;charset=x"]
MARKERS = ["", "", "", ";base64", ";base64", ";base64", ";BASE64", "; base64", ";base64 ",
           ";  base64  ", ";base64;", "; BaSe64", ";base 64", ";%62ase64", "%3Bbase64", ";base64=",
           ";base64;base64", ";\tbase64", ";base64\t", " ;base64"]
PAYLOADS = [b"<b>", b"X", b"<script>alert(1)</script>", b"\xff\x00", b"a+b", b"a b", b"",
            b"<svg onload=alert(1)>", b"#", b"%", b"?q", b"\xc3\xa9", b"\x00\x01\x02",
            b"ab", b"abc", b"abcd", b"\xfb\xff", b"\xfa"]
SUFFIX = ["", "", "", "", "#x", "#", "?y", "?y#z", " ", "\n", "%23x", "#<script>", " ?",
          " #f", "\t", "%"]


def b64_variants(rnd, payload):
    std = base64.b64encode(payload).decode()
    v = [std, std.rstrip("="), std + "=", std.replace("+", "-").replace("/", "_"),
         " ".join(std), std.replace("=", "%3D"), std.replace("+", "%2B"), std[:1] + "%20" + std[1:],
         std[:2] + "\n" + std[2:], std[:2] + "\x0c" + std[2:], std + "#frag", std + "?q",
         "=" + std, std[:1] + "=" + std[1:], std + "!", std.lower(), std + std,
         "".join("%%%02X" % ord(c) for c in std)]
    return rnd.choice(v)


def plain_variants(rnd, payload):
    raw = payload.decode("latin-1")
    pct = "".join("%%%02X" % b for b in payload)
    mixed = "".join(chr(b) if 0x21 <= b < 0x7F and chr(b) not in "%#?" else "%%%02X" % b for b in payload)
    utf8 = payload.decode("utf-8", "replace")
    return rnd.choice([raw, pct, mixed, utf8, mixed.replace("%20", "+"), mixed.replace("+", "%2B")])


def generated(n, seed=20261209):
    rnd = random.Random(seed)
    out = []
    for _ in range(n):
        typ = rnd.choice(TYPES)
        params = "".join(rnd.choice(PARAMS) for _ in range(rnd.choice([0, 0, 1, 1, 2])))
        marker = rnd.choice(MARKERS)
        payload = rnd.choice(PAYLOADS)
        if "base64" in marker.lower() or rnd.random() < 0.15:
            body = b64_variants(rnd, payload)
        else:
            body = plain_variants(rnd, payload)
        comma = "," if rnd.random() > 0.03 else rnd.choice(["", "%2C", ",,"])
        out.append(rnd.choice(PREFIX) + typ + params + marker + comma + body + rnd.choice(SUFFIX))
    return out


def main():
    seen, corpus = set(), []
    # `gen_corpus.py --fresh SEED N OUT`: only grammar-generated inputs.
    if sys.argv[1] == "--fresh":
        seed, n, out = int(sys.argv[2]), int(sys.argv[3]), sys.argv[4]
        for s in generated(n, seed):
            if s not in seen:
                seen.add(s)
                corpus.append(s)
        with open(out, "w") as f:
            f.write("[\n" + ",\n".join(json.dumps(s, ensure_ascii=True) for s in corpus) + "\n]\n")
        print(f"fresh corpus: {len(corpus)} inputs (seed {seed})")
        return
    for s in wpt + HAND + generated(2400):
        if s not in seen:
            seen.add(s)
            corpus.append(s)
    with open(sys.argv[2], "w") as f:
        f.write("[\n")
        f.write(",\n".join(json.dumps(s, ensure_ascii=True) for s in corpus))
        f.write("\n]\n")
    print(f"corpus: {len(corpus)} inputs ({len(wpt)} WPT, {len(HAND)} hand-written)")


if __name__ == "__main__":
    main()
