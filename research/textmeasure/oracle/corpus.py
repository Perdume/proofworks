#!/usr/bin/env python3
"""Deterministic test strings for the grapheme and width oracles.

    python3 -I corpus.py [COUNT [SEED]] > corpus.txt

One string per line, as space-separated hex code points (no surrogates). The
committed tests/data/corpus.txt is COUNT=15000, SEED=17; verify-full draws fresh
seeds. Strings mix the code points where the rules are delicate: Hangul jamo,
Indic consonants, viramas and conjunct linkers, prepend and spacing marks, emoji
with modifiers, variation selectors and ZWJ, regional indicators, tags, controls,
format and bidi characters, plus uniformly random code points.
"""
import random
import sys

R = lambda lo, hi: list(range(lo, hi + 1))  # noqa: E731

POOLS = {
    "ascii": R(0x20, 0x7E),
    "control": [0x00, 0x09, 0x0A, 0x0D, 0x1B, 0x7F, 0x85, 0x9F, 0x0B, 0x0C],
    "hangul": R(0xAC00, 0xAC40) + R(0xD7A0, 0xD7A3) + [0xAC00 + 28 * k for k in range(0, 399, 7)],
    "jamo_l": R(0x1100, 0x115F) + R(0xA960, 0xA97C),
    "jamo_v": R(0x1160, 0x11A7) + R(0xD7B0, 0xD7C6),
    "jamo_t": R(0x11A8, 0x11FF) + R(0xD7CB, 0xD7FB),
    "cjk": R(0x4E00, 0x4E20) + R(0x3040, 0x3060) + R(0xFF01, 0xFF20) + R(0x3000, 0x3003) + [0x20000, 0x2A700, 0x31350],
    "ambiguous": [0x00A1, 0x00B0, 0x00B1, 0x2460, 0x2605, 0x0391, 0x0410, 0x2500, 0x203B, 0x00D7, 0x2121, 0xE000],
    "mark": R(0x0300, 0x0310) + [0x20DD, 0x20E3, 0x0483, 0x0488, 0x05B0, 0x064B, 0x0E31, 0x0E34, 0x1AB0, 0xFE20],
    "spacing": [0x0903, 0x093B, 0x093E, 0x0940, 0x0949, 0x09BE, 0x0B3E, 0x0E33, 0x0EB3, 0x1031, 0x102B, 0x11000, 0x16F51, 0xAA7B],
    "indic_cons": R(0x0915, 0x0939) + R(0x0995, 0x09B9) + R(0x0A95, 0x0AB9) + R(0x0D15, 0x0D3A) + R(0x1000, 0x1020),
    "indic_virama": [0x094D, 0x09CD, 0x0ACD, 0x0B4D, 0x0C4D, 0x0D4D, 0x0D3B, 0x0D3C, 0x1039, 0x103A, 0x17D2, 0x1A60, 0x0E3A, 0xA8C4, 0x11046],
    "indic_misc": [0x093C, 0x0901, 0x0902, 0x0951, 0x200C, 0x200D, 0x094D, 0x0300, 0x09BC, 0x0A3C, 0x0B3C, 0x1B44],
    "prepend": R(0x0600, 0x0605) + [0x06DD, 0x070F, 0x0890, 0x08E2, 0x110BD, 0x110CD, 0x0D4E, 0x111C2, 0x11A3A],
    "emoji": [0x1F600, 0x1F44D, 0x1F468, 0x1F469, 0x1F467, 0x1F466, 0x2764, 0x263A, 0x2639, 0x1F3F3, 0x1F308,
              0x1F3F4, 0x2620, 0x1F525, 0x1F9D1, 0x1F91D, 0x231A, 0x231B, 0x2B50, 0x2194, 0x00A9, 0x00AE, 0x203C,
              0x1F004, 0x1F170, 0x1FAF8, 0x1F9AF, 0x1FADC, 0x1F1E6, 0x1F6B6, 0x2695, 0x2640, 0x2642, 0x27A1,
              0x1F32B, 0x1F441, 0x1F5E8, 0x0023, 0x002A, 0x0030, 0x0039, 0x1FBFA, 0x1FC00, 0x1F10D],
    "emoji_mod": R(0x1F3FB, 0x1F3FF),
    "vs": [0xFE0E, 0xFE0F, 0xFE00, 0xE0100, 0x180B, 0x180F],
    "zwj": [0x200D],
    "ri": R(0x1F1E6, 0x1F1FF),
    "tag": [0xE0001, 0xE0020, 0xE0041, 0xE0067, 0xE0062, 0xE0065, 0xE006E, 0xE007F, 0xE0030, 0xE007A],
    "format": [0x200B, 0x200C, 0x200E, 0x200F, 0x202A, 0x202E, 0x2066, 0x2069, 0x2060, 0x2061, 0x2064, 0xFEFF,
               0x00AD, 0x061C, 0x180E, 0x115F, 0x3164, 0xFFA0, 0x034F, 0x17B4, 0x1D173, 0x2028, 0x2029, 0x00A0,
               0x3000, 0x2000, 0x205F, 0xFFF9, 0x13430, 0x1BCA0, 0xE0080],
    "thai_lao": R(0x0E01, 0x0E10) + [0x0E30, 0x0E32, 0x0E33, 0x0E40, 0x0EB2, 0x0EB3, 0x0E47],
    "misc": [0x0D4E, 0x0F84, 0x1B03, 0x1B35, 0x1BAA, 0x11F42, 0x16D6B, 0x10D69, 0x1E4EC, 0x11B60, 0x16D67],
}
NAMES = sorted(POOLS)


