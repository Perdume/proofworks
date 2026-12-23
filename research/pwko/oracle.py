#!/usr/bin/env python3
"""zxcvbn 4.5.0 (pinned in requirements.txt) with exactly the lists of pwko's zxcvbn profile.

    oracle.py score FILE          one line per password in FILE (hex UTF-8 per line)
    oracle.py gen N SEED          N password-like strings, hex, one per line
    oracle.py corpus              the committed corpus: EXAMPLES, then gen 2000 20261211

`score` prints, for each password, tab-separated:

    hex(password)  guesses_log10 (%.12f)  score  sequence

where the sequence is `;`-joined `pattern:i:j` items, with `:list:rank:r:l33t`
for dictionary matches (r = reversed, l33t = the substitutions), and
`:graph:turns:shifted` for spatial ones. crates/pwko/tests/oracle.rs prints
the same for pwko's zxcvbn profile and compares.

zxcvbn's own lists are replaced in place (its functions keep a reference to
the dict) by pwko's: english_wikipedia, female_names, surnames, male_names
from crates/pwko/data, in that order. zxcvbn's `passwords` and
`us_tv_and_film` lists are not used (README.md says why).
"""
import pathlib
import random
import sys

ROOT = pathlib.Path(__file__).resolve().parents[2]
DATA = ROOT / "crates" / "pwko" / "data"
LISTS = ["english_wikipedia", "female_names", "surnames", "male_names"]
LIMIT = 100


def load():
    from zxcvbn import matching
    import zxcvbn

    words = {name: (DATA / f"{name}.txt").read_text(encoding="utf-8").split() for name in LISTS}
    matching.RANKED_DICTIONARIES.clear()
    for name in LISTS:
        matching.RANKED_DICTIONARIES[name] = matching.build_ranked_dict(words[name])
    return zxcvbn.zxcvbn, words


def item(m):
    s = f"{m['pattern']}:{m['i']}:{m['j']}"
    if m["pattern"] == "dictionary":
        sub = ",".join(f"{k}{v}" for k, v in m.get("sub", {}).items())
        s += f":{m['dictionary_name']}:{m['rank']}:{int(bool(m['reversed']))}:{sub}"
    elif m["pattern"] == "spatial":
        s += f":{m['graph']}:{m['turns']}:{m['shifted_count']}"
    return s


def score(path):
    zx, _ = load()
    out = sys.stdout
    for line in pathlib.Path(path).read_text().split("\n"):
        if not line:
            continue
        pw = bytes.fromhex(line).decode("utf-8")
        r = zx(pw, max_length=LIMIT)
        seq = ";".join(item(m) for m in r["sequence"])
        out.write(f"{line}\t{r['guesses_log10']:.12f}\t{r['score']}\t{seq}\n")


# Pieces passwords are made of, so that every matcher has work.
KEYS = ["qwerty", "asdf", "zxcvbn", "1qaz", "qazwsx", "!@#$", "7896", "2580", "poiuy", ";lkj", "QWERTY", "1q2w3e", "aoeu", "741852"]
SEQS = ["abcd", "1234", "9876", "acegi", "zyx", "ABC", "13579", "xyz"]
SEPS = ["", "", "", ".", "-", "/", " ", "_"]
L33T = {"a": "4@", "e": "3", "i": "1!|", "l": "1|7", "o": "0", "s": "$5", "t": "+7", "g": "69", "b": "8", "z": "2", "x": "%", "c": "({[<"}
ODD = "~`^&*()_+=[]{}|;:'\",<>?/\\"


def word(rng, words):
    name = rng.choice(LISTS)
    lst = words[name]
    w = lst[min(int(rng.expovariate(1 / 800)), len(lst) - 1)]
    r = rng.random()
    if r < 0.2:
        w = w.capitalize()
    elif r < 0.25:
        w = w.upper()
    elif r < 0.3:
        w = "".join(c.upper() if rng.random() < 0.3 else c for c in w)
    if rng.random() < 0.2:
        w = "".join(rng.choice(L33T[c]) if c in L33T and rng.random() < 0.6 else c for c in w)
    if rng.random() < 0.1:
        w = w[::-1]
    return w


