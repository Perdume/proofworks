"""Run the FINDINGS.md reproducers through the real parsers.

    python3 -I findings.py --oracles /tmp/cookieguard-oracles [--out DIR]

Reads cases.txt, writes DIR/cases.hex, runs ../oracles/run.py on it, and
prints what each real parser returned for each case.
"""
import argparse
import json
import subprocess
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
MODELS = ["go", "python", "django", "werkzeug", "node-cookie-0.7", "node-cookie-2", "rack", "tomcat", "php",
          "rust-cookie"]


def unescape(s):
    out = bytearray()
    i = 0
    b = s.encode()
    while i < len(b):
        if b[i] == 0x5C and b[i + 1:i + 2] == b"x":
            out.append(int(b[i + 2:i + 4], 16))
            i += 4
        elif b[i] == 0x5C and b[i + 1:i + 2] == b"\\":
            out.append(0x5C)
            i += 2
        else:
            out.append(b[i])
            i += 1
    return bytes(out)


def show(b):
    return "".join(chr(c) if 0x20 <= c < 0x7F and c != 0x5C else ("\\\\" if c == 0x5C else f"\\x{c:02x}") for c in b)


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--oracles", required=True)
    ap.add_argument("--out", default="/tmp/cookieguard-findings")
    a = ap.parse_args()
    out = Path(a.out)
    out.mkdir(parents=True, exist_ok=True)
    cases = []
    for line in (HERE / "cases.txt").read_text().splitlines():
        if line.startswith("# F"):
            label = line[2:]
        elif line and not line.startswith("#"):
            cases.append((label, unescape(line)))
    (out / "cases.hex").write_text("".join(h.hex() + "\n" for _, h in cases))
    subprocess.run([sys.executable, "-I", str(HERE.parent / "oracles/run.py"), "--oracles", a.oracles, "--corpus",
                    str(out / "cases.hex"), "--out", str(out)], check=True)
    res = {m: [json.loads(l) for l in open(out / f"{m}.jsonl")] for m in MODELS}
    for i, (label, h) in enumerate(cases):
        print(f"\n{label}\n  Cookie: {show(h)}")
        for m in MODELS:
            r = res[m][i]
            if "err" in r:
                txt = f"ERROR {r['err']}"
            else:
                txt = " | ".join(
                    f"{show(bytes.fromhex(n))}=" + ("(none)" if v is None else show(bytes.fromhex(v))) for n, v in r["ok"])
            print(f"  {m:<16} {txt}")


if __name__ == "__main__":
    main()
