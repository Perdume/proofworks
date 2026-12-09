"""Turn twitter-text's conformance/validate.yml (pinned commit, see fetch in
scripts/oracle-drift.sh) into crates/textmeasure/tests/data/x_conformance.txt.

One line per case of the weighted-length sections:
  config <TAB> code points (hex) <TAB> weightedLength valid permillage validRangeEnd displayRangeEnd <TAB> description
config is v2 for WeightedTweetsCounterTest (configs.version2) and v3 for
WeightedTweetsWithDiscountedEmojiCounterTest and UnicodeDirectionalMarkerCounterTest
(configs.version3, the default), as twitter-text's own conformance runner does.

  python3 -I x_conformance.py validate.yml OUT
"""
import sys

import yaml

SECTIONS = [
    ("WeightedTweetsCounterTest", "v2"),
    ("WeightedTweetsWithDiscountedEmojiCounterTest", "v3"),
    ("UnicodeDirectionalMarkerCounterTest", "v3"),
]


def main():
    src, out = sys.argv[1], sys.argv[2]
    with open(src, encoding="utf-8") as f:
        doc = yaml.safe_load(f)
    lines = []
    for name, cfg in SECTIONS:
        for case in doc["tests"][name]:
            e = case["expected"]
            text = case["text"]
            cps = " ".join("%04X" % ord(c) for c in text)
            vals = "%d %s %d %d %d" % (
                e["weightedLength"],
                "true" if e["valid"] else "false",
                e["permillage"],
                e["validRangeEnd"],
                e.get("displayRangeEnd", max(len(text.encode("utf-16-le")) // 2 - 1, 0)),
            )
            desc = case["description"].replace("\t", " ").replace("\n", " ")
            lines.append("%s\t%s\t%s\t%s\n" % (cfg, cps, vals, desc))
    with open(out, "w", encoding="utf-8", newline="\n") as f:
        f.writelines(lines)
    print("x_conformance: %d cases" % len(lines))


main()
