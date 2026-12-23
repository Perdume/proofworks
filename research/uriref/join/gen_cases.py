#!/usr/bin/env python3
"""Write cases.jsonl: the (base, reference) pairs the join oracles resolve.

Deterministic (fixed seed), so `make oracle-drift.uriref` re-derives the same
corpus. Hand-picked bases x hand-picked references (RFC 3986 section 5.4,
traps that separate WHATWG, RFC 3986, Python urljoin and Go ResolveReference)
plus random references and random bases built from the same trap pieces.
Run with: python3 -I gen_cases.py
Fresh random cases for `make verify-full` instead (written to DIR/cases.jsonl):
  python3 -I gen_cases.py --random SEED COUNT DIR
"""
import json
import os
import random
import sys

HERE = os.path.dirname(os.path.abspath(__file__))

BASES = [
    "http://a/b/c/d;p?q",
    "http://a/b/c/d;p?q#f",
    "https://example.com/docs/guide/intro.html",
    "https://example.com/docs/guide/",
    "https://example.com",
    "https://example.com/",
    "HTTP://Example.COM:80/A/b",
    "https://user:pass@example.com:8443/a/b?x=1#top",
    "http://[::1]:8080/a/b",
    "http://h/a//b/c",
    "http://h/a/b/",
    "http://h/%7Euser/a%2Fb/c",
    "http://h/a b/c",
    "http://h/\u00e9/\u00fc?q=\u00e4",
    "http://h/a/b?",
    "http://h/a/b#",
    "ftp://ftp.example.com/pub/dir/file.txt",
    "ws://h/socket/x",
    "file:///home/u/a/b.txt",
    "file:///C:/Users/u/a.txt",
    "file://server/share/a",
    "s3://bucket/dir/key.txt",
    "git+https://github.com/o/r/tree/main/docs",
    "gs://bucket/a/b",
    "foo://h/a/b/c",
    "foo:/a/b/c",
    "foo:a/b/c",
    "mailto:user@example.com",
    "urn:isbn:0451450523",
    "data:text/plain,hello",
    "javascript:void(0)",
    "about:blank",
    "chrome-extension://abcdef/pages/p.html",
    "jar:file:/a/b.jar!/c/d",
    "http://h",
    "http://h?q",
    "http://h#f",
    "http://h/a/b/c/d/e/f",
    "svn+ssh://h/repo/trunk/x",
    "itms-services://?action=download",
    "/a/b/c",
    "a/b/c",
    "//h/a/b",
]

REFS = [
    # RFC 3986 section 5.4.1 and 5.4.2
    "g:h", "g", "./g", "g/", "/g", "//g", "?y", "g?y", "#s", "g#s", "g?y#s", ";x", "g;x",
    "g;x?y#s", "", ".", "./", "..", "../", "../g", "../..", "../../", "../../g",
    "../../../g", "../../../../g", "/./g", "/../g", "g.", ".g", "g..", "..g", "./../g",
    "./g/.", "g/./h", "g/../h", "g;x=1/./y", "g;x=1/../y", "g?y/./x", "g?y/../x",
    "g#s/./x", "g#s/../x", "http:g",
    # same scheme, other case, other schemes
    "https:g", "HTTP:g", "http:/g", "http://g", "http:", "https://other.example/x",
    "ftp:g", "file:g", "foo:g", "s3:g", "mailto:x@y", "javascript:alert(1)", "data:,x",
    # network-path and slashes
    "///g", "////g", "//g/./h/../i", "//g:80/x", "//g:x/", "//u@g", "//U:P@G/x",
    "//[::1]/x", "//[v1.x]/", "//[1.2.3.4]/", "//[::1", "//::1]/", "//\u2100/x",
    "g//h", "g///h", "/g//h", "a/../../b//c", "//", "/", "/.", "/..", "./", "../../..",
    # backslashes
    "\\g", "\\\\g\\h", "..\\g", "g\\h", ".\\g", "/\\g", "\\/g",
    # whitespace and controls
    " g", "g ", " ", "\tg", "g\th", "g\nh", "\ng", "g\r\n", "\x00g", "g\x7fh", "\x0cg",
    # percent-encoding
    "g h", "g%20h", "%zz", "%", "g%2", "%41", "%2e%2e/g", ".%2e/g", "%2E", "g%2Fh",
    "%7Eu", "~u", "\u00e9", "%C3%A9", "\u4e2d\u6587", "g?\u00e9", "g#\u00e9", "g? x",
    "g# x", "g?%zz", "g#%zz", "g{x}", "g|x", "g^x", "g`x", "g<x>", "g\"x", "g'x",
    "g!$&()*+,;=x", "g@x", "@g", "g:x", "./g:x", "1a:b", "a_b:c", "a b:c", ":g", "-:x",
    "?", "#", "?#", "g?", "g#", "??", "##", "?y?z", "#s#t",
    # file and drive letters
    "C:/x", "c|/x", "/C:/x", "C:x", "//./x", "file:///D:/y", "file:z",
    "\uff0e\uff0e/g", "\u3002/g", "*",
]

