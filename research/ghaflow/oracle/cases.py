#!/usr/bin/env python3
"""Matrix oracle cases for ghaflow, and the workflows that run them on GitHub.

    python3 cases.py workflows <dir>   write the oracle workflow files into <dir>
    python3 cases.py json              print every case as JSON (used by the tests)

Two kinds of case:

* static  - a literal `strategy.matrix` in YAML, so the result also shows how
            GitHub's YAML reader types scalars and how it names matrix jobs.
* dynamic - `matrix: ${{ fromJSON(...) }}` fed from a generator job's output, so
            values have exact JSON types and a case that GitHub rejects fails
            only its own job instead of the whole workflow file.

Every matrix job records `toJSON(matrix)`, `strategy.job-index` and
`strategy.job-total` as a notice annotation (base64, so any value survives);
collect.py reads the job names and annotations back through the REST API.
"""
import base64
import json
import sys

BRANCH = "claude/ghaflow-matrix-oracle"

# id -> literal YAML for the `matrix:` mapping (indented under `matrix:`).
STATIC = {
    # docs: run-job-variations, "Adding a matrix strategy"
    "s01": """
        version: [10, 12, 14]
        os: [ubuntu-latest, windows-latest]
""",
    # docs: "Expanding or adding matrix configurations"
    "s02": """
        fruit: [apple, pear]
        animal: [cat, dog]
        include:
          - color: green
          - color: pink
            animal: cat
          - fruit: apple
            shape: circle
          - fruit: banana
          - fruit: banana
            animal: cat
""",
    # docs: "Excluding matrix configurations"
    "s03": """
        os: [macos-latest, windows-latest]
        version: [12, 14, 16]
        environment: [staging, production]
        exclude:
          - os: macos-latest
            version: 12
            environment: production
          - os: windows-latest
            version: 16
""",
    # docs: workflow syntax, "Example: Expanding configurations"
    "s04": """
        os: [windows-latest, ubuntu-latest]
        node: [14, 16]
        include:
          - os: windows-latest
            node: 16
            npm: 6
""",
    # docs: workflow syntax, "Example: Adding configurations"
    "s05": """
        os: [macos-latest, windows-latest, ubuntu-latest]
        version: [12, 14, 16]
        include:
          - os: windows-latest
            version: 17
""",
    # docs: include only
    "s06": """
        include:
          - site: "production"
            datacenter: "site-a"
          - site: "staging"
            datacenter: "site-b"
""",
    # docs: array of objects
    "s07": """
        os:
          - ubuntu-latest
          - macos-latest
        node:
          - version: 14
          - version: 20
            env: NODE_OPTIONS=--openssl-legacy-provider
""",
    # docs: fail-fast + continue-on-error example
    "s08": """
        version: [6, 7, 8]
        experimental: [false]
        include:
          - version: 9
            experimental: true
""",
    # YAML scalar typing (one job each: every probe is a field of one object)
    # s09a (all of these in one object) was rejected as a whole; one probe
    # group per job finds the scalar GitHub refuses.
    "s09a1": """
        scalars:
          - f1: 3.10
            f2: 1.0
            f3: 1e3
            f8: .5
            f15: 1.5e+3
            f19: 2.50
            f20: 0.1
""",
    "s09a2": """
        scalars:
          - f5: 0o17
            f6: 010
            f7: +5
            f14: -0
""",
    # s09a3 was rejected too: one scalar per job.
    "s09a3a": """
        scalars:
          - f9: 3.10.1
""",
    "s09a3b": """
        scalars:
          - f10: "3.10"
""",
    "s09a3c": """
        scalars:
          - f11: 1_000
""",
    "s09a3d": """
        scalars:
          - f12: 0b11
""",
    "s09a4": """
        scalars:
          - f18: 1.
""",
    "s09a5": """
        scalars:
          - b1: true
            b2: True
            b3: TRUE
            b4: yes
            b5: on
            b6: off
            b7: y
            b8: tRUE
""",
    "s09a6": """
        scalars:
          - n2: ~
            n3: Null
            n4:
            n5: ""
            n6: NULL
""",
    "s09a7": """
        scalars:
          - d1: 2001-12-14
            d2: 1:30
""",
    "s09a8": """
        scalars:
          - q1: 'single'
            q2: "dbl\\ttab"
""",
    "s09b": """
        scalars:
          - f13: 12345678901234567890
""",
    "s09c": """
        scalars:
          - f4: 0x1A
            f16: 0x7FFFFFFF
""",
    "s09d": """
        scalars:
          - f17: 0xFFFFFFFF
""",
    "s09e": """
        scalars:
          - n1: null
""",
    # default job names for each value type
    "s10a": """
        v: [3.10, true, "a, b", "x(y)", "", 1e3, false, 0]
""",
    "s10b": """
        v: [null]
""",
    "s10c": """
        v: [{k: v}]
""",
    "s10d": """
        v: [[1, 2]]
""",
    # name with an include-added key
    "s11": """
        a: [x]
        b: [1]
        include:
          - c: extra
""",
    # key spelled in upper case in the product, lower case in include
    "s14": """
        OS: [a]
        include:
          - os: a
            extra: 1
""",
    # a long value in the default name
    "s15": """
        v: ["%s"]
""" % ("long-" * 30),
}

