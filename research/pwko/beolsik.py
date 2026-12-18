#!/usr/bin/env python3
"""An independent 2-beolsik (KS X 5002) decoder, the oracle for pwko::beolsik.

    beolsik.py syllables          every syllable 가..힣 with its keys: "syl<TAB>keys"
    beolsik.py random N SEED      N random key strings and what they decode to
    beolsik.py decode FILE        "keys<TAB>decoded" for each line of FILE

Written apart from crates/pwko/src/beolsik.rs, from different sources:

  * syllables are taken apart and put together by Unicode (NFD/NFC), and each
    jamo is found by its Unicode name (HANGUL LETTER KIYEOK-SIOS is typed as
    KIYEOK then SIOS), instead of pwko's index arithmetic and tables;
  * decoding parses a run of jamo with look-ahead (a consonant after a vowel is
    a final unless a vowel follows it), instead of pwko's key-by-key automaton.

The typing rules both follow (pwko's beolsik.rs says the same):
ㅂㅈㄷㄱㅅㅛㅕㅑㅐㅔ on qwertyuiop, ㅁㄴㅇㄹㅎㅗㅓㅏㅣ on asdfghjkl, ㅋㅌㅊㅍㅠㅜㅡ on
zxcvbnm; Shift+QWERT gives ㅃㅉㄸㄲㅆ, Shift+OP gives ㅒㅖ, other capitals are
their small letters; two vowels make ㅘㅙㅚㅝㅞㅟㅢ; two consonants after a
vowel make a final cluster unless a vowel follows the second; a consonant
with no vowel after it stands alone (rt is ㄱㅅ); anything else is kept as it
is and ends the syllable.
"""
import random
import sys
import unicodedata

ROWS = [("qwertyuiop", "ㅂㅈㄷㄱㅅㅛㅕㅑㅐㅔ"), ("asdfghjkl", "ㅁㄴㅇㄹㅎㅗㅓㅏㅣ"), ("zxcvbnm", "ㅋㅌㅊㅍㅠㅜㅡ")]
SHIFT = {"Q": "ㅃ", "W": "ㅉ", "E": "ㄸ", "R": "ㄲ", "T": "ㅆ", "O": "ㅒ", "P": "ㅖ"}
LAYOUT = {k: j for keys, jamo in ROWS for k, j in zip(keys, jamo)}
LAYOUT.update(SHIFT)
for k in "ASDFGHJKLZXCVBNMYUI":
    LAYOUT[k] = LAYOUT[k.lower()]
KEY_OF = {}
for k, j in LAYOUT.items():
    if k.islower() or k in SHIFT:
        KEY_OF[j] = k
# Vowels typed with two keys (KS X 5002).
VOWEL_PAIRS = {"ㅘ": "ㅗㅏ", "ㅙ": "ㅗㅐ", "ㅚ": "ㅗㅣ", "ㅝ": "ㅜㅓ", "ㅞ": "ㅜㅔ", "ㅟ": "ㅜㅣ", "ㅢ": "ㅡㅣ"}
JOIN_VOWEL = {v: k for k, v in VOWEL_PAIRS.items()}


def name(j):
    """The short Unicode name of a jamo: KIYEOK, KIYEOK-SIOS, WA..."""
    n = unicodedata.name(j)
    for p in ("HANGUL LETTER ", "HANGUL CHOSEONG ", "HANGUL JUNGSEONG ", "HANGUL JONGSEONG "):
        if n.startswith(p):
            return n[len(p):]
    raise ValueError(n)


def letter(short):
    return unicodedata.lookup("HANGUL LETTER " + short)


def is_vowel(j):
    return "HANGUL JUNGSEONG " + name(j) in _JUNG


_JUNG = {unicodedata.name(chr(c)) for c in range(0x1161, 0x1176)}
_FINALS = {name(chr(c)) for c in range(0x11A8, 0x11C3)}
_INITIALS = {name(chr(c)) for c in range(0x1100, 0x1113)}