# Hosts in brackets, against the first base: what is an address inside them
# (Go: netip.ParseAddr; Python: ipaddress and the IPvFuture pattern), and what
# may stand around them.
BRACKETED = [
    "[::]", "[::1]:80", "[::1]:", "[::1]:x", "[::1]x", "x[::1]", "u@x[::1]:8", "[[::1]", "[::1]]",
    "][::1]", "[", "]", "][", "[]", "[]:80",
    "[1:2:3:4:5:6:7:8]", "[1:2:3:4:5:6:7::]", "[::2:3:4:5:6:7:8]", "[1::3:4:5:6:7:8]",
    "[1:2:3:4:5:6:7]", "[1:2:3:4:5:6:7:8:9]", "[1:2:3:4::5:6:7:8]", "[1::2::3]", "[:1::2]",
    "[1::2:]", "[:::1]", "[12345::]", "[0000::1]", "[ABCD::ef]", "[g::1]", "[1]", "[1:2]",
    "[::1.2.3.4]", "[::ffff:1.2.3.4]", "[1:2:3:4:5:6:1.2.3.4]", "[1:2:3:4:5:1.2.3.4]",
    "[1:2:3:4:5:6:7:1.2.3.4]", "[::1.2.3]", "[::1.2.3.04]", "[::1.2.3.256]", "[::1.2.3.4:5]",
    "[1.2.3.4]:80", "[1.2.3]", "[1.2.3.4.5]", "[01.2.3.4]", "[localhost]", "[v1.x]:80", "[vF.a:b]", "[v.x]",
    "[fe80::1%25en0]", "[fe80::1%25]", "[fe80::1%25a%20b]", "[fe80::1%en0]", "[fe80::1%25%zz]",
    "[%25en0]", "[fe80::%31]", "[::1%25a.b:c]", "[1.2.3.4%25x]", "[::1%25a%25b]",
]

PIECES = [
    "", "g", "h", "x", ".", "..", "/", "//", "///", "\\", "?", "#", "?y", "#s", ";x", ":",
    "@", "%2e", "%2E%2e", "%2F", "%zz", "%", "%41", " ", "\t", "\n", "\u00e9", "\u00c4",
    "\u2100", "[", "]", "[::1]", "h:80", "h:x", "u@h", "x:y", "1a:", "http:", "HTTP:",
    "https:", "file:", "mailto:", "C:", "c|", "~", "{", "|", "^", "`", "<", ">", '"',
    "'", "*", "!", "$", "&", "=", "+", ",", "\u00a0", "\x00", "\x7f", "\u3002", "\uff0e",
    "\u4e2d", "%7e", "%25", "a", "b", "./", "../",
]

SCHEMES = ["http", "https", "HTTP", "ftp", "file", "ws", "s3", "foo", "mailto", "urn",
           "data", "git+ssh", "svn", "itms-services", "sftp", "nntp", "telnet"]
AUTHS = ["a", "h:80", "u:p@h", "[::1]", "H", "\u00e9.example", "h:", "[v1.x]", "", "h%41", "[::1", "[1.2.3.4]", "h:8x"]


def rand_ref(rng):
    return "".join(rng.choice(PIECES) for _ in range(rng.randint(1, 7)))


