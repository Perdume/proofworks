"""Inputs for the idiom replay oracle: which inputs each check accepts and
what path it opens, recorded by running the check's code in its own
language (idioms.py, idioms.js, go/idioms, Idioms.java, idioms.rs).

    python3 -I idiom_cases.py ../../target/release/pathguard

writes idiom_cases.tsv (`os<TAB>input`):

  - every string of 0..3 tokens over the search alphabet of that OS
    (crates/pathguard/src/search.rs; checked against `pathguard find --json`),
  - every witness `pathguard find` reports at its default depth,
  - hand-picked payloads.

The language probes are the oracle; this list is their input.
"""

import json
import subprocess
import sys

ALPHABET = {
    "posix": ["x", ".", "..", "/", "app2", "%2e", "%2f"],
    "windows": ["x", ".", "..", "\\", "/", "C:", "D:", "app2", "?", "%2e", "%5c"],
}

HAND = [
    "/etc/passwd",
    "../../etc/passwd",
    "....//....//etc/passwd",
    "..././",
    "%2e%2e/%2e%2e/etc/passwd",
    "%252e%252e/etc/passwd",
    "..%2f..%2fetc",
    "%2fetc%2fpasswd",
    "%",
    "%zz",
    "%C0%AE%C0%AE/",
    "..\\..\\Windows\\win.ini",
    "C:\\Windows\\win.ini",
    "C:Windows",
    "C:..\\x",
    "D:x",
    "\\\\server\\share\\x",
    "//server/share/x",
    "\\\\?\\C:\\srv\\app\\..\\..\\x",
    "\\\\?\\C:\\srv\\app\\x",
    "\\\\.\\C:\\x",
    "\\\\.\\pipe\\x",
    "NUL",
    "nul.txt",
    "x/../../app2",
    "app/../../app2/x",
    "x\\..\\..\\app2",
    "\\..\\x",
    "/..\\x",
    "./y:/../z",
    "a/../C:x",
]


def strings(alphabet, n):
    out = [""]
    for _ in range(n):
        out = [s + t for s in out for t in alphabet]
    return out


def main():
    exe = sys.argv[1]
    found = {"posix": [], "windows": []}
    run = subprocess.run([exe, "find", "--json"], capture_output=True, text=True, check=False)
    if run.returncode not in (0, 1):
        sys.exit(f"{exe} find failed: {run.stderr}")
    for line in run.stdout.splitlines():
        rec = json.loads(line)
        if rec["alphabet"] != ALPHABET[rec["os"]]:
            sys.exit(f"alphabet drift for {rec['check']}: {rec['alphabet']}")
        found[rec["os"]].extend(w["input"] for w in rec["witnesses"])
    rows = []
    for os_ in ("posix", "windows"):
        seen = set()
        cands = [s for n in range(4) for s in strings(ALPHABET[os_], n)] + found[os_] + HAND
        for s in cands:
            if s not in seen:
                seen.add(s)
                rows.append((os_, s))
    with open("idiom_cases.tsv", "w", encoding="utf-8", newline="\n") as f:
        for os_, s in rows:
            assert "\t" not in s and "\n" not in s
            f.write(f"{os_}\t{s}\n")
    print(f"idiom_cases.tsv: {len(rows)} inputs", file=sys.stderr)


if __name__ == "__main__":
    main()
