#!/usr/bin/env python3
"""Which crates a pull request has to verify (verify.yml, `list` job).

usage: ci-affected.py BASE HEAD     print a JSON list of crate names

A pull request verifies the crates it can affect instead of all of them, so
the runner queue stays short; main still verifies every crate on each push.

A crate is affected when the change touches
  - crates/<crate>/, research/<crate>/ or apps/<crate>/;
  - a file or directory under research/, apps/, lean/, skills/, candidates/
    or .claude-plugin/, or a file in scripts/, that some non-Markdown file in
    crates/<crate>/ names (for example ../../lean/scripts);
  - a crate it depends on through a path dependency (transitively).
Cargo.lock selects the workspace crates whose entries changed, and the root
Cargo.toml nothing when only [workspace] members changed. Any other change
outside those directories and the root Markdown files (Makefile, the rest of
Cargo.toml, a registry package in Cargo.lock, scripts/hygiene.sh, this script,
verify.yml, ...) selects every crate.
Root *.md files, LICENSE files and unreferenced files in those directories
select none, and so do the other workflows: skills, cli, lean, release and
oracle-drift have their own jobs.
"""
import json
import subprocess
import sys
import tomllib
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
SCOPED = {"research", "apps", "lean", "skills", "candidates", ".claude-plugin"}
# scripts/ files every crate's gate runs (root Makefile verify.% / hygiene.%) and
# this selector itself; any other scripts/ file selects only the crates that
# name it (the cli, skills, release and oracle-drift checks have their own jobs).
EVERY_CRATE_SCRIPTS = {"scripts/hygiene.sh", "scripts/ci-affected.py"}


def git(*args: str) -> str:
    return subprocess.run(["git", *args], cwd=ROOT, check=True, capture_output=True,
                          text=True, encoding="utf-8").stdout


def all_crates() -> list[str]:
    return sorted(p.parent.name for p in (ROOT / "crates").glob("*/Makefile"))


def workspace() -> tuple[dict[str, set[str]], dict[str, str]]:
    """(crate dir name -> crate dir names it depends on by path,
    package name -> crate dir name)."""
    meta = json.loads(subprocess.run(
        ["cargo", "metadata", "--no-deps", "--format-version", "1"], cwd=ROOT, check=True,
        capture_output=True, text=True, encoding="utf-8").stdout)
    deps: dict[str, set[str]] = {}
    dirs: dict[str, str] = {}
    for p in meta["packages"]:
        me = Path(p["manifest_path"]).parent.name
        dirs[p["name"]] = me
        deps[me] = {Path(d["path"]).name for d in p["dependencies"] if d.get("path")}
    return deps, dirs


def toml_at(rev: str, path: str) -> dict:
    r = subprocess.run(["git", "show", f"{rev}:{path}"], cwd=ROOT, capture_output=True,
                       text=True, encoding="utf-8")
    return tomllib.loads(r.stdout) if r.returncode == 0 else {}


def manifest_only_members(base: str, head: str) -> bool:
    """The root Cargo.toml differs only in [workspace] members (a crate added or
    removed; the crate's own files select it)."""
    a, b = toml_at(base, "Cargo.toml"), toml_at(head, "Cargo.toml")
    for t in (a, b):
        t.get("workspace", {}).pop("members", None)
    return a == b


def lock_changes(base: str, head: str, dirs: dict[str, str]) -> set[str] | None:
    """Crate dirs whose Cargo.lock entry was added, removed or changed; None when
    an entry from a registry or git source changed (that selects every crate)."""
    def entries(rev: str) -> dict[str, dict]:
        return {f"{p['name']} {p.get('version', '')}": p
                for p in toml_at(rev, "Cargo.lock").get("package", [])}
    a, b = entries(base), entries(head)
    out: set[str] = set()
    for key in a.keys() | b.keys():
        if a.get(key) == b.get(key):
            continue
        pkg = a.get(key) or b.get(key)
        if pkg.get("source"):
            return None
        out.add(dirs.get(pkg["name"], pkg["name"]))
    return out


def referencing(ref: str) -> set[str]:
    """Crates with a tracked file (other than Markdown) that names `ref`, a path
    from the repository root."""
    # crates/*/src/cli_std.rs are copies of scripts/cli_std.rs (scripts/cli-sync.sh)
    # whose comments name the cli scripts; the cli job checks them.
    r = subprocess.run(["git", "grep", "-l", "-F", ref, "--", "crates/", ":!*.md",
                        ":!crates/*/src/cli_std.rs"], cwd=ROOT,
                       capture_output=True, text=True, encoding="utf-8")
    if r.returncode not in (0, 1):
        sys.exit(r.stderr)
    out = r.stdout
    return {line.split("/")[1] for line in out.splitlines() if line.count("/") >= 2}


def affected(changed: list[str], base: str, head: str) -> list[str]:
    crates = all_crates()
    names = set(crates)
    deps, dirs = workspace()
    hit: set[str] = set()
    for p in changed:
        parts = p.split("/")
        if len(parts) == 1:
            if p.endswith(".md") or p.startswith("LICENSE"):
                continue
            if p == "Cargo.toml" and manifest_only_members(base, head):
                continue
            if p == "Cargo.lock":
                lock = lock_changes(base, head, dirs)
                if lock is not None:
                    hit |= lock
                    continue
            return crates
        top = parts[0]
        if top == "scripts" and len(parts) == 2 and p not in EVERY_CRATE_SCRIPTS:
            hit |= referencing(p)
        elif top == ".github" and p != ".github/workflows/verify.yml":
            continue  # the other workflows run themselves when they change
        elif top == "crates":
            hit.add(parts[1])
        elif top in SCOPED:
            if parts[1] in names:
                hit.add(parts[1])
            # The directory one level down (research/floatproof, lean/scripts) or
            # the file itself (research/ORACLES.md), as a crate would name it.
            hit |= referencing("/".join(parts[:2]))
        else:
            return crates
    rdeps: dict[str, set[str]] = {}
    for c, ds in deps.items():
        for d in ds:
            rdeps.setdefault(d, set()).add(c)
    todo, seen = list(hit), set(hit)
    while todo:
        for r in rdeps.get(todo.pop(), ()):
            if r not in seen:
                seen.add(r)
                todo.append(r)
    return sorted(seen & names)


def main() -> None:
    if len(sys.argv) != 3:
        sys.exit(__doc__)
    changed = [p for p in git("diff", "--name-only", "-z", sys.argv[1], sys.argv[2]).split("\0") if p]
    print(json.dumps(affected(changed, sys.argv[1], sys.argv[2])))


if __name__ == "__main__":
    main()
