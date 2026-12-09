"""Write the P25 corpus (research/nondev/probes8/p25_winnow.py) as a fixture for simdoc's tests.

usage: python3 p25_corpus.py > crates/simdoc/tests/data/p25.tsv
       python3 p25_corpus.py --check crates/simdoc/tests/data/p25.tsv   (exit 1 on drift)

The generator below is P25's, line for line (same seed, same calls in the same order), so the
40 documents and the 30 planted copies are the ones the probe measured. Lines of the fixture:

  prompt <TAB> text                         the assignment everyone starts with
  doc <TAB> i <TAB> text                    40 documents
  plant <TAB> a <TAB> b <TAB> L <TAB> how <TAB> n <TAB> piece
                                            30 copies: a piece of L characters of document a
                                            put into document b; how = 그대로 | 띄어쓰기 (spaces
                                            removed) | 문장부호 (periods to commas, spaces
                                            doubled); n = its length after normalization
                                            (NFC, letters and digits only)
"""
import random
import sys
import unicodedata

K, W = 12, 8
r = random.Random(11)
syl = [chr(0xAC00 + i) for i in r.sample(range(11172), 900)]
words = ["".join(r.choice(syl) for _ in range(r.randint(1, 4))) for _ in range(3000)]
sent = lambda: " ".join(r.choice(words) for _ in range(r.randint(5, 14))) + r.choice([".", ".", "!", "?"])
prompt = "다음 글을 읽고 자신의 생각을 논리적으로 서술하시오. 근거를 두 가지 이상 제시할 것."
docs = [prompt + " " + " ".join(sent() for _ in range(60)) for _ in range(40)]
plants = []
for _ in range(30):
    a, b = r.sample(range(40), 2); L = r.choice([15, 20, 30, 60, 120, 300]); s = r.randrange(len(docs[a]) - L - 10); piece = docs[a][s:s + L]
    mut = r.choice(["그대로", "띄어쓰기", "문장부호"])
    if mut == "띄어쓰기": piece = piece.replace(" ", "")
    if mut == "문장부호": piece = piece.replace(".", ",").replace(" ", "  ")
    pos = r.randrange(len(docs[b])); docs[b] = docs[b][:pos] + " " + piece + " " + docs[b][pos:]; plants.append((a, b, L, mut, piece))


def norm(t):
    return "".join(c for c in unicodedata.normalize("NFC", t) if c.isalnum())


lines = ["prompt\t" + prompt]
lines += ["doc\t%d\t%s" % (i, d) for i, d in enumerate(docs)]
lines += ["plant\t%d\t%d\t%d\t%s\t%d\t%s" % (a, b, L, mut, len(norm(piece)), piece) for a, b, L, mut, piece in plants]
assert not any("\n" in l or l.count("\t") > 6 for l in lines)
text = "\n".join(lines) + "\n"
if len(sys.argv) == 3 and sys.argv[1] == "--check":
    old = open(sys.argv[2], encoding="utf-8").read()
    if old != text:
        print("simdoc p25: DRIFT: the fixture is not what P25's generator makes")
        sys.exit(1)
    print("simdoc p25: fixture identical to P25's generator (40 documents, %d characters, 30 plants)"
          % sum(map(len, docs)))
else:
    sys.stdout.write(text)