def piece(rng, words):
    r = rng.random()
    if r < 0.35:
        return word(rng, words)
    if r < 0.45:
        return rng.choice(KEYS)
    if r < 0.52:
        return rng.choice(SEQS)
    if r < 0.62:
        y, m, d = rng.randint(1950, 2030), rng.randint(1, 12), rng.randint(1, 31)
        sep = rng.choice(SEPS)
        f = rng.choice([(y, m, d), (d, m, y), (m, d, y), (y % 100, m, d), (d, m, y % 100)])
        return sep.join(str(x) if rng.random() < 0.5 else f"{x:02d}" for x in f)
    if r < 0.68:
        return str(rng.randint(1900, 2030))
    if r < 0.75:
        base = rng.choice(["a", "ab", "abc", "12", "hi", "xo", "!", "lol", word(rng, words)])
        return base * rng.randint(2, 4)
    if r < 0.85:
        return str(rng.randint(0, 10 ** rng.randint(1, 6)))
    if r < 0.93:
        return "".join(rng.choice(ODD) for _ in range(rng.randint(1, 3)))
    return "".join(chr(rng.randint(33, 126)) for _ in range(rng.randint(1, 8)))


def gen(n, seed):
    _, words = load()
    rng = random.Random(seed)
    for _ in range(n):
        if rng.random() < 0.15:
            pw = "".join(chr(rng.randint(32, 126)) for _ in range(rng.randint(1, 30)))
        else:
            pw = "".join(piece(rng, words) for _ in range(rng.randint(1, 4)))
        pw = pw[:LIMIT] or "x"
        print(pw.encode().hex())


# zxcvbn's demo examples (MIT), then a few written for pwko so that every
# matcher is reached; none comes from a leaked-password list.
EXAMPLES = [
    "zxcvbn", "qwER43@!", "Tr0ub4dour&3", "correcthorsebatterystaple", "coRrecth0rseba++ery9.23.2007staple$",
    "p@ssword", "p@$$word", "123456", "123456789", "11111111", "zxcvbnm,./", "love88", "angel08",
    "monkey13", "iloveyou", "woaini", "wang", "tianya", "zhang198822", "li4478", "a6a4Aa8a", "b6b4Bb8b",
    "z6z4Zz8z", "aiIiAaIA", "zxXxZzXZ", "pÅßw0rd", "nevermind123", "temppass22", "briansmith",
    "briansmith4mayor", "rWibMFACxAUGZmxhVncy", "Ba9ZyWABu99[BK#6MBgbH88Tofv)vs$w", "thereisnospoon",
    "D0g..................", "abcdefghijk987654321", "neverforget13/3/1997", "1qaz2wsx3edc",
    "verlineVANDERMARK", "eheuczkqyq",
    "hellohellohello", "abcabcabc", "aaaaaaa", "zyxwvu", "13579", "2468", "1-1-1999", "12/25/1988",
    "19700101", "010203", "9/9/9", "qwertyuiop", "asdfghjkl;", "1qaz@WSX", "7896541230", "!@#$%^&*",
    "drowssap", "4dm1n", "S3cur1ty!", "summer2017", "Winter1999!", "jessica1987", "smith-1960",
]


def corpus():
    for pw in EXAMPLES:
        print(pw.encode().hex())
    gen(2000, 20261211)


if __name__ == "__main__":
    if sys.argv[1:2] == ["score"] and len(sys.argv) == 3:
        score(sys.argv[2])
    elif sys.argv[1:2] == ["gen"] and len(sys.argv) == 4:
        gen(int(sys.argv[2]), int(sys.argv[3]))
    elif sys.argv[1:] == ["corpus"]:
        corpus()
    else:
        sys.exit(__doc__)