def rand_cp(rnd):
    while True:
        c = rnd.randrange(0x110000)
        if not 0xD800 <= c <= 0xDFFF:
            return c


def emoji_seq(rnd):
    out = []
    for k in range(rnd.randint(1, 4)):
        if k:
            out.append(0x200D)
        out.append(rnd.choice(POOLS["emoji"]))
        if rnd.random() < 0.3:
            out.append(rnd.choice(POOLS["emoji_mod"]))
        if rnd.random() < 0.4:
            out.append(rnd.choice([0xFE0F, 0xFE0E]))
        if rnd.random() < 0.1:
            out.append(0x20E3)
    return out


def flag_tags(rnd):
    spec = [rnd.choice([0xE0067, 0xE0062, 0xE0065, 0xE006E, 0xE0073, 0xE0063, 0xE0074, 0xE0031])
            for _ in range(rnd.randint(0, 8))]
    return [0x1F3F4] + spec + ([0xE007F] if rnd.random() < 0.8 else [])


def hangul(rnd):
    out = [rnd.choice(POOLS["jamo_l"]) for _ in range(rnd.randint(0, 2))]
    out += [rnd.choice(POOLS["jamo_v"]) for _ in range(rnd.randint(0, 2))]
    out += [rnd.choice(POOLS["jamo_t"]) for _ in range(rnd.randint(0, 2))]
    if rnd.random() < 0.5:
        out.insert(rnd.randint(0, len(out)), rnd.choice(POOLS["hangul"]))
    return out


def conjunct(rnd):
    out = [rnd.choice(POOLS["indic_cons"])]
    for _ in range(rnd.randint(1, 3)):
        for _ in range(rnd.randint(0, 2)):
            out.append(rnd.choice(POOLS["indic_misc"]))
        out.append(rnd.choice(POOLS["indic_virama"]))
        for _ in range(rnd.randint(0, 1)):
            out.append(rnd.choice(POOLS["indic_misc"]))
        out.append(rnd.choice(POOLS["indic_cons"]))
    if rnd.random() < 0.4:
        out.append(rnd.choice(POOLS["spacing"]))
    return out


STRUCTURED = [emoji_seq, flag_tags, hangul, conjunct]


def one(rnd):
    out = []
    target = rnd.randint(1, 10)
    while len(out) < target:
        r = rnd.random()
        if r < 0.25:
            out += rnd.choice(STRUCTURED)(rnd)
        elif r < 0.35:
            out.append(rand_cp(rnd))
        else:
            out.append(rnd.choice(POOLS[rnd.choice(NAMES)]))
    return out


def main():
    count = int(sys.argv[1]) if len(sys.argv) > 1 else 15000
    seed = int(sys.argv[2]) if len(sys.argv) > 2 else 17
    rnd = random.Random(seed)
    w = sys.stdout.write
    for _ in range(count):
        w(" ".join("%04X" % c for c in one(rnd)) + "\n")


if __name__ == "__main__":
    main()
