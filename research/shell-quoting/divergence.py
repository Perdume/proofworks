#!/usr/bin/env python3
"""Where `proofkit sh split` (= Python shlex.split) and a real shell disagree.

Each line is split by `proofkit sh split --json` and by dash and bash running
`printf '%s\\0' <line>` in an empty directory holding a.txt and b.txt, with
HOME=/home/u and X='1 2'. A row says whether the words agree.
Usage: divergence.py   (proofkit on PATH)
"""
import json, os, subprocess, tempfile

LINES = [
    "a 'b c' \"d e\"",          # quotes: agree
    "'it'\"'\"'s'",             # single quote inside single quotes: agree
    "\"a\\\"b\" 'a\\b'",          # backslash in double quotes before " and inside single quotes: agree
    "\"a\\$b\"",                 # \$ inside double quotes
    "\"a\\`b\"",                 # \` inside double quotes
    "\"a\\nb\"",                 # \n inside double quotes: backslash kept by both
    "a\\\nb",                    # backslash-newline (line continuation)
    "$X",                        # parameter expansion + field splitting
    "\"$X\"",                    # parameter expansion, no splitting
    "'$X'",                      # no expansion in single quotes: agree
    "$(echo hi)",                # command substitution
    "~/x",                       # tilde expansion
    "*.txt",                     # pathname expansion
    "'*.txt'",                   # quoted glob: agree
    "a;b",                       # operator
    "a|b",                       # operator
    "a&&b",                      # operator
    "a>b",                       # redirection
    "a # c",                     # comment
    "a#b",                       # # inside a word: agree
    "{a,b}",                     # brace expansion (bash only)
    "''",                        # empty word: agree
]


def shell_words(sh, line, cwd):
    env = {"PATH": "/usr/bin:/bin", "HOME": "/home/u", "X": "1 2"}
    out = subprocess.run([sh, "-c", "printf '%s\\0' " + line], cwd=cwd, env=env, capture_output=True, text=True,
                         stdin=subprocess.DEVNULL, timeout=10)
    if out.returncode != 0 and not out.stdout:
        return f"error: {out.stderr.strip().splitlines()[-1] if out.stderr.strip() else out.returncode}"
    return out.stdout.split("\0")[:-1] if out.stdout.endswith("\0") else out.stdout.split("\0")


def main():
    with tempfile.TemporaryDirectory() as d:
        for name in ("a.txt", "b.txt"):
            open(os.path.join(d, name), "w").close()
        print("line | proofkit sh split | dash | bash | split = dash")
        for line in LINES:
            got = json.loads(subprocess.run(["proofkit", "sh", "split", "--json"], input=line,
                                            capture_output=True, text=True).stdout)
            pk = got.get("words", "error: " + str(got.get("error")))
            dash, bash = shell_words("dash", line, d), shell_words("bash", line, d)
            print(f"{line!r} | {pk!r} | {dash!r} | {bash!r} | {'yes' if pk == dash else 'NO'}")


main()