def jamo_keys(j):
    """Keys of one compatibility jamo."""
    if j in KEY_OF:
        return KEY_OF[j]
    if j in VOWEL_PAIRS:
        return "".join(KEY_OF[p] for p in VOWEL_PAIRS[j])
    parts = name(j).split("-")
    assert len(parts) == 2, j
    return "".join(KEY_OF[letter(p)] for p in parts)


def syllable_keys(s):
    out = ""
    for cj in unicodedata.normalize("NFD", s):
        out += jamo_keys(letter(name(cj)))
    return out


def final_of(a, b):
    """The final cluster a+b, or None."""
    short = name(a) + "-" + name(b)
    return letter(short) if short in _FINALS else None


def compose(cho, vowel, final):
    s = unicodedata.lookup("HANGUL CHOSEONG " + name(cho)) + unicodedata.lookup("HANGUL JUNGSEONG " + name(vowel))
    if final:
        s += unicodedata.lookup("HANGUL JONGSEONG " + name(final))
    out = unicodedata.normalize("NFC", s)
    assert len(out) == 1, (cho, vowel, final)
    return out


def parse(run):
    """Decode a run of jamo (no other characters in between)."""
    out, i, n = [], 0, len(run)

    def vowel_at(k):
        return k < n and is_vowel(run[k])

    def consonant_at(k):
        return k < n and not is_vowel(run[k])

    while i < n:
        j = run[i]
        if is_vowel(j):
            i += 1
            if vowel_at(i) and j + run[i] in JOIN_VOWEL:
                j = JOIN_VOWEL[j + run[i]]
                i += 1
            out.append(j)
        elif vowel_at(i + 1) and name(j) in _INITIALS:
            cho, vowel = j, run[i + 1]
            i += 2
            if vowel_at(i) and vowel + run[i] in JOIN_VOWEL:
                vowel = JOIN_VOWEL[vowel + run[i]]
                i += 1
            final = None
            if consonant_at(i) and name(run[i]) in _FINALS and not vowel_at(i + 1):
                final = run[i]
                i += 1
                if consonant_at(i) and not vowel_at(i + 1):
                    both = final_of(final, run[i])
                    if both:
                        final = both
                        i += 1
            out.append(compose(cho, vowel, final))
        else:
            out.append(j)
            i += 1
    return "".join(out)


def decode(keys):
    out, run = [], []
    for k in keys:
        if k in LAYOUT:
            run.append(LAYOUT[k])
        else:
            out.append(parse(run))
            run = []
            out.append(k)
    out.append(parse(run))
    return "".join(out)


def random_keys(rng):
    letters = "qwertyuiopasdfghjklzxcvbnm"
    r = rng.random()
    n = rng.randint(1, 24)
    if r < 0.6:
        # mostly letters, as Hangul typed on QWERTY would be
        pool = letters * 6 + "QWERTOP" * 2 + "ASDKLZM" + "0123456789 !.-_"
    elif r < 0.9:
        # alternating consonant and vowel keys, the shape of real syllables
        cons, vow = "qwertasdfgzxcvQWERT", "yuiophjklbnmOP"
        out = ""
        while len(out) < n:
            out += rng.choice(cons) + rng.choice(vow) + (rng.choice(cons) if rng.random() < 0.5 else "")
            if rng.random() < 0.2:
                out += rng.choice(cons)
        return out[:n]
    else:
        pool = "".join(chr(c) for c in range(33, 127))
    return "".join(rng.choice(pool) for _ in range(n))


def main(argv):
    if argv == ["syllables"]:
        for c in range(0xAC00, 0xD7A4):
            s = chr(c)
            keys = syllable_keys(s)
            assert decode(keys) == s, (s, keys, decode(keys))
            print(f"{s}\t{keys}")
    elif len(argv) == 3 and argv[0] == "random":
        rng = random.Random(int(argv[2]))
        for _ in range(int(argv[1])):
            k = random_keys(rng)
            print(f"{k}\t{decode(k)}")
    elif len(argv) == 2 and argv[0] == "decode":
        with open(argv[1], encoding="utf-8") as f:
            for line in f.read().split("\n"):
                if line:
                    print(f"{line}\t{decode(line)}")
    else:
        sys.exit(__doc__)


if __name__ == "__main__":
    main(sys.argv[1:])
