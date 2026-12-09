#!/usr/bin/env python3
"""Differential fuzzing of lockdiff's yarn.lock / pnpm-lock.yaml readers
against the pinned package managers (inventory-pnpm.js, inventory-yarn.js,
inventory-berry.cjs).

  python3 -I fuzz-lockfiles.py <pnpm|yarn|berry> <count> [seed] [gentle]

`gentle` keeps to value, version, flag and character edits (no deleted,
duplicated or moved lines), so fewer cases are refused outright.

Each case is a committed fixture with a few random edits (lines deleted,
duplicated or swapped; values replaced from a pool of awkward YAML scalars,
flow maps, resolutions and specifiers; the lockfile version changed). The
package manager and lockdiff read every case; lockdiff must produce the
oracle's TSV byte for byte, or refuse a file the package manager refuses
("!error") or only reads by merging git conflict sides ("!note\tmerge"). A
yarn.lock goes to both Yarns: it is Yarn 2+'s when Yarn 2+ claims it (a YAML
mapping with a truthy `__metadata`), else Yarn 1's, and a file Yarn 1 reads
as having `__metadata` must be refused. lockdiff may also refuse YAML its reader
leaves out on purpose (anchors, aliases, tags, `?` keys, merge keys,
timestamps: package managers never write them), with a "not supported"
message; those are counted apart. Mismatches are copied to /tmp/lockdiff-fuzz/.
"""
import os
import random
import shutil
import subprocess
import sys
import tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.abspath(os.path.join(HERE, "..", ".."))
DATA = os.path.join(ROOT, "crates", "lockdiff", "tests", "data")
ORACLES = {
    "pnpm": ("inventory-pnpm.js", HERE),
    "yarn": ("inventory-yarn.js", os.path.join(HERE, "node_modules", "yarn")),
    "berry": ("inventory-berry.cjs", os.path.join(HERE, "node_modules", "@yarnpkg", "cli-dist")),
}
EXT = {"pnpm": ".yaml", "yarn": ".lock", "berry": ".lock"}

VALUES = [
    "true", "false", "null", "~", "1.0.0", "'1.0.0'", '"2.0.0"', "^2.0.0", "0.0.0-x",
    "npm:ms@^2.0.0", "npm:^1.0.0", "link:../x", "link:.", "file:local", "workspace:*",
    "{}", "[]", "123", "0x1F", "1e3", "''", '""', "-1", "NaN", "'*'", ">=1 <2",
    "{tarball: https://evil.example/x.tgz}", "{integrity: sha512-AAAA}",
    "{type: git, repo: 'https://github.com/a/b', commit: abc}",
    "{type: directory, directory: ../d}", "{tarball: file:x.tgz}",
    "{integrity: sha1-AAAA, tarball: 'https://registry.npmjs.org/x/-/x-1.0.0.tgz'}",
    "{tarball: 'https://codeload.github.com/a/b/tar.gz/abc'}",
    "1.0.0(react@18.3.1)", "/ms@2.1.3", "/ms/2.1.3", "ms@2.1.3", "registry.npmjs.org/ms/2.1.3",
    "https://registry.npmjs.org/ms/-/ms-2.1.3.tgz", "github:a/b#abc", "git+ssh://git@x/y.git#c",
    "\"https://user:pw@registry.npmjs.org/ms/-/ms-2.1.3.tgz\"", "npm:2.1.3", "patch:ms@npm%3A2.1.3#x",
    "\"ms@npm:2.1.3\"", "'@a/b@1.0.0'", "a\\tb", "\"\\u00e9\"",
]
VERSIONS = {
    "pnpm": ["'9.0'", "9.0", "'6.0'", "6.0", "5.4", "'5.3'", "7.0", "9", "'9.1'", "'6.1'", "'6.0-inlineSpecifiers'", "x"],
    "berry": ["8", "6", "4", "9", "'8'", "x", "3"],
    "yarn": [],
}
FLAGS = ["dev: true", "optional: true", "requiresBuild: true", "hasBin: true", "dev: false",
         "transitivePeerDependencies: [a]", "deprecated: x", "name: evil", "version: 9.9.9",
         "id: x", "engines: {node: '>=1'}", "bundledDependencies: true", "integrity: sha512-BBBB",
         "resolved \"https://evil.example/x.tgz\"", "checksum: 10c0/abcd", "languageName: node",
         "linkType: soft", "linkType: hard", "conditions: os=linux", "dependencies: {}"]
CONFLICT = ["<<<<<<< HEAD", "=======", ">>>>>>> branch"]


