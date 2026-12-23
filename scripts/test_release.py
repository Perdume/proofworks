#!/usr/bin/env python3
"""Tests for scripts/release.py: what the copy that crates are published from must hold.

    python3 scripts/test_release.py      (also run by `make publish-check`)
"""

import contextlib
import io
import shutil
import subprocess
import tempfile
import textwrap
import unittest
from pathlib import Path

import release


class TempDir(unittest.TestCase):
    def setUp(self):
        self.dir = Path(tempfile.mkdtemp(prefix="release-test-"))
        self.addCleanup(shutil.rmtree, self.dir, ignore_errors=True)
        self.crates = self.dir / "crates"

    def write(self, path, text):
        file = self.crates / path
        file.parent.mkdir(parents=True, exist_ok=True)
        file.write_text(textwrap.dedent(text).lstrip("\n"), encoding="utf-8")


class SiblingSources(TempDir):
    def setUp(self):
        super().setUp()
        self.write("proofkit/src/tools.rs", """
            //! The command lines (the `#[path]` modules below).
            #[cfg(not(target_arch = "wasm32"))]
            #[path = "../../alpha/src/bin/alpha.rs"]
            mod alpha_cli;
            #[path = "../../be-ta/src/bin/beta/main.rs"]
            mod beta_cli;

            pub fn all() -> [usize; 2] {
                [alpha_cli::main(), beta_cli::main()]
            }
            """)
        self.write("alpha/src/bin/alpha.rs", """
            #[path = "../cli_std.rs"]
            mod cli;

            pub fn main() -> usize {
                cli::USAGE.len() + include_bytes!("../../data/table.bin").len()
            }
            """)
        self.write("alpha/src/cli_std.rs", 'pub const USAGE: &str = include_str!(\n    "usage.txt",\n);\n')
        self.write("alpha/src/usage.txt", "usage: alpha")
        self.write("alpha/data/table.bin", "12")
        self.write("be-ta/src/bin/beta/main.rs", """
            #[path = "../../cli_std.rs"]
            mod cli;
            mod table;

            pub fn main() -> usize {
                cli::ONE + table::width()
            }
            """)
        self.write("be-ta/src/cli_std.rs", "pub const ONE: usize = 1;\n")
        self.write("be-ta/src/bin/beta/table.rs", """
            mod cell;
            pub(crate) mod row;

            pub fn width() -> usize {
                cell::WIDTH + row::WIDTH
            }
            """)
        self.write("be-ta/src/bin/beta/table/cell.rs", "pub const WIDTH: usize = 2;\n")
        self.write("be-ta/src/bin/beta/table/row/mod.rs", "pub const WIDTH: usize = 3;\n")
        self.write("alpha/src/lib.rs", "// The engine: proofkit depends on it.\n")

    def test_proofkit_builds_from_its_own_folder(self):
        self.assertEqual(release.copy_siblings_in(self.crates), 9)
        tools = self.crates / "proofkit" / "src" / "tools"
        self.assertEqual({f.relative_to(tools).as_posix() for f in tools.rglob("*") if f.is_file()}, {
            "alpha/src/bin/alpha.rs", "alpha/src/cli_std.rs", "alpha/src/usage.txt", "alpha/data/table.bin",
            "be-ta/src/bin/beta/main.rs", "be-ta/src/cli_std.rs", "be-ta/src/bin/beta/table.rs",
            "be-ta/src/bin/beta/table/cell.rs", "be-ta/src/bin/beta/table/row/mod.rs",
        })
        # rustc has the last word on where each path leads once the other crates are gone.
        shutil.rmtree(self.crates / "alpha")
        shutil.rmtree(self.crates / "be-ta")
        build = subprocess.run(
            ["rustc", "--edition", "2021", "--crate-type", "lib", "--emit", "metadata", "--out-dir", self.dir,
             self.crates / "proofkit" / "src" / "tools.rs"], capture_output=True, text=True)
        self.assertEqual(build.returncode, 0, build.stderr)

    def test_what_a_package_cannot_hold_stops_the_check(self):
        tools = (self.crates / "proofkit/src/tools.rs").read_text(encoding="utf-8")
        for file, text, message in [
            ("proofkit/src/tools.rs", tools.replace("../../alpha/", "../alpha/"), "is not `#[path = "),
            ("proofkit/src/tools.rs", tools.replace("alpha.rs", "gone.rs"), "alpha/src/bin/gone.rs, which does not exist"),
            ("be-ta/src/cli_std.rs", "mod gone;\n", "be-ta/src/gone/mod.rs, which does not exist"),
            ("be-ta/src/cli_std.rs", 'const X: &str = include_str!("../../alpha/src/usage.txt");\n', "outside its crate"),
            ("be-ta/src/cli_std.rs", 'const X: &str = include_str!(concat!("a", ".txt"));\n', "cannot tell which file"),
        ]:
            with self.subTest(message):
                self.setUp()
                self.write(file, text)
                stderr = io.StringIO()
                with contextlib.redirect_stderr(stderr), self.assertRaises(SystemExit):
                    release.copy_siblings_in(self.crates)
                self.assertIn(message, stderr.getvalue())


class Latch(TempDir):
    def test_the_copy_is_latched_again_even_after_a_failure(self):
        latched = 'name = "alpha"\npublish = false\nkeywords = ["a"]\n'
        self.write("alpha/Cargo.toml", latched)
        self.write("beta/Cargo.toml", 'name = "beta"\n')
        manifests = sorted(self.crates.glob("*/Cargo.toml"))
        with self.assertRaises(KeyboardInterrupt), release.latch_lifted(manifests) as count:
            self.assertEqual(count, 1)
            self.assertEqual(manifests[0].read_text(encoding="utf-8"), 'name = "alpha"\nkeywords = ["a"]\n')
            raise KeyboardInterrupt
        self.assertEqual([m.read_text(encoding="utf-8") for m in manifests], [latched, 'name = "beta"\n'])


if __name__ == "__main__":
    unittest.main()
