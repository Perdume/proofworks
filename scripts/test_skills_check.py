#!/usr/bin/env python3
"""Tests for scripts/skills-check.py: the gate must catch what it promises to catch.

    python3 scripts/test_skills_check.py      (also run by `make skills`)
"""

import importlib.util
import json
import os
import shutil
import tempfile
import textwrap
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
spec = importlib.util.spec_from_file_location("skills_check", os.path.join(HERE, "skills-check.py"))
sc = importlib.util.module_from_spec(spec)
spec.loader.exec_module(sc)


class Quiet(sc.Report):
    def __init__(self):
        super().__init__(verbose=False)
        self.messages = []

    def fail(self, where, message):
        self.failures += 1
        self.messages.append(f"{where}: {message}")


def write(path, text):
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path, "w", encoding="utf-8") as f:
        f.write(textwrap.dedent(text).lstrip("\n"))


class TempDir(unittest.TestCase):
    def setUp(self):
        self.dir = tempfile.mkdtemp(prefix="skills-check-test-")
        self.skill = os.path.join(self.dir, "demo-skill")
        os.makedirs(self.skill)

    def tearDown(self):
        shutil.rmtree(self.dir, ignore_errors=True)


class BinsIn(unittest.TestCase):
    BINS = {"proofkit": "proofkit", "globdiff": "globdiff", "cronspec": "cronspec"}

    def test_words_that_name_a_binary(self):
        self.assertEqual(sc.bins_in("globdiff '*.js' a.js | cronspec next", self.BINS), {"globdiff", "cronspec"})
        self.assertEqual(sc.bins_in("echo $(globdiff x y)", self.BINS), {"globdiff"})

    def test_a_proofkit_subcommand_needs_only_proofkit(self):
        self.assertEqual(sc.bins_in("proofkit globdiff '*.js' a.js", self.BINS), {"proofkit"})
        self.assertEqual(sc.bins_in("proofkit globdiff x y; cronspec next '0 0 * * *'", self.BINS), {"proofkit", "cronspec"})
        self.assertEqual(sc.bins_in("proofkit check url x | globdiff x y", self.BINS), {"proofkit", "globdiff"})

    def test_a_python_module_is_not_a_binary(self):
        bins = dict(self.BINS, shlex="shlex")
        self.assertEqual(sc.bins_in("python3 -c 'import shlex, sys; print(shlex.join(sys.argv[1:]))' a b", bins), set())
        self.assertEqual(sc.bins_in("python3 -c 'from shlex import join' && shlex split x", bins), {"shlex"})


class MatchOutput(unittest.TestCase):
    def test_exact_and_trailing_spaces(self):
        self.assertTrue(sc.match_output(["a", "b  "], ["a  ", "b"]))
        self.assertFalse(sc.match_output(["a", "b"], ["a", "c"]))
        self.assertFalse(sc.match_output(["a"], ["a", "b"]))
        self.assertFalse(sc.match_output(["a", "b"], ["a"]))

    def test_ellipsis(self):
        self.assertTrue(sc.match_output(["a", "...", "z"], ["a", "z"]))
        self.assertTrue(sc.match_output(["a", "...", "z"], ["a", "b", "c", "z"]))
        self.assertTrue(sc.match_output(["..."], []))
        self.assertFalse(sc.match_output(["a", "...", "z"], ["a", "b"]))
        self.assertTrue(sc.match_output([], []))
        self.assertFalse(sc.match_output([], ["unexpected"]))


class Yaml(unittest.TestCase):
    def test_subset(self):
        y = sc.parse_yaml(textwrap.dedent("""
            name: demo
            n: 3
            ok: true
            q: "a: b"
            s: 'it''s'
            tags: [a, "b c", 'd']
            block: |
              line 1
              line 2
            folded: >
              one
              two
            nested:
              k: v
            items:
              - x
              - y
        """))
        self.assertEqual(y["name"], "demo")
        self.assertEqual(y["n"], 3)
        self.assertIs(y["ok"], True)
        self.assertEqual(y["q"], "a: b")
        self.assertEqual(y["s"], "it's")
        self.assertEqual(y["tags"], ["a", "b c", "d"])
        self.assertEqual(y["block"], "line 1\nline 2\n")
        self.assertEqual(y["folded"], "one two\n")
        self.assertEqual(y["nested"], {"k": "v"})
        self.assertEqual(y["items"], ["x", "y"])

    def test_rejects(self):
        for bad in ("a: {b: c}", "a: b: c", "a: 1\na: 2", "a:\n\tb: c", "  a: 1", "a: [1, 2"):
            with self.assertRaises(sc.YamlError, msg=bad):
                sc.parse_yaml(bad)