def mutate(rng, text, kind, gentle=False):
    lines = text.split("\n")
    for _ in range(rng.choice([1, 1, 1, 2, 2, 3, 5])):
        if not lines:
            break
        i = rng.randrange(len(lines))
        op = rng.randrange(3, 9) if gentle else rng.randrange(10)
        if op == 0:
            del lines[i]
        elif op == 1:
            lines.insert(i, lines[i])
        elif op == 2:
            j = rng.randrange(len(lines))
            lines[i], lines[j] = lines[j], lines[i]
        elif op in (3, 4, 5):
            line = lines[i]
            sep = ": " if ": " in line else (" " if kind == "yarn" and line.startswith("  ") else None)
            if sep:
                k = line.index(sep)
                lines[i] = line[: k + len(sep)] + rng.choice(VALUES)
        elif op == 6 and VERSIONS[kind]:
            key = "lockfileVersion:" if kind == "pnpm" else "  version:"
            for n, l in enumerate(lines):
                if l.startswith(key):
                    lines[n] = key + " " + rng.choice(VERSIONS[kind])
                    break
        elif op == 7:
            ind = len(lines[i]) - len(lines[i].lstrip(" "))
            lines.insert(i + 1, " " * max(ind, 2) + rng.choice(FLAGS))
        elif op == 8:
            line = lines[i]
            if line.strip():
                p = rng.randrange(len(line))
                c = rng.choice("@/:'\" #-{}[],?*&!|>%`\t.0")
                lines[i] = line[:p] + c + line[p + 1:] if rng.random() < 0.5 else line[:p] + c + line[p:]
        else:
            if rng.random() < 0.15:
                a = rng.randrange(len(lines))
                b = rng.randrange(a, len(lines) + 1)
                lines[b:b] = [CONFLICT[2]]
                lines[a:a] = [CONFLICT[0]] + lines[a:b] + [CONFLICT[1]]
            else:
                lines.insert(i, lines[rng.randrange(len(lines))])
    return "\n".join(lines)


def main():
    kind = sys.argv[1]
    count = int(sys.argv[2])
    seed = int(sys.argv[3]) if len(sys.argv) > 3 else 1
    gentle = len(sys.argv) > 4 and sys.argv[4] == "gentle"
    rng = random.Random(seed)
    src = os.path.join(DATA, "pnpm" if kind == "pnpm" else "yarn")
    want = "pnpm" if kind == "pnpm" else ("yarn1" if kind == "yarn" else "berry")
    seeds = sorted(f for f in os.listdir(src) if f.endswith(EXT[kind]) and (kind == "pnpm" or want in f))
    tmp = tempfile.mkdtemp(prefix="lockdiff-fuzz-")
    files = os.path.join(tmp, "in")
    os.makedirs(files)
    listing = []
    for n in range(count):
        base = rng.choice(seeds)
        text = mutate(rng, open(os.path.join(src, base), encoding="utf-8").read(), kind, gentle)
        p = os.path.join(files, f"c{n}{EXT[kind]}")
        with open(p, "w", encoding="utf-8") as f:
            f.write(text)
        listing.append(f"c{n}\t{p}")
    stdin = ("\n".join(listing) + "\n").encode()
    exe = os.path.join(ROOT, "target", "release", "examples", "inventory")
    # a yarn.lock is Yarn 2+'s when Yarn 2+ claims it, else Yarn 1's
    oracles = ["pnpm"] if kind == "pnpm" else ["yarn", "berry"]
    for o in oracles:
        script, arg = ORACLES[o]
        subprocess.run(["node", os.path.join(HERE, script), arg, os.path.join(tmp, o)], input=stdin, check=True)
    subprocess.run([exe, os.path.join(tmp, "lockdiff")], input=stdin, check=True)

    def read(d, n):
        return open(os.path.join(tmp, d, f"c{n}.tsv"), encoding="utf-8").read()

    def expected(n):
        """The oracle output that applies, or None when lockdiff must refuse."""
        if kind != "pnpm":
            b = read("berry", n)
            if not b.startswith("!note\t"):
                return None if b.startswith("!error\t") else b
        o = read("pnpm" if kind == "pnpm" else "yarn", n)
        if o.startswith("!error\t") or any(l.startswith("!note\t") for l in o.splitlines()):
            return None
        return o

    bad = []
    refused = unsupported = 0
    for n in range(count):
        want = expected(n)
        g = read("lockdiff", n)
        if want is None:
            refused += 1
            if not g.startswith("!error\t"):
                bad.append(n)
        elif g.startswith("!error\t") and "not supported" in g:
            unsupported += 1
        elif g != want:
            bad.append(n)
    out = "/tmp/lockdiff-fuzz"
    if bad:
        os.makedirs(out, exist_ok=True)
        for n in bad:
            shutil.copy(os.path.join(files, f"c{n}{EXT[kind]}"), os.path.join(out, f"{kind}-{seed}-c{n}{EXT[kind]}"))
            for o in oracles:
                shutil.copy(os.path.join(tmp, o, f"c{n}.tsv"), os.path.join(out, f"{kind}-{seed}-c{n}.{o}.tsv"))
            shutil.copy(os.path.join(tmp, "lockdiff", f"c{n}.tsv"), os.path.join(out, f"{kind}-{seed}-c{n}.lockdiff.tsv"))
    shutil.rmtree(tmp)
    print(f"{kind} seed {seed}: {count} cases, {refused} refused by the package manager, "
          f"{unsupported} unsupported YAML refused by lockdiff, {len(bad)} mismatches"
          + (f" (copied to {out})" if bad else ""))
    sys.exit(1 if bad else 0)


if __name__ == "__main__":
    main()
