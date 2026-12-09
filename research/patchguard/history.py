#!/usr/bin/env python3
"""Replay real commits through patchguard, git apply and GNU patch.

    python3 research/patchguard/history.py [--max-commits N] [--json OUT] REPO...

For every non-merge commit (newest first, up to N per repo) and every text
file it modifies (<= 256 KiB), with base = the parent's version and child =
the commit's version:

  plain    `git diff -U3` of that file, applied to base by `patchguard apply`.
           Every hunk must either be refused or produce exactly the child
           (git apply would produce the child by definition). A refusal here
           means the hunk's 3-line context occurs more than once in its own
           file: the patch is ambiguous at birth.
  unique   `patchguard diff base child`, applied to base by patchguard, by
           `git apply`, by GNU patch -F0 and by GNU patch with default fuzz.
           All four must produce exactly the child (gate 4: the output is a
           standard unified diff).
  reanchor `patchguard reanchor` of the plain patch against base, applied by
           patchguard: must produce exactly the child.

Exit status 1 if any of those requirements fails.
"""
import json
import os
import re
import subprocess
import sys
import tempfile

PG = os.environ.get("PATCHGUARD", os.path.join(os.path.dirname(__file__), "../../target/release/patchguard"))
HUNK = re.compile(rb"^@@ -(\d+)(?:,(\d+))? \+(\d+)(?:,(\d+))? @@")


def git(repo, *args, check=True):
    return subprocess.run(["git", "-C", repo, *args], capture_output=True, check=check).stdout


def hunk_shapes(patch):
    """(leading, trailing) context of each hunk."""
    out = []
    lines = patch.split(b"\n")
    i = 0
    while i < len(lines):
        if lines[i].startswith(b"@@ -"):
            body = []
            i += 1
            while i < len(lines) and lines[i][:1] in (b" ", b"-", b"+", b"\\"):
                if lines[i][:1] != b"\\":
                    body.append(lines[i][:1])
                i += 1
            ch = [k for k, t in enumerate(body) if t != b" "]
            if ch:
                out.append((ch[0], len(body) - 1 - ch[-1]))
            continue
        i += 1
    return out


def run(cmd, cwd, stdin=None):
    return subprocess.run(cmd, cwd=cwd, input=stdin, capture_output=True)


def one_file(repo, parent, commit, path, st):
    base = git(repo, "show", f"{parent}:{path}")
    child = git(repo, "show", f"{commit}:{path}")
    if b"\0" in base or b"\0" in child or max(len(base), len(child)) > 256 * 1024:
        return
    plain = git(repo, "diff", "-U3", "--no-color", "--no-ext-diff", parent, commit, "--", path)
    if not plain or b"GIT binary patch" in plain or b"Binary files" in plain:
        return
    st["files"] += 1
    with tempfile.TemporaryDirectory(prefix="pgh.") as w:
        os.makedirs(os.path.dirname(os.path.join(w, "t", path)) or ".", exist_ok=True)
        tgt = os.path.join(w, "t", path)

        def reset():
            with open(tgt, "wb") as fh:
                fh.write(base)

        def result():
            with open(tgt, "rb") as fh:
                return fh.read()

        # plain git diff through patchguard
        reset()
        r = run([PG, "apply", "--json", "-p1", "--root", os.path.join(w, "t")], w, plain)
        rep = json.loads(r.stdout or b"{}")
        nh = len(hunk_shapes(plain))
        st["plain_hunks"] += nh
        if r.returncode == 0:
            if result() != child:
                st["failures"].append(f"plain applied but differs: {repo} {commit} {path}")
        else:
            amb = sum(1 for f in rep.get("files", []) for h in f.get("hunks", []) if h["status"] == "ambiguous")
            other = sum(1 for f in rep.get("files", []) for h in f.get("hunks", []) if h["status"] != "ambiguous")
            st["plain_files_refused"] += 1
            st["plain_hunks_ambiguous"] += amb
            if other:
                st["failures"].append(f"plain refused for a reason other than ambiguity: {repo} {commit} {path}")
        # patchguard diff
        bp = os.path.join(w, "base")
        cp = os.path.join(w, "child")
        open(bp, "wb").write(base)
        open(cp, "wb").write(child)
        r = run([PG, "diff", "--label-old", "a/" + path, "--label-new", "b/" + path, bp, cp], w)
        uniq = r.stdout
        st["unique_half_anchored"] += r.stderr.count(b"anchored only above")
        shapes = hunk_shapes(uniq)
        st["unique_hunks"] += len(shapes)
        st["unique_widened"] += sum(1 for a, b in shapes if max(a, b) > 3)
        st["unique_extra_lines"] += sum(max(0, a - 3) + max(0, b - 3) for a, b in shapes)
        up = os.path.join(w, "u.patch")
        open(up, "wb").write(uniq)
        for name, cmd, stdin in [
            ("patchguard", [PG, "apply", "-q", "-p1", "--root", os.path.join(w, "t"), up], None),
            ("git", ["git", "apply", "-p1", "--directory=t", up], None),
            ("gnuF0", ["patch", "-s", "-N", "-F0", "-p1", "-d", "t", "-r", "-", "--no-backup-if-mismatch"], uniq),
            ("gnu", ["patch", "-s", "-N", "-p1", "-d", "t", "-r", "-", "--no-backup-if-mismatch"], uniq),
        ]:
            reset()
            r = run(cmd, w, stdin)
            if r.returncode != 0 or result() != child:
                st["failures"].append(f"unique patch not applied exactly by {name}: {repo} {commit} {path}: {r.stderr[:200]!r}")
            else:
                st["unique_ok_" + name] += 1
        # reanchor the plain patch
        reset()
        r = run([PG, "reanchor", "-q", "-p1", "--root", os.path.join(w, "t")], w, plain)
        if r.returncode != 0:
            st["failures"].append(f"reanchor failed: {repo} {commit} {path}: {r.stderr[:200]!r}")
        else:
            ra = os.path.join(w, "r.patch")
            open(ra, "wb").write(r.stdout)
            reset()
            r2 = run([PG, "apply", "-q", "-p1", "--root", os.path.join(w, "t"), ra], w)
            if r2.returncode != 0 or result() != child:
                st["failures"].append(f"reanchored patch does not reproduce child: {repo} {commit} {path}")
            else:
                st["reanchor_ok"] += 1


