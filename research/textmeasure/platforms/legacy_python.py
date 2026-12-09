"""CPython's cp949 and euc_kr codecs over a corpus: one line per corpus line
(a JSON string), "CP949 EUC_KR" with each the encoded byte length or -
when the codec refuses the text (UnicodeEncodeError).

  python3 -I legacy_python.py < corpus.txt > out.txt
"""
import json
import sys


def length(s, codec):
    try:
        return str(len(s.encode(codec)))
    except UnicodeEncodeError:
        return "-"


out = []
for line in sys.stdin.buffer.read().decode("utf-8").split("\n"):
    if not line:
        continue
    s = json.loads(line)
    out.append("%s %s\n" % (length(s, "cp949"), length(s, "euc_kr")))
sys.stdout.write("".join(out))
