#!/usr/bin/env python3
"""Does `proofkit sh quote` output come back as the same words in real shells?

For each argument list (fixed edge cases, then N random ones): quote it with
`proofkit sh quote`, run `env printf '%s\\0' <line>` in each shell, and compare
the NUL-separated words with the originals. Also checks `proofkit sh split --json`.
Usage: roundtrip.py [N]   (proofkit on PATH; missing shells are skipped)

printf runs as a program (through env), so the words compared are the ones the
shell hands to it: ksh93's own printf drops every second argument when the
format has a `\\0` in it. The locale is UTF-8 because yash refuses a script
that is not text in its locale.
"""
import json, random, shutil, subprocess, sys

N = int(sys.argv[1]) if len(sys.argv) > 1 else 2000
SHELLS = [s for s in (["dash", "-c"], ["bash", "-c"], ["bash", "--posix", "-c"], ["zsh", "-c"],
                      ["zsh", "--emulate", "sh", "-c"], ["busybox", "sh", "-c"], ["ksh", "-c"], ["mksh", "-c"],
                      ["yash", "-c"])
          if shutil.which(s[0])]
ALPHABET = [chr(c) for c in range(0x20, 0x7F)] + ["\n", "\t", "é", "한", "​", "'", '"', "\\", "$", "`"] * 3
# Words that shlex leaves unquoted, or that a shell treats specially at the start of a word.
FIXED = [["=ls"], ["=x", "a"], ["a=b"], ["~"], ["~root"], ["-"], ["--"], ["!"], ["!!"], ["{a,b}"],
         ["*"], [""], ["\n"], ["#"], ["%1"], ["^x"], ["@x"], ["+x"], ["a,b"], ["x:y"], ["$((1+1))"],
         ["\\"], ["'"], ['"'], ["a b"], ["\t"], ["it's"], ["a\nb"]]


def word(rng):
    return "".join(rng.choice(ALPHABET) for _ in range(rng.choice([0, 1, 1, 2, 3, 5, 8, 13])))


def run(cmd, **kw):
    return subprocess.run(cmd, capture_output=True, text=True, timeout=10, **kw)


def main():
    rng = random.Random(20261209)
    cases = FIXED + [[word(rng) for _ in range(rng.randint(1, 5))] for _ in range(N)]
    fails = {" ".join(s): [] for s in SHELLS}
    split_fail = []
    for words in cases:
        line = run(["proofkit", "sh", "quote", "--", *words], stdin=subprocess.DEVNULL, check=True).stdout[:-1]
        # the line goes on standard input: an argument "-" would mean "read standard input"
        got = json.loads(run(["proofkit", "sh", "split", "--json"], input=line).stdout)
        if got.get("words") != words:
            split_fail.append((words, line))
        for sh in SHELLS:
            out = run([*sh, "env printf '%s\\0' " + line], stdin=subprocess.DEVNULL, env={"PATH": "/usr/bin:/bin", "LC_ALL": "C.UTF-8"})
            back = out.stdout.split("\0")[:-1]
            if back != words or out.returncode != 0:
                fails[" ".join(sh)].append((words, line, back, out.stderr.strip()))
    total = len(cases)
    print(f"argument lists: {total} ({len(FIXED)} fixed edge cases + {N} random)")
    print(f"proofkit sh split --json gives the words back: {total - len(split_fail)}/{total}")
    for words, line in split_fail[:3]:
        print(f"    words={words!r} line={line!r}")
    for sh, f in fails.items():
        print(f"{sh:26} same words: {total - len(f)}/{total}")
        if f:
            eq = sum(any(w.startswith("=") for w in words) for words, *_ in f)
            print(f"    failures with a word that starts with '=': {eq}/{len(f)}")
        for words, line, back, err in f[:5]:
            print(f"    words={words!r} line={line!r} got={back!r} {err}")


main()
