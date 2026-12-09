#!/usr/bin/env python3
"""Python's tomllib as the oracle for neiscount's TOML reader.

    python3 -I research/neiscount/toml_oracle.py rules   # rules/*.toml -> canonical JSON (stdout)
    python3 -I research/neiscount/toml_oracle.py gen --cases 400 --seed 1 > corpus.txt
    python3 -I research/neiscount/toml_oracle.py check crates/neiscount/tests/data/toml-oracle.txt

`rules` prints, for every rules file, `== <name>` and json.dumps(tomllib.loads(src),
ensure_ascii=False, sort_keys=True, separators=(",", ":")): the exact text
`neiscount::toml::Value::to_json` must print for the same file.

`gen` writes random documents inside the accepted subset (comments, bare and quoted keys,
[table], [[array]], basic and literal strings with escapes and Hangul, integers with
underscores, booleans, nested and multi-line arrays with trailing commas) and broken ones
(duplicate keys, redefined tables, bad escapes, unterminated strings, a key without a value),
each followed by tomllib's reading or `error`. The Rust test reads every case and must agree.
`check` re-derives a committed corpus and fails on any difference (oracle drift).
"""
import json
import os
import random
import sys
import tomllib

HERE = os.path.dirname(os.path.abspath(__file__))
RULES = os.path.join(HERE, "..", "..", "crates", "neiscount", "rules")


def canon(doc):
    return json.dumps(doc, ensure_ascii=False, sort_keys=True, separators=(",", ":"))


def rules():
    out = []
    for name in sorted(os.listdir(RULES)):
        if name.endswith(".toml"):
            with open(os.path.join(RULES, name), "rb") as f:
                out.append(f"== {name}\n{canon(tomllib.load(f))}\n")
    return "".join(out)


HANGUL = "가나다라마바사아자차카타파하한글생기부세특"


def rand_str(r):
    parts = []
    for _ in range(r.randint(0, 8)):
        k = r.random()
        if k < 0.4:
            parts.append(r.choice(HANGUL))
        elif k < 0.7:
            parts.append(r.choice("abcXYZ019 -_.·※"))
        elif k < 0.8:
            parts.append(r.choice(['\\"', "\\\\", "\\n", "\\t", "\\u00e9", "\\uAC00", "\\U0001F600", "\\b", "\\f", "\\r"]))
        else:
            parts.append(r.choice(["'", "#", "[", "]", "=", ","]))
    body = "".join(parts)
    if r.random() < 0.25 and "\\" not in body and "'" not in body:
        return "'" + body + "'"
    return '"' + body.replace("'", "'") + '"'


def rand_int(r):
    n = r.choice([0, 1, 7, 42, 2026, 1500, -3, 123456789, -9223372036854775808, 9223372036854775807])
    s = str(n)
    if r.random() < 0.2 and abs(n) >= 1000:
        digits = str(abs(n))
        s = ("-" if n < 0 else r.choice(["", "+"])) + digits[0] + "_" + digits[1:]
    elif r.random() < 0.1 and n > 0:
        s = "+" + s
    return s


def rand_value(r, depth=0):
    k = r.random()
    if k < 0.45:
        return rand_str(r)
    if k < 0.65:
        return rand_int(r)
    if k < 0.75:
        return r.choice(["true", "false"])
    if depth >= 2:
        return rand_str(r)
    items = [rand_value(r, depth + 1) for _ in range(r.randint(0, 4))]
    sep = r.choice([", ", ",", ",\n  ", " ,\n # comment\n "])
    tail = r.choice(["", ",", ",\n"])
    return "[" + r.choice(["", " ", "\n  "]) + sep.join(items) + (tail if items else "") + r.choice(["", " ", "\n"]) + "]"


def rand_key(r):
    k = r.random()
    if k < 0.7:
        return r.choice(["id", "terms", "near", "page", "item", "chars", "a", "b-c", "x_1", "levels", "1"])
    if k < 0.9:
        return '"' + r.choice(["키", "a b", "", "quoted"]) + '"'
    return "'" + r.choice(["lit", "리터럴"]) + "'"


def rand_doc(r):
    lines = []
    if r.random() < 0.3:
        lines.append("# header comment")
    used = set()
    for _ in range(r.randint(0, 3)):
        key = rand_key(r)
        if key in used:
            continue
        used.add(key)
        lines.append(f"{key} = {rand_value(r)}" + r.choice(["", "  # c", "\t"]))
    for _ in range(r.randint(0, 3)):
        name = r.choice(["rule", "limit", "bytes", "meta"])
        if r.random() < 0.6:
            lines.append(f"[[{name}]]")
        else:
            lines.append(f"[{name}]")
        keys = set()
        for _ in range(r.randint(0, 4)):
            key = rand_key(r)
            if key in keys:
                continue
            keys.add(key)
            lines.append(f"{key} = {rand_value(r)}")
        lines.append(r.choice(["", "", "# between"]))
    return "\n".join(lines) + r.choice(["", "\n"])


BROKEN = [
    "a = 1\na = 2\n",
    "[t]\nx = 1\n[t]\n",
    'a = "\\q"\n',
    'a = "unterminated\n',
    "a =\n",
    "a = [1, 2\n",
    "= 1\n",
    "[[t]]\n[t]\n",
    "t = 1\n[t]\n",
    'a = "x" b = 1\n',
    "a = 'x\n",
    "a = 00\n",
    "a = 1__0\n",
    "a = 1_\n",
    "[a]]\n",
    'a = "\\uD800"\n',
]


def gen(cases, seed):
    r = random.Random(seed)
    out = []
    for i in range(cases):
        if r.random() < 0.12:
            src = r.choice(BROKEN)
            if r.random() < 0.5:
                src = rand_doc(r) + "\n" + src
        else:
            src = rand_doc(r)
        try:
            result = canon(tomllib.loads(src))
        except tomllib.TOMLDecodeError:
            result = "error"
        out.append(f"=== case {i}\n{src}\n=== expect\n{result}\n")
    return "".join(out)


def main():
    if len(sys.argv) < 2:
        sys.exit(__doc__)
    cmd = sys.argv[1]
    if cmd == "rules":
        sys.stdout.write(rules())
    elif cmd == "gen":
        args = dict(zip(sys.argv[2::2], sys.argv[3::2]))
        sys.stdout.write(gen(int(args.get("--cases", 400)), int(args.get("--seed", 1))))
    elif cmd == "check":
        path = sys.argv[2]
        with open(path, encoding="utf-8") as f:
            committed = f.read()
        head = committed.split("\n", 1)[0]
        # The first line records how the corpus was made: "# gen --cases N --seed S".
        parts = head.split()
        args = dict(zip(parts[2::2], parts[3::2]))
        again = head + "\n" + gen(int(args["--cases"]), int(args["--seed"]))
        if again != committed:
            sys.exit(f"{path}: tomllib now reads the corpus differently (oracle drift)")
        rules_path = os.path.join(os.path.dirname(path), "toml-rules.txt")
        with open(rules_path, encoding="utf-8") as f:
            if f.read() != rules():
                sys.exit(f"{rules_path}: differs from tomllib's reading of rules/*.toml; regenerate with `rules`")
        print("neiscount: tomllib re-derived the TOML corpus and the rules files, no drift")
    else:
        sys.exit(__doc__)


if __name__ == "__main__":
    main()