class ConsoleBlocks(TempDir):
    def test_parse(self):
        p = os.path.join(self.skill, "SKILL.md")
        write(p, """
            Text.

            ```console
            $ echo one
            one
            $ printf 'a\\nb\\n' \\
                | cat
            a
            b

            ```

            ```sh
            $ not run
            ```

            1. In a list:

               ```console
               $ echo two
               two
               ```
        """)
        blocks = list(sc.console_blocks(p))
        self.assertEqual(len(blocks), 2)
        (_, first), (_, second) = blocks
        self.assertEqual([e.command for e in first], ["echo one", "printf 'a\\nb\\n' \\\n    | cat"])
        self.assertEqual(first[0].expected, ["one"])
        self.assertEqual(first[1].expected, ["a", "b"])
        self.assertEqual(second[0].command, "echo two")
        self.assertEqual(second[0].expected, ["two"])

    def test_text_before_command(self):
        p = os.path.join(self.skill, "SKILL.md")
        write(p, "```console\noops\n$ true\n```\n")
        with self.assertRaises(ValueError):
            list(sc.console_blocks(p))

    def run_md(self, md, fixtures=None):
        p = os.path.join(self.skill, "SKILL.md")
        write(p, md)
        for name, text in (fixtures or {}).items():
            write(os.path.join(self.skill, "fixtures", name), text)
        rep = Quiet()
        for start, examples in sc.console_blocks(p):
            sc.run_block(self.skill, p, start, examples, rep)
        return rep

    def test_run_pass_and_fail(self):
        rep = self.run_md("""
            ```console
            $ cat data.txt
            hello
            $ echo "$TZ" "$(basename "$PWD")"
            UTC work
            $ echo out; echo err >&2; exit 3
            out
            err
            ```
        """, {"data.txt": "hello\n"})
        self.assertEqual(rep.failures, 0, rep.messages)
        rep = self.run_md("""
            ```console
            $ echo actual
            expected
            ```
        """)
        self.assertEqual(rep.failures, 1)
        self.assertIn("differs", rep.messages[0])
        self.assertIn("+actual", rep.messages[0])

    def test_state_shared_in_block_not_across(self):
        rep = self.run_md("""
            ```console
            $ echo x > made.txt
            $ cat made.txt
            x
            ```

            ```console
            $ ls made.txt 2>&1 | sed 's/.*No such file.*/missing/'
            missing
            ```
        """)
        self.assertEqual(rep.failures, 0, rep.messages)


class Frontmatter(TempDir):
    def check(self, fm, name="demo-skill"):
        p = os.path.join(self.skill, "SKILL.md")
        write(p, "---\n" + textwrap.dedent(fm).strip() + "\n---\n\nBody.\n")
        rep = Quiet()
        sc.check_frontmatter(name, p, rep)
        return rep

    def test_good(self):
        rep = self.check("""
            name: demo-skill
            description: Computes things. Use when the user asks for things.
        """)
        self.assertEqual(rep.failures, 0, rep.messages)

    def test_bad(self):
        cases = {
            "name: other\ndescription: Does x.": "must equal the directory",
            "name: demo-skill\ndescription: Does x.\nallowed_tools: Bash": "unknown frontmatter key",
            "name: demo-skill": "description is required",
            "name: demo-skill\ndescription: " + "x" * 1025: "limit is 1024",
            "name: demo-skill\ndescription: I compute things.": "third person",
            "name: demo-skill\ndescription: You can use this.": "third person",
            "name: demo-skill\ndescription: Parses <xml> tags.": "`<` or `>`",
        }
        for fm, needle in cases.items():
            rep = self.check(fm)
            self.assertTrue(any(needle in m for m in rep.messages), (fm, rep.messages))

    def test_reserved_word_in_name(self):
        os.rename(self.skill, os.path.join(self.dir, "claude-helper"))
        self.skill = os.path.join(self.dir, "claude-helper")
        rep = self.check("name: claude-helper\ndescription: Does x.", name="claude-helper")
        self.assertTrue(any("must not contain" in m for m in rep.messages), rep.messages)

    def test_missing_frontmatter(self):
        p = os.path.join(self.skill, "SKILL.md")
        write(p, "# Title\n")
        rep = Quiet()
        sc.check_frontmatter("demo-skill", p, rep)
        self.assertEqual(rep.failures, 1)


