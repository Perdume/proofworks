"""Deterministic test strings for textmeasure's platform units (X weighted
length, SMS segments, CP949 / EUC-KR bytes).

One string per line as a JSON string (`json.dumps(s, ensure_ascii=False)`:
quotes, backslashes and C0 controls escaped, everything else as UTF-8).
The pieces concentrate where the rules are delicate: URLs with and without a
protocol (TLD list, IDN and punycode labels, t.co, ports, paths with
parentheses, trailing punctuation, what may precede them), emoji twemoji 11
knows and newer ones, NFD Hangul and other text NFC changes, the GSM 03.38
basic and extension tables next to look-alikes, the 160/153 and 70/67
boundaries, KS X 1001 and CP949-only Hangul, Hanja and symbols.

  python3 -I corpus.py COUNT SEED > corpus.txt
"""
import json
import random
import sys

WORDS = [
    "hello", "Hi", "the", "a", "x", "abc", "OK", "2026", "#tag", "@user", "$TSLA", "e-mail", "--", "...",
    "\uc548\ub155\ud558\uc138\uc694", "\ud55c\uae00", "\ub620", "\ud58f", "\ubdc1", "\u6f22\u5b57", "\u65e5\u672c\u8a9e",
    "\u3053\u3093\u306b\u3061\u306f", "\u0645\u0631\u062d\u0628\u0627", "\u05e9\u05dc\u05d5\u05dd", "\u041f\u0440\u0438\u0432\u0435\u0442",
    "\u0928\u092e\u0938\u094d\u0924\u0947", "\u0e2a\u0e27\u0e31\u0e2a\u0e14\u0e35", "caf\u00e9", "cafe\u0301", "\u00e7a", "\u00c7a",
    "\u1112\u1161\u11ab\u1100\u1173\u11af", "\u1100\u1161", "\u0958", "\u2126", "\u212b", "\uff21\uff22",
]
EMOJI = [
    "\U0001f600", "\U0001f44d", "\U0001f44d\U0001f3fd", "\u2764\ufe0f", "\u2764", "\U0001f1f0\U0001f1f7",
    "\U0001f468\u200d\U0001f469\u200d\U0001f467", "\U0001f468\u200d\U0001f469\u200d\U0001f467\u200d\U0001f466",
    "\U0001f3f3\ufe0f\u200d\U0001f308", "\U0001f3f4\U000e0067\U000e0062\U000e0073\U000e0063\U000e0074\U000e007f",
    "#\ufe0f\u20e3", "1\u20e3", "\U0001fae0", "\U0001f979", "\U0001f9d1\u200d\U0001f4bb", "\U0001f408\u200d\u2b1b",
    "\u263a", "\u263a\ufe0f", "\u00a9", "\u00ae\ufe0f", "\ufe0f", "\u200d", "\U0001f46e\u200d\u2640\ufe0f",
    "\U0001f469\U0001f3fe\u200d\u2695\ufe0f", "\ue50a",
]
URLS = [
    "http://test.co", "https://example.com", "https://example.com/path/to?q=1&x=y#frag", "example.com",
    "www.example.co.uk/a_(b)", "http://en.wikipedia.org/wiki/Primer_(film)", "https://t.co/abc123", "t.co/abc",
    "http://t.co/abcdefghijklmnopqrstuvwxyz0123456789ABCDEFGH", "https://\ud55c\uad6d.\ud55c\uad6d", "http://\ub124\uc774\ubc84.com",
    "xn--3e0b707e.com", "https://xn--bcher-kva.example", "example.com:8080/x", "http://localhost:3000", "foo.bar",
    "a.b.c.d.museum", "https://example.com.", "example.com/,", "(https://example.com)", "\"example.com\"",
    "user@example.com", "-example.com", "_example.com", "/example.com", "http://www.twitter.com/jack",
    "https://foo.\u0645\u0648\u0642\u0639/", "\u2066http://foobar.\u067e\u0627\u06a9\u0633\u062a\u0627\u0646/\u2069",
    "https://example.com/@user/", "https://a.co/" + "x" * 80, "example.COM", "EXAMPLE.com/Path", "\uff21.com",
    "http://\U0001f600.com", "\U0001f600example.com", "a\u3002b.com", "https://dev.to", "foo.zip", "foo.onion",
    "https://exa_mple.com", "https://ex-ample.com", "abc.xn--p1ai", "example.com/\u0444\u0430\u0439\u043b",
]
SPECIAL = [
    " ", " ", " ", "\n", "\r\n", "\t", "\u00a0", "\u3000", "\u200b", "\ufeff", "\ufffe", "\uffff", "\u202a",
    "\u202e", "\u2066", "\u061c", "\u200e", "\u2028", "\u2013", "\u2014", "\u2019", "\u201c", "\u2026", "\u2032",
    "\u20ac", "\u00a3", "\u00a5", "\u00a4", "[", "]", "{", "}", "~", "^", "|", "\\", "\x0c", "`", "@", "$", "_",
    "\u00e8", "\u00e9", "\u00f9", "\u00ec", "\u00f2", "\u00c7", "\u00e7", "\u00d8", "\u00c5", "\u0394", "\u03a6",
    "\u0393", "\u039b", "\u03a9", "\u03a0", "\u03a8", "\u03a3", "\u0398", "\u039e", "\u00c6", "\u00df", "\u00a1",
    "\u00bf", "\u00e4", "\u00f6", "\u00f1", "\u00fc", "\u00e0", "\u00a7", "\u00e2", "\u00ea", "\u03b1",
    "\u2460", "\u2605", "\u00b0", "\u00b1", "\u00d7", "\u2192", "\u3131", "\u314f", "\u3164", "\u00b7", "\u2022",
    "\u2015", "\u2025", "\uff5e", "\u300c", "\u300d", "\u3008", "\u00b4", "\u02c7", "\u2121", "\u33a1", "\u2603",
    "\U00020000", "\U0001d11e", "\U000e0041", "\x00", "\x1b", "\x7f", "\u0085",
]