# Static jobs with a custom `name:`.
STATIC_NAMED = {
    "s12": ("Build", """
        os: [a, b]
"""),
    "s13": ("Build ${{ matrix.os }}", """
        os: [a, b]
"""),
}

def r(a, b):
    return list(range(a, b))

DYNAMIC = {
    "d01": {"os": ["Ubuntu"], "include": [{"os": "ubuntu", "x": 1}]},
    "d02": {"v": [12], "include": [{"v": "12", "x": 1}]},
    "d03": {"b": [True], "include": [{"b": "true", "x": 1}]},
    "d04": {"n": [None, 1], "include": [{"n": None, "x": 1}]},
    "d05": {"node": [{"v": 14}, {"v": 20, "env": "e"}],
            "include": [{"node": {"v": 14}, "x": 1}, {"node": {"v": 20}, "x": 2}]},
    "d06": {"node": [{"v": 14}, {"v": 20, "env": "e"}], "exclude": [{"node": {"v": 20}}]},
    "d07": {"os": ["a", "b"], "exclude": [{"OS": "a"}]},
    "d08": {"os": ["a", "b"], "exclude": [{"os": "A"}]},
    "d09": {"v": [12, 14], "exclude": [{"v": "12"}]},
    "d10": {"os": ["a"], "exclude": [{"nope": "a"}]},
    "d11": {"os": ["a", "b"], "exclude": [{"os": "c"}]},
    "d12": {"os": ["a", "a"]},
    "d13": {"include": [{"x": 1}, {"x": 1}]},
    "d14": {"os": ["a"], "include": [{"os": "c"}, {"os": "c", "x": 1}]},
    "d15": {"os": ["a", "b"], "include": [{}]},
    "d16": {"include": [{}]},
    "d17": {"b": [1], "a": [2], "include": [{"z": 1, "b": 1, "c": 2}, {"y": 0}]},
    "d18": {"os": ["a", "b"], "exclude": [{"os": "a"}, {"os": "b"}]},
    "d19": {"os": ["a"], "exclude": [{"os": "a"}], "include": [{"x": 1}]},
    "d20": {},
    "d21": {"os": []},
    "d22": {"os": "a"},
    "d23": {"os": ["a"], "include": {"x": 1}},
    "d24": {"os": ["a", "b"], "exclude": {"os": "a"}},
    "d25": {"a": r(1, 258)},
    "d26": {"a": r(1, 101), "b": [1, 2, 3], "exclude": [{"a": i} for i in r(2, 101)]},
    "d27": {"os": ["a"], "include": [{"os": ["a"], "x": 1}]},
    "d28": {"os": ["a", "b"], "include": [{"color": "green"}, {"color": "red"}]},
    "d29": {"os": ["a"], "include": [{"OS": "a", "x": 1}, {"OS": "b", "y": 2}]},
    "d30": {"os": ["a"], "OS": ["b"]},
    "d31": {"os": ["a", "b"], "v": [1, 2], "include": [{"os": "a", "v": 3}]},
    "d33": {"v": [[1, 2], [3]]},
    "d34": {"v": [{"a": 1.0, "b": 1e3, "c": 0.1, "d": 1e21, "e": -0.0,
                   "f": 123456789012345678, "g": 1.5e-7, "h": 2.5}]},
    "d36": {"os": ["a", "b"], "v": [1, 2], "exclude": [{"os": "a", "v": 3}]},
    "d38": {"exclude": [{"os": "a"}]},
    "d40": {"os": ["a", "b"], "exclude": [{}]},
    "d42": {"node": [{"a": 1, "b": 2}], "include": [{"node": {"b": 2, "a": 1}, "x": 1}]},
    "d48": {"os": ["a"], "exclude": [{"os": "b"}], "include": [{"os": "b"}]},
    "d49": {"os": ["a", "b"], "include": [{"os": "a", "x": 1}, {"os": "a", "x": 2}]},
    "d50": {"os": ["a"], "include": [{"x": 1}, {"os": "a", "x": 2, "y": 3}, {"y": 4}]},
    "d51": {"a": [1, 2], "exclude": [{"a": 1}, {"a": 1}]},
    "d52": {"os": ["a"], "v": [1], "include": [{"os": "a", "v": 1}]},
    "d53": {"include": [{"os": "a"}], "exclude": [{"os": "a"}]},
}

RECORD = (
    'echo "::notice title=ghaflow::job=${GITHUB_JOB} '
    'idx=$IDX total=$TOT m=$(printf %s "$M" | base64 -w0)"'
)