def rand_bracketed(rng):
    """A network-path reference whose host is close to an address in brackets."""
    if rng.random() < 0.7:  # groups of an IPv6 address, one `::`, maybe an IPv4 tail
        groups = [rng.choice(["0", "1", "a", "FF", "0db8", "ffff", "12345", "g"][: 8 if rng.random() < 0.2 else 6])
                  for _ in range(rng.randint(0, 9))]
        if rng.random() < 0.6:
            groups.insert(rng.randint(0, len(groups)), "")
            if rng.random() < 0.7:
                groups[:1] = ["", ""] if groups[0] == "" else groups[:1]
                groups[-1:] = ["", ""] if groups[-1] == "" else groups[-1:]
        if rng.random() < 0.3:
            groups.append(rng.choice(["1.2.3.4", "1.2.3.4", "255.255.255.255", "1.2.3", "01.2.3.4", "1.2.3.256", "1..2.3"]))
        host = ":".join(groups)
    else:
        host = "".join(rng.choice(["1", "::", ":", ".", "1.2.3.4", "v1.", "x", "[", "]", "%41", ""]) for _ in range(rng.randint(0, 5)))
    zone = rng.choice([""] * 6 + ["%25en0", "%25", "%en0", "%25a%20b", "%25a%41", "%25a.b:c"])
    before = rng.choice([""] * 6 + ["x", "u@", "]", "%41"])
    after = rng.choice([""] * 6 + [":80", ":", ":x", "x", "]"])
    return "//" + before + "[" + host + zone + "]" + after + rng.choice(["", "/", "/x"])


def rand_base(rng):
    scheme = rng.choice(SCHEMES)
    form = rng.random()
    if form < 0.6:
        head = scheme + "://" + rng.choice(AUTHS)
        path = "".join(rng.choice(["/a", "/b", "/", "/.", "/..", "/c;p", "/%2F", "/\u00e9", "/ "]) for _ in range(rng.randint(0, 4)))
    elif form < 0.8:
        head = scheme + ":"
        path = "/" + "/".join(rng.choice(["a", "b", ".", ".."]) for _ in range(rng.randint(0, 3)))
    else:
        head = scheme + ":"
        path = rng.choice(["x", "x/y", "a@b", "a:b/c", ""])
    tail = rng.choice(["", "", "?q", "#f", "?q#f", "?", "#"])
    return head + path + tail


def fresh(seed, count, out_dir):
    """COUNT random pairs: random bases and hand-picked ones, random references, one in five an address in brackets."""
    rng = random.Random(seed)
    os.makedirs(out_dir, exist_ok=True)
    with open(os.path.join(out_dir, "cases.jsonl"), "w", encoding="utf-8") as f:
        for _ in range(count):
            b = rand_base(rng) if rng.random() < 0.5 else rng.choice(BASES)
            r = rng.choice([rand_ref, rand_ref, rand_ref, rand_bracketed, lambda g: g.choice(REFS + ["//" + h for h in BRACKETED])])(rng)
            f.write(json.dumps([b, r], ensure_ascii=True) + "\n")
    print(f"wrote {count} random cases (seed {seed}) to {out_dir}")


def main():
    if len(sys.argv) == 5 and sys.argv[1] == "--random":
        fresh(int(sys.argv[2]), int(sys.argv[3]), sys.argv[4])
        return
    rng = random.Random(20261209)
    cases = []
    seen = set()

    def add(b, r):
        if (b, r) not in seen:
            seen.add((b, r))
            cases.append((b, r))

    for b in BASES:
        for r in REFS:
            add(b, r)
    for _ in range(2500):
        add(rng.choice(BASES), rand_ref(rng))
    for _ in range(1500):
        add(rand_base(rng), rng.choice(REFS) if rng.random() < 0.5 else rand_ref(rng))
    for host in BRACKETED:
        add(BASES[0], "//" + host + "/x")
    with open(os.path.join(HERE, "cases.jsonl"), "w", encoding="utf-8") as f:
        for b, r in cases:
            f.write(json.dumps([b, r], ensure_ascii=True) + "\n")
    print(f"wrote {len(cases)} cases")


if __name__ == "__main__":
    main()