def rand_cp(rng):
    while True:
        cp = rng.choice([rng.randrange(0x20, 0x7F), rng.randrange(0xA0, 0x2000), rng.randrange(0x2000, 0x3400),
                         rng.randrange(0xAC00, 0xD7A4), rng.randrange(0x4E00, 0xA000), rng.randrange(0x1F300, 0x1FB00),
                         rng.randrange(0x0, 0x110000)])
        if not 0xD800 <= cp < 0xE000:
            return chr(cp)


def piece(rng):
    r = rng.random()
    if r < 0.30:
        return rng.choice(WORDS)
    if r < 0.45:
        return rng.choice(EMOJI)
    if r < 0.60:
        return rng.choice(URLS)
    if r < 0.85:
        return rng.choice(SPECIAL)
    return rand_cp(rng)


def gsm_text(rng, n):
    basic = "@\u00a3$\u00a5\u00e8\u00e9\u00f9\u00ec\u00f2\u00c7\n\u00d8\u00f8\r\u00c5\u00e5\u0394_\u03a6\u0393\u039b\u03a9\u03a0\u03a8\u03a3\u0398\u039e\u00c6\u00e6\u00df\u00c9 !\"#\u00a4%&'()*+,-./0123456789:;<=>?\u00a1ABCDEFGHIJKLMNOPQRSTUVWXYZ\u00c4\u00d6\u00d1\u00dc\u00a7\u00bfabcdefghijklmnopqrstuvwxyz\u00e4\u00f6\u00f1\u00fc\u00e0"
    ext = "\x0c^{}\\[~]|\u20ac"
    return "".join(rng.choice(ext) if rng.random() < 0.1 else rng.choice(basic) for _ in range(n))


def one(rng):
    r = rng.random()
    if r < 0.50:
        k = rng.choice([1, 1, 2, 3, 4, 5, 8, 13])
        sep = rng.choice(["", " ", " ", "\n"])
        return sep.join(piece(rng) for _ in range(k))
    if r < 0.72:
        # Around the SMS boundaries: GSM text of 150..310 septets, sometimes
        # with one non-GSM character or an emoji placed near a boundary.
        s = gsm_text(rng, rng.choice([rng.randint(150, 165), rng.randint(300, 312)]))
        if rng.random() < 0.5:
            at = rng.randint(0, len(s))
            s = s[:at] + rng.choice(EMOJI + ["\u00e7", "\u2019", "\uac00", "`"]) + s[at:]
        return s
    if r < 0.80:
        # Korean legacy text: KS X 1001 and CP949-only Hangul, Hanja, symbols,
        # ASCII, now and then a character neither has.
        k = rng.randint(1, 50)
        out = []
        for _ in range(k):
            q = rng.random()
            if q < 0.50:
                out.append(chr(rng.randrange(0xAC00, 0xD7A4)))
            elif q < 0.78:
                out.append(chr(rng.randrange(0x20, 0x7F)))
            elif q < 0.80:
                out.append(chr(rng.randrange(0x4E00, 0x9FA6)))
            elif q < 0.88:
                out.append(rng.choice("\u3131\u314f\u3164\u00b7\u2022\u2015\u2025\uff5e\u300c\u300d\u3008\u00b4\u02c7\u2121\u33a1\u2460\u2605\u00b0\u00b1\u00d7\u2192\u20ac\u00ae\u327e\u00a0\u00e9\u0410\u03b1\u3042\u30a2"))
            elif q < 0.99:
                out.append(rng.choice(" \n"))
            else:
                out.append(rng.choice(EMOJI + ["\u2014", "\u2019", "\u00e7", "\U00020000", "\u1100\u1161"]))
        return "".join(out)
    if r < 0.90:
        # UCS-2 around 70/67/134/201 units.
        n = rng.choice([rng.randint(60, 75), rng.randint(128, 140)])
        out = []
        while sum(len(p.encode("utf-16-le")) // 2 for p in out) < n:
            out.append(rng.choice(["\uac00", "\ud55c", "a", " ", "\U0001f600", "\U0001f44d\U0001f3fd", "\U0001f1f0\U0001f1f7",
                                   "\U0001f468\u200d\U0001f469\u200d\U0001f467", "e\u0301", "\u20ac"]))
        return "".join(out)
    # Long posts around 280 weighted characters (validRangeEnd).
    k = rng.randint(130, 300)
    filler = ["a", "a", "a", "\uac00", " ", "\U0001f600", "\u1100\u1161", "e\u0301"]
    return "".join(rng.choice(filler) if rng.random() > 0.03 else rng.choice(URLS) + " " for _ in range(k))


def main():
    count, seed = int(sys.argv[1]), int(sys.argv[2])
    rng = random.Random(seed)
    out = []
    for _ in range(count):
        s = one(rng)
        out.append(json.dumps(s, ensure_ascii=False) + "\n")
    sys.stdout.buffer.write("".join(out).encode("utf-8"))


main()