def record_steps(ind):
    p = " " * ind
    return (
        f"{p}steps:\n"
        f"{p}  - env:\n"
        f"{p}      M: ${{{{ toJSON(matrix) }}}}\n"
        f"{p}      IDX: ${{{{ strategy.job-index }}}}\n"
        f"{p}      TOT: ${{{{ strategy.job-total }}}}\n"
        f"{p}    run: '{RECORD}'\n"
    )

HEADER = f"""# Generated by research/ghaflow/oracle/cases.py - do not edit.
on:
  push:
    branches: [{BRANCH}]
permissions: {{}}
"""

# The first push had every static job in one file, and GitHub rejected the
# whole file without saying which job (the run page is the only place the
# message appears). Each group below is its own workflow so a rejection names
# itself: "static" holds the documentation examples, the others are probes.
STATIC_GROUPS = {
    "static": ["s01", "s02", "s03", "s04", "s05", "s06", "s07", "s08", "s11", "s15", "s12", "s13"],
    **{f"s09a{k}": [f"s09a{k}"] for k in (1, 2, 4, 5, 6, 7, 8)},
    **{f"s09a3{k}": [f"s09a3{k}"] for k in "abcd"},
    "s09b": ["s09b"], "s09c": ["s09c"], "s09d": ["s09d"], "s09e": ["s09e"],
    "s10a": ["s10a"], "s10b": ["s10b"], "s10c": ["s10c"], "s10d": ["s10d"], "s14": ["s14"],
}

def static_workflows():
    return {f"ghaflow-oracle-{g}.yml": static_workflow(g, ids) for g, ids in STATIC_GROUPS.items()}

def static_workflow(group, ids):
    out = [f"name: ghaflow-oracle-{group}\n{HEADER}jobs:\n"]
    for jid, body in STATIC.items():
        if jid not in ids:
            continue
        out.append(f"  {jid}:\n    runs-on: ubuntu-latest\n    timeout-minutes: 3\n"
                   f"    strategy:\n      fail-fast: false\n      matrix:{body.rstrip()}\n"
                   + record_steps(4))
    for jid, (name, body) in STATIC_NAMED.items():
        if jid not in ids:
            continue
        out.append(f"  {jid}:\n    name: {name}\n    runs-on: ubuntu-latest\n    timeout-minutes: 3\n"
                   f"    strategy:\n      fail-fast: false\n      matrix:{body.rstrip()}\n"
                   + record_steps(4))
    return "".join(out)

def dynamic_workflow():
    cases = json.dumps(DYNAMIC, separators=(",", ":"), sort_keys=False)
    b64 = base64.b64encode(cases.encode()).decode()
    out = [f"name: ghaflow-oracle-dynamic\n{HEADER}jobs:\n"]
    out.append(
        "  gen:\n    runs-on: ubuntu-latest\n    timeout-minutes: 3\n"
        "    outputs:\n      cases: ${{ steps.g.outputs.cases }}\n"
        "    steps:\n      - id: g\n"
        f"        run: echo \"cases=$(echo {b64} | base64 -d)\" >> \"$GITHUB_OUTPUT\"\n")
    for jid in DYNAMIC:
        out.append(f"  {jid}:\n    needs: gen\n    runs-on: ubuntu-latest\n    timeout-minutes: 3\n"
                   f"    strategy:\n      fail-fast: false\n"
                   f"      matrix: ${{{{ fromJSON(needs.gen.outputs.cases).{jid} }}}}\n"
                   + record_steps(4))
    return "".join(out)

# Static cases GitHub may reject; one workflow file each so a rejection does
# not take the other cases with it.
STATIC_ERRORS = {
    "e01": """
        os: [a]
        exclude:
          - nope: a
""",
    "e02": """
        os: []
""",
    "e03": """
        os: [a]
        OS: [b]
""",
}

def error_workflow(eid, body):
    return (f"name: ghaflow-oracle-{eid}\n{HEADER}jobs:\n"
            f"  {eid}:\n    runs-on: ubuntu-latest\n    timeout-minutes: 3\n"
            f"    strategy:\n      matrix:{body.rstrip()}\n" + record_steps(4))

def main():
    if len(sys.argv) >= 2 and sys.argv[1] == "json":
        print(json.dumps({
            "static": STATIC,
            "static_named": {k: {"name": n, "matrix": b} for k, (n, b) in STATIC_NAMED.items()},
            "static_errors": STATIC_ERRORS,
            "dynamic": DYNAMIC,
        }, indent=1))
        return
    if len(sys.argv) == 3 and sys.argv[1] == "workflows":
        import os
        d = sys.argv[2]
        os.makedirs(d, exist_ok=True)
        files = {"ghaflow-oracle-dynamic.yml": dynamic_workflow()}
        for eid, body in STATIC_ERRORS.items():
            files[f"ghaflow-oracle-{eid}.yml"] = error_workflow(eid, body)
        files.update(static_workflows())
        for name, text in files.items():
            with open(os.path.join(d, name), "w") as f:
                f.write(text)
        print("\n".join(sorted(files)))
        return
    sys.exit(__doc__)

if __name__ == "__main__":
    main()
