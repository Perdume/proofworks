#!/usr/bin/env python3
"""Tests for check_exact.py and research/locarr/check_cubes.py: a cube record proves a claim
only when every cube is closed and a verified proof says that the cubes cover every case.

    python3 crates/locarr/tools/test_check_exact.py      (also run by `make verify.locarr`)

The small record is the depth-3 split of k = 7, N = 8 (7 cubes; `locarr bound -k 7 -v 2` already
rules 8 rows out), written here with the hashes of its formulas. The solvers behind --solve are
stubs that accept everything, so the record alone decides.
"""
import hashlib
import os
import shutil
import stat
import subprocess
import sys
import tempfile
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(os.path.dirname(os.path.dirname(HERE)))
RESEARCH = os.path.join(ROOT, "research", "locarr")
CLAIMS = os.path.join(os.path.dirname(HERE), "catalog", "exact", "claims.tsv")
RECORD = os.path.join(RESEARCH, "k13n12", "results.tsv")
sys.path.insert(0, RESEARCH)
import check_cubes as cc  # noqa: E402
import cubes as cubemod  # noqa: E402

K, N = 7, 8


def small_record(tmp):
    """(lines of a finished record, SHA-256 of the minrow formula): the cover proof and every cube."""
    base, raw = {}, {}
    for name, minrow in (("plain", False), ("minrow", True)):
        path = os.path.join(tmp, name + ".cnf")
        base[name] = cc.base_cnf(K, N, minrow, path)
        with open(path, "rb") as f:
            raw[name] = f.read()
    lists = {d: cubemod.cubes(K, N, d) for d in (2, 3)}
    lines = [f"# k = {K}", f"# N = {N}"] + [f"# base_{b}_sha256 = {base[b][0]}" for b in base]
    for d in (2, 3):
        text = "".join(f"{i} {cc.colstr(c)}\n" for i, c in enumerate(lists[d]))
        lines += [f"# cubes_d{d} = {len(lists[d])}", f"# cubes_d{d}_sha256 = {hashlib.sha256(text.encode()).hexdigest()}"]

    def row(split, index, cols, formula):
        sha = hashlib.sha256(formula).hexdigest()
        return "\t".join([split, index, cols, "plain", "UNSATISFIABLE", "0.1", "1", "-", "VERIFIED", "0.1", sha])

    units = [cc.units_of(c, K, N) for c in lists[3]]
    lines.append(row("cover", "-", "-", cc.cover_cnf(raw["plain"], units)))
    for i, c in enumerate(lists[3]):
        lines.append(row("d3", str(i), cc.colstr(c), cc.cube_cnf(base["plain"], units[i])))
    return lines, base["minrow"][0]


class Record(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.tmp = tempfile.mkdtemp(prefix="locarr-exact-test-")
        cls.lines, cls.sha = small_record(cls.tmp)
        cls.env = dict(os.environ)
        for var, body in (("CADICAL", 'for a; do p="$a"; done; : > "$p"; echo "s UNSATISFIABLE"'),
                          ("LRAT_CHECK", 'echo "c VERIFIED"')):
            path = os.path.join(cls.tmp, var)
            with open(path, "w") as f:
                f.write("#!/bin/sh\n" + body + "\n")
            os.chmod(path, os.stat(path).st_mode | stat.S_IXUSR)
            cls.env[var] = path

    @classmethod
    def tearDownClass(cls):
        shutil.rmtree(cls.tmp)

    def run_tool(self, tool, *args):
        out = subprocess.run([sys.executable, tool, *args], capture_output=True, text=True, env=self.env)
        self.assertNotIn("Traceback", out.stderr)
        return out.returncode, out.stdout

    def write(self, name, lines):
        path = os.path.join(self.tmp, name)
        with open(path, "w", encoding="utf-8") as f:
            f.write("\n".join(lines) + "\n")
        return path

    def cubes(self, lines, *args):
        """check_cubes.py on a record of these lines."""
        return self.run_tool(os.path.join(RESEARCH, "check_cubes.py"), self.write("results.tsv", lines), *args)

    def exact(self, lines, claim, *args):
        """check_exact.py on this one claim, with a record of these lines."""
        claim = claim[:4] + ["cubes=" + self.write("results.tsv", lines)] + claim[5:]
        return self.run_tool(os.path.join(HERE, "check_exact.py"), self.write("claims.tsv", ["\t".join(claim)]),
                             os.path.join(RESEARCH, "encode_la.py"), *args)

    def small(self, lines, *args):
        return self.exact(lines, [str(K), str(N), "UNSAT", self.sha, "", "1", "1", "-", "-"], *args)

    def without(self, prefix):
        left = [l for l in self.lines if not l.startswith(prefix)]
        self.assertEqual(len(left), len(self.lines) - 1)
        return left

    def test_a_finished_record_passes(self):
        for args in ([], ["--solve"]):
            code, out = self.small(self.lines, *args)
            self.assertEqual(code, 0, out)
        code, out = self.cubes(self.lines, "--solve", "2")
        self.assertEqual(code, 0, out)
        self.assertEqual([l.split()[:2] for l in out.splitlines() if l.startswith("ok ")],
                         [["ok", "cover"], ["ok", "d3"], ["ok", "d3"]])

    def test_a_claim_needs_the_cover_proof(self):
        unverified = [l.replace("\tVERIFIED\t", "\tNOT-VERIFIED\t") if l.startswith("cover") else l for l in self.lines]
        for lines in (self.without("cover\t"), unverified):
            for args in ([], ["--solve"]):
                code, out = self.small(lines, *args)
                self.assertEqual(code, 1, out)
                self.assertIn("cover proof: none", out)
                self.assertIn("open: 0 of 7", out)

    def test_a_claim_needs_every_cube(self):
        code, out = self.small(self.without("d3\t4\t"))
        self.assertEqual(code, 1, out)
        self.assertIn("cover proof: UNSAT, LRAT verified", out)
        self.assertIn("open: 1 of 7", out)

    def test_solve_needs_the_cover_proof(self):
        code, out = self.cubes(self.without("cover\t"), "--solve", "2")
        self.assertEqual(code, 1, out)
        self.assertIn("FAIL cover", out)
        # without --solve an unfinished record is only described
        code, out = self.cubes(self.without("cover\t"))
        self.assertEqual(code, 0, out)
        self.assertIn("cover proof: none", out)

    def test_the_k13_claim_needs_its_cover_line(self):
        with open(CLAIMS, encoding="utf-8") as f:
            claim = next(l.rstrip("\n").split("\t") for l in f if l.startswith("13\t12\t"))
        with open(RECORD, encoding="utf-8") as f:
            lines = [l.rstrip("\n") for l in f]
        left = [l for l in lines if not l.startswith("cover\t")]
        self.assertEqual(len(left), len(lines) - 1)
        code, out = self.exact(left, claim)
        self.assertEqual(code, 1, out)
        self.assertIn("cover proof: none", out)
        self.assertIn("open: 0 of 1030", out)


if __name__ == "__main__":
    unittest.main(warnings="ignore")