def main():
    args = sys.argv[1:]
    maxc = 300
    out = None
    if "--max-commits" in args:
        i = args.index("--max-commits")
        maxc = int(args[i + 1])
        del args[i : i + 2]
    if "--json" in args:
        i = args.index("--json")
        out = args[i + 1]
        del args[i : i + 2]
    total = {}
    ok = True
    for repo in args:
        st = {k: 0 for k in ["commits", "files", "plain_hunks", "plain_files_refused", "plain_hunks_ambiguous", "unique_hunks",
                             "unique_widened", "unique_extra_lines", "unique_half_anchored", "unique_ok_patchguard", "unique_ok_git",
                             "unique_ok_gnuF0", "unique_ok_gnu", "reanchor_ok"]}
        st["failures"] = []
        commits = git(repo, "rev-list", "--no-merges", "-n", str(maxc), "HEAD").split()
        for c in commits:
            c = c.decode()
            ps = git(repo, "rev-list", "--parents", "-n", "1", c).split()
            if len(ps) != 2:
                continue
            parent = ps[1].decode()
            st["commits"] += 1
            for path in git(repo, "diff", "--name-only", "--diff-filter=M", "-z", parent, c).split(b"\0"):
                if path:
                    one_file(repo, parent, c, path.decode("utf-8", "surrogateescape"), st)
        name = os.path.basename(os.path.abspath(repo))
        total[name] = st
        pct = 100.0 * st["plain_hunks_ambiguous"] / max(1, st["plain_hunks"])
        print(f"{name}: {st['commits']} commits, {st['files']} file diffs, {st['plain_hunks']} git diff hunks; "
              f"ambiguous at birth (3-line context matches >1 place in its own file): {st['plain_hunks_ambiguous']} ({pct:.2f}%) "
              f"in {st['plain_files_refused']} files")
        print(f"  patchguard diff: {st['unique_hunks']} hunks, {st['unique_widened']} widened beyond 3 lines "
              f"(+{st['unique_extra_lines']} context lines), {st['unique_half_anchored']} anchored on one side only; "
              f"applied exactly by patchguard {st['unique_ok_patchguard']}, git {st['unique_ok_git']}, "
              f"GNU -F0 {st['unique_ok_gnuF0']}, GNU {st['unique_ok_gnu']} of {st['files']}; reanchor {st['reanchor_ok']}/{st['files']}")
        for f in st["failures"][:20]:
            print("  FAIL", f)
        ok &= not st["failures"]
    if out:
        json.dump(total, open(out, "w"), indent=1, sort_keys=True)
    sys.exit(0 if ok else 1)


if __name__ == "__main__":
    main()