class Links(TempDir):
    def test_links(self):
        skill_md = os.path.join(self.skill, "SKILL.md")
        write(os.path.join(self.skill, "reference", "a.md"), "# A\n\n## Part two\n")
        write(os.path.join(self.skill, "reference", "orphan.md"), "# Orphan\n")
        write(os.path.join(self.dir, "outside.md"), "x\n")
        write(skill_md, """
            # Demo

            [ok](reference/a.md) [anchor](reference/a.md#part-two) [web](https://example.com)
            [self](#demo) [bad self](#nope) [bad anchor](reference/a.md#nope)
            [missing](reference/b.md) [outside](../outside.md) `[code](not/a/link.md)`

            ```
            [in a fence](not/a/link.md)
            ```
        """)
        rep = Quiet()
        files = [skill_md] + [os.path.join(self.skill, "reference", f) for f in ("a.md", "orphan.md")]
        sc.check_links(self.skill, files, rep)
        text = "\n".join(rep.messages)
        self.assertEqual(rep.failures, 5, text)
        for needle in ("`#nope`: no heading", "reference/a.md#nope", "missing file", "leaves the skill directory",
                       "orphan.md: not linked"):
            self.assertIn(needle, text)


class Evals(TempDir):
    def case(self, name, prompt="Do the thing.", grader="---\ntype: llm\n---\n\nIt did the thing.\n",
             case_yaml=None):
        d = os.path.join(self.skill, "evals", name)
        write(os.path.join(d, "prompt.md"), "---\nmax_turns: 10\nallowed_tools: [Read, Bash]\n---\n\n" + prompt + "\n")
        if grader is not None:
            write(os.path.join(d, "graders", "01-check.md"), grader)
        if case_yaml is not None:
            write(os.path.join(d, "case.yaml"), case_yaml)
        return d

    def test_three_cases_pass(self):
        for n in ("one", "two", "three"):
            self.case(n, case_yaml=f'schema_version: "1.1"\nname: {n}\nexpected_outcome: |\n  Done.\n')
        rep = Quiet()
        sc.check_evals("demo-skill", self.skill, rep)
        self.assertEqual(rep.failures, 0, rep.messages)

    def test_problems(self):
        self.case("one", grader=None)
        self.case("two", grader="---\ntype: vibes\n---\n\nx\n")
        self.case("Bad_Name")
        self.case("four", case_yaml="schema_version: 1.1\nname: four\n")
        self.case("five", grader="---\ntype: tool_used\n---\n")
        rep = Quiet()
        sc.check_evals("demo-skill", self.skill, rep)
        text = "\n".join(rep.messages)
        for needle in ("at least one graders", "type must be one of", "case name must be", 'schema_version: "1.1"',
                       "needs `tool`"):
            self.assertIn(needle, text)

    def test_too_few_and_evals_json(self):
        self.case("one")
        rep = Quiet()
        sc.check_evals("demo-skill", self.skill, rep)
        self.assertTrue(any("at least 3" in m for m in rep.messages), rep.messages)
        write(os.path.join(self.skill, "evals", "evals.json"), json.dumps({
            "skill_name": "demo-skill",
            "evals": [{"id": 1, "prompt": "a", "expected_output": "b", "expectations": ["c"]},
                      {"id": 2, "prompt": "d", "expectations": ["e"]}],
        }))
        rep = Quiet()
        sc.check_evals("demo-skill", self.skill, rep)
        self.assertEqual(rep.failures, 0, rep.messages)


class Plugin(TempDir):
    def manifests(self, source="./skills", skills="./", servers=None, name="proofworks"):
        write(os.path.join(self.dir, ".claude-plugin", "marketplace.json"), json.dumps({
            "name": "proofworks", "owner": {"name": "Perdume"},
            "plugins": [{"name": "proofworks", "source": source}]}))
        plugin = {"name": name, "description": "d", "author": {"name": "a"}, "skills": skills}
        if servers is not None:
            plugin["mcpServers"] = servers
        write(os.path.join(self.dir, "skills", ".claude-plugin", "plugin.json"), json.dumps(plugin))
        saved = sc.ROOT, sc.SKILLS
        sc.ROOT, sc.SKILLS = self.dir, os.path.join(self.dir, "skills")
        try:
            rep = Quiet()
            sc.check_plugin({"cronspec": "cronspec"}, rep)
            return rep
        finally:
            sc.ROOT, sc.SKILLS = saved

    def test_good(self):
        rep = self.manifests(servers={"cron": {"command": "cronspec", "args": ["mcp"]}})
        self.assertEqual(rep.failures, 0, rep.messages)

    def test_bad(self):
        cases = [
            ({"source": "./"}, "no plugin entry with source"),
            ({"skills": None}, '"skills": "./"'),
            ({"servers": {"devfacts": {"command": "devfacts"}}}, "not a binary of this workspace"),
            ({"name": "claude-tools"}, "entry name"),
        ]
        for kwargs, needle in cases:
            rep = self.manifests(**kwargs)
            self.assertTrue(any(needle in m for m in rep.messages), (kwargs, rep.messages))


if __name__ == "__main__":
    unittest.main(verbosity=1)
