# The revision_diff oracle: CPython's difflib.SequenceMatcher(None, a, b, autojunk=False).get_opcodes().
#
#   python3 -I research/maskcheck/difflib_cases.py [seed] [count]  > crates/maskcheck/tests/data/difflib.jsonl
#
# One JSON object per line: {"a", "b", "ops": [[tag, i1, i2, j1, j2], ...]} in code points. The pairs are
# random texts over small alphabets (Latin, Hangul, digits, spaces, line breaks) and edits of each other:
# deletions, replacements, insertions, moved blocks, repeated runs (where the longest-match ties matter).
import sys, json, random, difflib

seed = int(sys.argv[1]) if len(sys.argv) > 1 else 1
count = int(sys.argv[2]) if len(sys.argv) > 2 else 500
rng = random.Random(seed)
ALPHA = ["ab", "abc ", "0123456789-", "가나다 ", "RRN: 900101-1234567\n", "aaab", "주민등록번호 홍길동 서울 ", "　x y\u001c"]


def text(n, al):
    return "".join(rng.choice(al) for _ in range(n))


def edit(a, al):
    s = list(a)
    for _ in range(rng.randint(0, 6)):
        op = rng.randrange(5)
        i = rng.randint(0, len(s))
        j = min(len(s), i + rng.randint(0, 8))
        if op == 0:
            del s[i:j]
        elif op == 1:
            s[i:j] = text(rng.randint(0, 8), al)
        elif op == 2:
            s[i:i] = text(rng.randint(1, 8), al)
        elif op == 3 and j > i:
            blk = s[i:j]; del s[i:j]; k = rng.randint(0, len(s)); s[k:k] = blk
        else:
            s[i:i] = s[i:j] * 2
    return "".join(s)


for n in range(count):
    al = rng.choice(ALPHA)
    big = n % 50 == 49
    a = text(rng.randint(0, 600 if big else 60), al)
    b = edit(a, al) if rng.random() < .8 else text(rng.randint(0, 60), al)
    if rng.random() < .5:
        a, b = b, a
    ops = [[t, i1, i2, j1, j2] for t, i1, i2, j1, j2 in difflib.SequenceMatcher(None, a, b, autojunk=False).get_opcodes()]
    print(json.dumps({"a": a, "b": b, "ops": ops}, ensure_ascii=False))
